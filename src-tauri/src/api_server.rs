use crate::engine::TaskEngine;
use crate::model::*;
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use rand::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::convert::Infallible;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio_stream::{wrappers::BroadcastStream, StreamExt};

#[derive(Clone)]
pub struct ApiState {
    pub engine: Arc<TaskEngine>,
    pub token: String,
    pub home: PathBuf,
    pub base_url: String,
}

pub async fn start_local_api(
    engine: Arc<TaskEngine>,
    home: PathBuf,
) -> Result<ConnectionInfo, String> {
    let mut token_bytes = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut token_bytes);
    let token = hex::encode(token_bytes);

    let preferred_port: u16 = std::env::var("TODOCUE_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(47831);

    let listener = match TcpListener::bind(("127.0.0.1", preferred_port)).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|e| format!("Failed to bind local API port: {e}"))?,
    };
    let addr: SocketAddr = listener
        .local_addr()
        .map_err(|e| format!("Failed to inspect bound address: {e}"))?;
    let base_url = format!("http://127.0.0.1:{}", addr.port());

    let conn_info = ConnectionInfo {
        base_url: base_url.clone(),
        token: token.clone(),
        pid: std::process::id(),
        started_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        runtime_version: RUNTIME_VERSION.to_string(),
    };

    // Write ~/.todocue/connection.json atomically for CLI / Skill / MCP compatibility
    fs::create_dir_all(&home).map_err(|e| format!("Create home dir failed: {e}"))?;
    let conn_path = home.join("connection.json");
    let tmp_path = home.join("connection.json.tmp");
    let payload = serde_json::to_string_pretty(&conn_info).map_err(|e| e.to_string())?;
    fs::write(&tmp_path, payload).map_err(|e| e.to_string())?;
    let _ = fs::rename(&tmp_path, &conn_path).or_else(|_| fs::copy(&tmp_path, &conn_path).map(|_| ()));
    let _ = fs::remove_file(&tmp_path);

    let state = ApiState {
        engine: Arc::clone(&engine),
        token,
        home,
        base_url,
    };

    let router = Router::new()
        .route("/", get(root_info))
        .route("/v1/health", get(health))
        .route("/v1/context", get(context))
        .route("/v1/board", get(board))
        .route("/v1/today", get(today))
        .route("/v1/next", get(next))
        .route("/v1/projects", get(projects))
        .route("/v1/tasks", get(list_tasks).post(create_task))
        .route(
            "/v1/tasks/{id}",
            get(get_task).patch(update_task).delete(delete_task),
        )
        .route("/v1/tasks/{id}/complete", post(complete_task))
        .route("/v1/tasks/{id}/reopen", post(reopen_task))
        .route("/v1/tasks/{id}/cancel", post(cancel_task))
        .route("/v1/tasks/{id}/snooze", post(snooze_task))
        .route("/v1/tasks/{id}/move", post(move_task))
        .route("/v1/ordering/undo", post(undo_order))
        .route("/v1/ordering/reset", post(reset_order))
        .route("/v1/reminders", get(list_reminders))
        .route("/v1/events", get(events_sse))
        .route("/v1/doctor", get(doctor))
        .with_state(state);

    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    engine.emit("runtime.started", None, None);
    Ok(conn_info)
}

fn check_auth(
    state: &ApiState,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> Result<(), Response> {
    let bearer = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(str::trim);
    let presented = bearer.or(query_token);
    if presented == Some(state.token.as_str()) {
        Ok(())
    } else {
        Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "error": {
                    "code": "UNAUTHORIZED",
                    "message": "missing or invalid token"
                }
            })),
        )
            .into_response())
    }
}

fn err_resp(err: EngineError) -> Response {
    let status = StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(err.to_error_body())).into_response()
}

fn hash_payload(scope: &str, body: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(scope.as_bytes());
    hasher.update(b":");
    hasher.update(body.to_string().as_bytes());
    hex::encode(hasher.finalize())
}

fn check_idempotency(
    state: &ApiState,
    headers: &HeaderMap,
    scope: &str,
    body: &Value,
) -> Result<Option<Response>, Response> {
    let Some(raw_key) = headers.get("idempotency-key").and_then(|v| v.to_str().ok()) else {
        return Ok(None);
    };
    let scoped_key = format!("{scope}:{raw_key}");
    let req_hash = hash_payload(scope, body);
    match state.engine.idempotency_get(&scoped_key) {
        Ok(Some((stored_hash, code, response_body))) => {
            if stored_hash != req_hash {
                return Err(err_resp(EngineError::IdempotencyMismatch(
                    "Idempotency-Key was already used with a different request".into(),
                )));
            }
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::OK);
            let parsed: Value = serde_json::from_str(&response_body).unwrap_or(json!({}));
            Ok(Some((status, [("Idempotent-Replayed", "true")], Json(parsed)).into_response()))
        }
        Ok(None) => Ok(None),
        Err(e) => Err(err_resp(e)),
    }
}

fn save_idempotency(
    state: &ApiState,
    headers: &HeaderMap,
    scope: &str,
    body: &Value,
    status: StatusCode,
    resp_json: &Value,
) {
    if let Some(raw_key) = headers.get("idempotency-key").and_then(|v| v.to_str().ok()) {
        let scoped_key = format!("{scope}:{raw_key}");
        let req_hash = hash_payload(scope, body);
        let _ = state
            .engine
            .idempotency_put(&scoped_key, &req_hash, status.as_u16(), &resp_json.to_string());
    }
}

// ---------------------------------------------------------------------------
// Route handlers
// ---------------------------------------------------------------------------

async fn root_info() -> Json<Value> {
    Json(json!({ "name": "todocue", "runtimeVersion": RUNTIME_VERSION }))
}

async fn health() -> Json<Value> {
    Json(json!({
        "ok": true,
        "runtimeVersion": RUNTIME_VERSION,
        "pid": std::process::id(),
    }))
}

async fn context(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    Json(state.engine.context()).into_response()
}

async fn board(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    match state.engine.board() {
        Ok(b) => Json(b).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn today(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    match state.engine.today_view() {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn next(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    match state.engine.next_view() {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn projects(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    match state.engine.projects() {
        Ok(p) => Json(json!({ "projects": p })).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn list_tasks(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Query(query): Query<ListTasksQuery>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    match state.engine.list_tasks(query) {
        Ok(tasks) => Json(json!({ "tasks": tasks })).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn create_task(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Json(raw): Json<Value>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    match check_idempotency(&state, &headers, "POST:/v1/tasks", &raw) {
        Ok(Some(replayed)) => return replayed,
        Err(r) => return r,
        Ok(None) => {}
    }
    let input: CreateTaskInput = match serde_json::from_value(raw.clone()) {
        Ok(v) => v,
        Err(e) => return err_resp(EngineError::Validation(e.to_string())),
    };
    match state.engine.create_task(input) {
        Ok(task) => {
            let body = json!({ "task": task });
            save_idempotency(&state, &headers, "POST:/v1/tasks", &raw, StatusCode::CREATED, &body);
            (StatusCode::CREATED, Json(body)).into_response()
        }
        Err(e) => err_resp(e),
    }
}

async fn get_task(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    match state.engine.get_task(&id) {
        Ok(task) => Json(json!({ "task": task, "series": null, "reminder": null })).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn update_task(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(raw): Json<Value>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    let scope = format!("PATCH:/v1/tasks/{id}");
    match check_idempotency(&state, &headers, &scope, &raw) {
        Ok(Some(replayed)) => return replayed,
        Err(r) => return r,
        Ok(None) => {}
    }
    let input: UpdateTaskInput = match serde_json::from_value(raw.clone()) {
        Ok(v) => v,
        Err(e) => return err_resp(EngineError::Validation(e.to_string())),
    };
    match state.engine.update_task(&id, input) {
        Ok(task) => {
            let body = json!({ "task": task });
            save_idempotency(&state, &headers, &scope, &raw, StatusCode::OK, &body);
            Json(body).into_response()
        }
        Err(e) => err_resp(e),
    }
}

async fn delete_task(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<VersionedAction>>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    let expected = body.and_then(|b| b.0.expected_version);
    match state.engine.delete_task(&id, expected) {
        Ok(task) => Json(json!({ "deleted": true, "task": task })).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn complete_task(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<VersionedAction>>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    let expected = body.and_then(|b| b.0.expected_version);
    match state.engine.complete_task(&id, expected) {
        Ok(task) => Json(json!({ "task": task })).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn reopen_task(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<VersionedAction>>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    let expected = body.and_then(|b| b.0.expected_version);
    match state.engine.reopen_task(&id, expected) {
        Ok(task) => Json(json!({ "task": task })).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn cancel_task(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<VersionedAction>>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    let expected = body.and_then(|b| b.0.expected_version);
    match state.engine.cancel_task(&id, expected) {
        Ok(task) => Json(json!({ "task": task })).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn snooze_task(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<SnoozeInput>>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    let input = body.map(|b| b.0).unwrap_or_default();
    match state.engine.snooze_task(&id, input) {
        Ok(task) => Json(json!({ "task": task })).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn move_task(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<MoveTaskInput>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    match state.engine.move_task(&id, input) {
        Ok(board) => Json(board).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn undo_order(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    match state.engine.undo_order() {
        Ok(board) => Json(board).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn reset_order(
    State(state): State<ApiState>,
    headers: HeaderMap,
    body: Option<Json<ResetOrderInput>>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    match state.engine.reset_order(body.and_then(|b| b.0.view)) {
        Ok(board) => Json(board).into_response(),
        Err(e) => err_resp(e),
    }
}

#[derive(serde::Deserialize)]
struct RemindersQuery {
    status: Option<String>,
}

async fn list_reminders(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Query(q): Query<RemindersQuery>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    match state.engine.list_reminders(q.status) {
        Ok(reminders) => Json(json!({ "reminders": reminders })).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn doctor(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_auth(&state, &headers, None) {
        return r;
    }
    Json(json!({
        "ok": true,
        "home": state.home.to_string_lossy(),
        "databasePath": crate::db::database_path(&state.home).to_string_lossy(),
        "schemaVersion": crate::db::CURRENT_SCHEMA_VERSION,
        "baseUrl": state.base_url,
        "runtimeVersion": RUNTIME_VERSION,
        "platform": std::env::consts::OS,
    }))
    .into_response()
}

#[derive(serde::Deserialize)]
struct SseQuery {
    token: Option<String>,
}

async fn events_sse(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Query(q): Query<SseQuery>,
) -> Response {
    if let Err(r) = check_auth(&state, &headers, q.token.as_deref()) {
        return r;
    }

    let last_id = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());

    let rx = state.engine.subscribe();
    let replay = last_id.map(|id| state.engine.replay_since(id)).unwrap_or_default();

    let replay_stream = tokio_stream::iter(replay.into_iter().map(event_to_sse));
    let live_stream = BroadcastStream::new(rx).filter_map(|item| match item {
        Ok(ev) => Some(event_to_sse(ev)),
        Err(_) => None,
    });

    let stream = replay_stream.chain(live_stream);
    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("ping"))
        .into_response()
}

fn event_to_sse(ev: RuntimeEvent) -> Result<Event, Infallible> {
    let data = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into());
    Ok(Event::default()
        .id(ev.seq.to_string())
        .event(ev.event_type)
        .data(data))
}
