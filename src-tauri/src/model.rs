use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

pub const RUNTIME_VERSION: &str = "0.10.3-win";

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("Version conflict on {id}: expected {expected}, current {current}")]
    VersionConflict {
        id: String,
        expected: i64,
        current: i64,
    },
    #[error("{0}")]
    InvalidState(String),
    #[error("{0}")]
    IdempotencyMismatch(String),
    #[error("Internal error: {0}")]
    Internal(String),
}

impl EngineError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Validation(_) => "VALIDATION_ERROR",
            Self::NotFound(_) => "NOT_FOUND",
            Self::VersionConflict { .. } => "VERSION_CONFLICT",
            Self::InvalidState(_) => "INVALID_STATE",
            Self::IdempotencyMismatch(_) => "IDEMPOTENCY_MISMATCH",
            Self::Internal(_) => "INTERNAL",
        }
    }

    pub fn http_status(&self) -> u16 {
        match self {
            Self::Validation(_) => 400,
            Self::NotFound(_) => 404,
            Self::VersionConflict { .. } | Self::InvalidState(_) => 409,
            Self::IdempotencyMismatch(_) => 422,
            Self::Internal(_) => 500,
        }
    }

    pub fn to_error_body(&self) -> serde_json::Value {
        let mut inner = serde_json::json!({
            "code": self.code(),
            "message": self.to_string(),
        });
        if let Self::VersionConflict {
            id,
            expected,
            current,
        } = self
        {
            inner["details"] = serde_json::json!({
                "id": id,
                "expectedVersion": expected,
                "currentVersion": current,
            });
        }
        serde_json::json!({ "error": inner })
    }
}

impl From<rusqlite::Error> for EngineError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Internal(value.to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentMeta {
    pub id: String,
    pub task_id: String,
    pub name: String,
    pub media_type: String,
    pub size: i64,
    pub sha256: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    pub notes: Option<String>,
    pub project: Option<String>,
    pub priority: String,
    pub estimate_minutes: Option<i64>,
    pub scheduled_date: Option<String>,
    pub scheduled_at: Option<String>,
    pub due_date: Option<String>,
    pub due_at: Option<String>,
    pub reminder_at: Option<String>,
    pub timezone: String,
    pub status: String,
    pub completed_at: Option<String>,
    pub series_id: Option<String>,
    pub occurrence_date: Option<String>,
    pub version: i64,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub attachments: Vec<AttachmentMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: String,
    pub task_id: String,
    pub fire_at: String,
    pub status: String,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub submitted_at: Option<String>,
    pub channel: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextInfo {
    pub now: String,
    pub timezone: String,
    pub today: String,
    pub local_now: String,
    pub weekday: u32,
    pub runtime_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodayItem {
    pub task: Task,
    pub reasons: Vec<String>,
    pub section: String, // "overdue" | "must" | "scheduled"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodayResult {
    pub date: String,
    pub timezone: String,
    pub now: String,
    pub remaining: usize,
    pub items: Vec<TodayItem>,
    pub completed: Vec<Task>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextCandidate {
    pub task: Task,
    pub group: String, // "overdue" | "due_today" | "scheduled_reached" | "unscheduled"
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextResult {
    pub now: String,
    pub timezone: String,
    pub next: Option<NextCandidate>,
    pub candidates: Vec<NextCandidate>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OrderedGroup {
    pub view: String, // "today" | "upcoming" | "all"
    pub key: String,  // e.g. section/date/project key
    pub task_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OrderingState {
    pub revision: i64,
    pub groups: Vec<OrderedGroup>,
    pub can_undo: bool,
    pub has_custom_order: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardResult {
    pub context: ContextInfo,
    pub today: TodayResult,
    pub next: NextResult,
    pub tasks: Vec<Task>,
    pub projects: Vec<String>,
    pub ordering: OrderingState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeEvent {
    pub seq: u64,
    #[serde(rename = "type")]
    pub event_type: String,
    pub at: String,
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    pub base_url: String,
    pub token: String,
    pub pid: u32,
    pub started_at: String,
    pub runtime_version: String,
}

// ---------------------------------------------------------------------------
// Input DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CreateTaskInput {
    pub title: String,
    pub notes: Option<String>,
    pub project: Option<String>,
    pub priority: Option<String>,
    pub estimate_minutes: Option<i64>,
    pub scheduled_date: Option<String>,
    pub scheduled_at: Option<String>,
    pub due_date: Option<String>,
    pub due_at: Option<String>,
    pub reminder_at: Option<String>,
    pub timezone: Option<String>,
}

/// Three-state patch field: absent = keep, null = clear, value = set.
#[derive(Debug, Clone, Default)]
pub enum PatchField<T> {
    #[default]
    Missing,
    Null,
    Value(T),
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for PatchField<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Option::<T>::deserialize(deserializer).map(|opt| match opt {
            Some(v) => PatchField::Value(v),
            None => PatchField::Null,
        })
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTaskInput {
    pub expected_version: Option<i64>,
    pub title: Option<String>,
    #[serde(default)]
    pub notes: PatchField<String>,
    #[serde(default)]
    pub project: PatchField<String>,
    pub priority: Option<String>,
    #[serde(default)]
    pub estimate_minutes: PatchField<i64>,
    #[serde(default)]
    pub scheduled_date: PatchField<String>,
    #[serde(default)]
    pub scheduled_at: PatchField<String>,
    #[serde(default)]
    pub due_date: PatchField<String>,
    #[serde(default)]
    pub due_at: PatchField<String>,
    #[serde(default)]
    pub reminder_at: PatchField<String>,
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VersionedAction {
    pub expected_version: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SnoozeInput {
    pub expected_version: Option<i64>,
    pub minutes: Option<i64>,
    pub until: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MoveTaskInput {
    pub view: String, // "today" | "upcoming" | "all"
    pub group_key: String,
    pub ordered_ids: Vec<String>,
    /// Optional target date (YYYY-MM-DD) when dragging across dates in Upcoming
    pub target_date: Option<String>,
    /// Optional target project (empty string or null clears project) when dragging across projects in All
    #[serde(default)]
    pub target_project: PatchField<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResetOrderInput {
    pub view: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListTasksQuery {
    pub status: Option<String>,
    pub project: Option<String>,
    pub q: Option<String>,
    pub limit: Option<usize>,
}
