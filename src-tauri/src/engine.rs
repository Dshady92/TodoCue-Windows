use crate::model::*;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tokio::sync::broadcast;
use uuid::Uuid;

const EVENT_BUFFER_LIMIT: usize = 500;

pub struct TaskEngine {
    db: Mutex<Connection>,
    timezone: String,
    tz: Tz,
    seq: AtomicU64,
    events_tx: broadcast::Sender<RuntimeEvent>,
    recent_events: Mutex<VecDeque<RuntimeEvent>>,
}

impl TaskEngine {
    pub fn new(conn: Connection) -> Result<Self, EngineError> {
        let timezone = resolve_timezone(&conn);
        let tz: Tz = timezone.parse().unwrap_or(chrono_tz::Asia::Shanghai);
        let (events_tx, _) = broadcast::channel(256);
        Ok(Self {
            db: Mutex::new(conn),
            timezone,
            tz,
            seq: AtomicU64::new(0),
            events_tx,
            recent_events: Mutex::new(VecDeque::with_capacity(EVENT_BUFFER_LIMIT)),
        })
    }

    pub fn timezone(&self) -> &str {
        &self.timezone
    }

    pub fn subscribe(&self) -> broadcast::Receiver<RuntimeEvent> {
        self.events_tx.subscribe()
    }

    pub fn replay_since(&self, last_seq: u64) -> Vec<RuntimeEvent> {
        let guard = self.recent_events.lock().unwrap();
        guard
            .iter()
            .filter(|ev| ev.seq > last_seq)
            .cloned()
            .collect()
    }

    pub fn emit(&self, event_type: &str, id: Option<String>, related: Option<HashMap<String, String>>) {
        let seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        let ev = RuntimeEvent {
            seq,
            event_type: event_type.to_string(),
            at: now_utc_iso(),
            id,
            related,
        };
        {
            let mut recent = self.recent_events.lock().unwrap();
            if recent.len() >= EVENT_BUFFER_LIMIT {
                recent.pop_front();
            }
            recent.push_back(ev.clone());
        }
        let _ = self.events_tx.send(ev);
    }

    pub fn context(&self) -> ContextInfo {
        let now = Utc::now();
        let local = now.with_timezone(&self.tz);
        let today = local.format("%Y-%m-%d").to_string();
        let local_now = local.format("%Y-%m-%dT%H:%M:%S").to_string();
        ContextInfo {
            now: format_utc_iso(now),
            timezone: self.timezone.clone(),
            today,
            local_now,
            weekday: local.weekday().number_from_monday(),
            runtime_version: RUNTIME_VERSION.to_string(),
        }
    }

    pub fn idempotency_get(&self, key: &str) -> Result<Option<(String, u16, String)>, EngineError> {
        let db = self.db.lock().unwrap();
        let row = db
            .query_row(
                "SELECT request_hash, status_code, response_body FROM idempotency WHERE key = ?1",
                params![key],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, u16>(1)?, r.get::<_, String>(2)?)),
            )
            .optional()?;
        Ok(row)
    }

    pub fn idempotency_put(
        &self,
        key: &str,
        request_hash: &str,
        status_code: u16,
        response_body: &str,
    ) -> Result<(), EngineError> {
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT OR REPLACE INTO idempotency(key, request_hash, status_code, response_body, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![key, request_hash, status_code, response_body, now_utc_iso()],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Tasks CRUD
    // -----------------------------------------------------------------------

    pub fn create_task(&self, input: CreateTaskInput) -> Result<Task, EngineError> {
        let title = input.title.trim().to_string();
        if title.is_empty() || title.chars().count() > 500 {
            return Err(EngineError::Validation("Title must be 1..=500 characters".into()));
        }
        let priority = normalize_priority(input.priority.as_deref())?;
        let tz_str = input.timezone.unwrap_or_else(|| self.timezone.clone());
        let tz = parse_tz(&tz_str)?;

        if input.scheduled_date.is_some() && input.scheduled_at.is_some() {
            return Err(EngineError::Validation(
                "scheduledDate and scheduledAt are mutually exclusive".into(),
            ));
        }
        if input.due_date.is_some() && input.due_at.is_some() {
            return Err(EngineError::Validation(
                "dueDate and dueAt are mutually exclusive".into(),
            ));
        }

        let scheduled_date = normalize_opt_date(input.scheduled_date)?;
        let scheduled_at = normalize_opt_instant(input.scheduled_at, tz)?;
        let due_date = normalize_opt_date(input.due_date)?;
        let due_at = normalize_opt_instant(input.due_at, tz)?;
        let reminder_at = normalize_opt_instant(input.reminder_at, tz)?;
        let project = clean_opt_string(input.project);
        let notes = clean_opt_string(input.notes);

        if let Some(est) = input.estimate_minutes {
            if !(0..=24 * 60 * 30).contains(&est) {
                return Err(EngineError::Validation("estimateMinutes out of range".into()));
            }
        }

        let now = now_utc_iso();
        let id = format!("t_{}", Uuid::new_v4().simple());
        let task = Task {
            id: id.clone(),
            title,
            notes,
            project,
            priority,
            estimate_minutes: input.estimate_minutes,
            scheduled_date,
            scheduled_at,
            due_date,
            due_at,
            reminder_at: reminder_at.clone(),
            timezone: tz_str,
            status: "todo".to_string(),
            completed_at: None,
            series_id: None,
            occurrence_date: None,
            version: 1,
            created_at: now.clone(),
            updated_at: now.clone(),
            attachments: vec![],
        };

        {
            let db = self.db.lock().unwrap();
            db.execute(
                "INSERT INTO tasks (
                   id, title, notes, project, priority, estimate_minutes,
                   scheduled_date, scheduled_at, due_date, due_at, reminder_at,
                   timezone, status, completed_at, series_id, occurrence_date,
                   version, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
                params![
                    task.id,
                    task.title,
                    task.notes,
                    task.project,
                    task.priority,
                    task.estimate_minutes,
                    task.scheduled_date,
                    task.scheduled_at,
                    task.due_date,
                    task.due_at,
                    task.reminder_at,
                    task.timezone,
                    task.status,
                    task.completed_at,
                    task.series_id,
                    task.occurrence_date,
                    task.version,
                    task.created_at,
                    task.updated_at,
                ],
            )?;
            if let Some(fire_at) = &reminder_at {
                sync_reminder(&db, &task.id, Some(fire_at), &now)?;
            }
        }

        self.emit("task.created", Some(id), None);
        Ok(task)
    }

    pub fn get_task(&self, id: &str) -> Result<Task, EngineError> {
        let db = self.db.lock().unwrap();
        fetch_task(&db, id)
    }

    pub fn update_task(&self, id: &str, input: UpdateTaskInput) -> Result<Task, EngineError> {
        let updated = {
            let db = self.db.lock().unwrap();
            let mut task = fetch_task(&db, id)?;
            check_version(&task, input.expected_version)?;

            let prev_reminder = task.reminder_at.clone();

            if let Some(title) = input.title {
                let t = title.trim().to_string();
                if t.is_empty() || t.chars().count() > 500 {
                    return Err(EngineError::Validation("Title must be 1..=500 characters".into()));
                }
                task.title = t;
            }
            if let Some(priority) = input.priority {
                task.priority = normalize_priority(Some(&priority))?;
            }
            if let Some(tz_str) = input.timezone {
                let _ = parse_tz(&tz_str)?;
                task.timezone = tz_str;
            }
            let tz = parse_tz(&task.timezone)?;

            match input.notes {
                PatchField::Missing => {}
                PatchField::Null => task.notes = None,
                PatchField::Value(v) => task.notes = clean_opt_string(Some(v)),
            }
            match input.project {
                PatchField::Missing => {}
                PatchField::Null => task.project = None,
                PatchField::Value(v) => task.project = clean_opt_string(Some(v)),
            }
            match input.estimate_minutes {
                PatchField::Missing => {}
                PatchField::Null => task.estimate_minutes = None,
                PatchField::Value(v) => {
                    if !(0..=24 * 60 * 30).contains(&v) {
                        return Err(EngineError::Validation("estimateMinutes out of range".into()));
                    }
                    task.estimate_minutes = Some(v);
                }
            }
            match input.scheduled_date {
                PatchField::Missing => {}
                PatchField::Null => task.scheduled_date = None,
                PatchField::Value(v) => {
                    task.scheduled_date = normalize_opt_date(Some(v))?;
                    task.scheduled_at = None;
                }
            }
            match input.scheduled_at {
                PatchField::Missing => {}
                PatchField::Null => task.scheduled_at = None,
                PatchField::Value(v) => {
                    task.scheduled_at = normalize_opt_instant(Some(v), tz)?;
                    task.scheduled_date = None;
                }
            }
            match input.due_date {
                PatchField::Missing => {}
                PatchField::Null => task.due_date = None,
                PatchField::Value(v) => {
                    task.due_date = normalize_opt_date(Some(v))?;
                    task.due_at = None;
                }
            }
            match input.due_at {
                PatchField::Missing => {}
                PatchField::Null => task.due_at = None,
                PatchField::Value(v) => {
                    task.due_at = normalize_opt_instant(Some(v), tz)?;
                    task.due_date = None;
                }
            }
            match input.reminder_at {
                PatchField::Missing => {}
                PatchField::Null => task.reminder_at = None,
                PatchField::Value(v) => {
                    task.reminder_at = normalize_opt_instant(Some(v), tz)?;
                }
            }

            let now = now_utc_iso();
            task.version += 1;
            task.updated_at = now.clone();

            persist_task_update(&db, &task)?;
            if task.reminder_at != prev_reminder && task.status == "todo" {
                sync_reminder(&db, &task.id, task.reminder_at.as_deref(), &now)?;
            }
            task
        };

        self.emit("task.updated", Some(updated.id.clone()), None);
        Ok(updated)
    }

    pub fn complete_task(&self, id: &str, expected_version: Option<i64>) -> Result<Task, EngineError> {
        let updated = {
            let db = self.db.lock().unwrap();
            let mut task = fetch_task(&db, id)?;
            check_version(&task, expected_version)?;
            if task.status == "done" {
                return Ok(task);
            }
            let now = now_utc_iso();
            task.status = "done".to_string();
            task.completed_at = Some(now.clone());
            task.version += 1;
            task.updated_at = now.clone();
            persist_task_update(&db, &task)?;
            cancel_pending_reminders(&db, &task.id, &now)?;
            task
        };
        self.emit("task.updated", Some(updated.id.clone()), None);
        Ok(updated)
    }

    pub fn reopen_task(&self, id: &str, expected_version: Option<i64>) -> Result<Task, EngineError> {
        let updated = {
            let db = self.db.lock().unwrap();
            let mut task = fetch_task(&db, id)?;
            check_version(&task, expected_version)?;
            if task.status == "todo" {
                return Ok(task);
            }
            let now = now_utc_iso();
            task.status = "todo".to_string();
            task.completed_at = None;
            task.version += 1;
            task.updated_at = now.clone();
            persist_task_update(&db, &task)?;
            // Only re-schedule future reminders, never re-send past reminders
            if let Some(rem) = &task.reminder_at {
                if rem.as_str() > now.as_str() {
                    sync_reminder(&db, &task.id, Some(rem), &now)?;
                }
            }
            task
        };
        self.emit("task.updated", Some(updated.id.clone()), None);
        Ok(updated)
    }

    pub fn cancel_task(&self, id: &str, expected_version: Option<i64>) -> Result<Task, EngineError> {
        let updated = {
            let db = self.db.lock().unwrap();
            let mut task = fetch_task(&db, id)?;
            check_version(&task, expected_version)?;
            let now = now_utc_iso();
            task.status = "cancelled".to_string();
            task.completed_at = None;
            task.version += 1;
            task.updated_at = now.clone();
            persist_task_update(&db, &task)?;
            cancel_pending_reminders(&db, &task.id, &now)?;
            task
        };
        self.emit("task.updated", Some(updated.id.clone()), None);
        Ok(updated)
    }

    pub fn snooze_task(&self, id: &str, input: SnoozeInput) -> Result<Task, EngineError> {
        let updated = {
            let db = self.db.lock().unwrap();
            let mut task = fetch_task(&db, id)?;
            check_version(&task, input.expected_version)?;
            let tz = parse_tz(&task.timezone)?;
            let fire_at = if let Some(until) = input.until {
                normalize_opt_instant(Some(until), tz)?
                    .ok_or_else(|| EngineError::Validation("Invalid until timestamp".into()))?
            } else {
                let mins = input.minutes.unwrap_or(10).clamp(1, 24 * 60 * 7);
                format_utc_iso(Utc::now() + Duration::minutes(mins))
            };
            let now = now_utc_iso();
            task.reminder_at = Some(fire_at.clone());
            task.version += 1;
            task.updated_at = now.clone();
            persist_task_update(&db, &task)?;
            sync_reminder(&db, &task.id, Some(&fire_at), &now)?;
            task
        };
        self.emit("task.updated", Some(updated.id.clone()), None);
        Ok(updated)
    }

    pub fn delete_task(&self, id: &str, expected_version: Option<i64>) -> Result<Task, EngineError> {
        let deleted = {
            let db = self.db.lock().unwrap();
            let task = fetch_task(&db, id)?;
            check_version(&task, expected_version)?;
            db.execute("DELETE FROM reminders WHERE task_id = ?1", params![id])?;
            db.execute("DELETE FROM attachments WHERE task_id = ?1", params![id])?;
            db.execute("DELETE FROM tasks WHERE id = ?1", params![id])?;
            task
        };
        self.emit("task.deleted", Some(deleted.id.clone()), None);
        Ok(deleted)
    }

    pub fn list_tasks(&self, query: ListTasksQuery) -> Result<Vec<Task>, EngineError> {
        let db = self.db.lock().unwrap();
        let all = fetch_all_tasks(&db)?;
        let now = Utc::now();
        let today = local_date_of(now, self.tz);

        let statuses: Option<Vec<String>> = query.status.map(|s| {
            s.split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect()
        });
        let q_lower = query.q.as_deref().map(|s| s.trim().to_lowercase());

        let mut filtered: Vec<Task> = all
            .into_iter()
            .filter(|t| {
                if let Some(ref st) = statuses {
                    if !st.contains(&t.status) {
                        return false;
                    }
                }
                if let Some(ref proj) = query.project {
                    if t.project.as_deref() != Some(proj.as_str()) {
                        return false;
                    }
                }
                if let Some(ref q) = q_lower {
                    if !q.is_empty() {
                        let in_title = t.title.to_lowercase().contains(q);
                        let in_notes = t
                            .notes
                            .as_deref()
                            .is_some_and(|n| n.to_lowercase().contains(q));
                        let in_proj = t
                            .project
                            .as_deref()
                            .is_some_and(|p| p.to_lowercase().contains(q));
                        if !in_title && !in_notes && !in_proj {
                            return false;
                        }
                    }
                }
                true
            })
            .collect();

        filtered.sort_by(|a, b| compare_tasks(a, b, now, &today, self.tz));
        if let Some(limit) = query.limit {
            filtered.truncate(limit);
        }
        Ok(filtered)
    }

    pub fn projects(&self) -> Result<Vec<String>, EngineError> {
        let db = self.db.lock().unwrap();
        let mut stmt = db.prepare(
            "SELECT DISTINCT project FROM tasks WHERE project IS NOT NULL AND TRIM(project) != '' ORDER BY project ASC",
        )?;
        let projects = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(projects)
    }

    // -----------------------------------------------------------------------
    // Views: Today, Next, Board
    // -----------------------------------------------------------------------

    pub fn today_view(&self) -> Result<TodayResult, EngineError> {
        let db = self.db.lock().unwrap();
        let all = fetch_all_tasks(&db)?;
        let ordering = load_ordering(&db)?;
        Ok(compute_today_view(&all, &ordering, Utc::now(), self.tz, &self.timezone))
    }

    pub fn next_view(&self) -> Result<NextResult, EngineError> {
        let db = self.db.lock().unwrap();
        let all = fetch_all_tasks(&db)?;
        let ordering = load_ordering(&db)?;
        let now = Utc::now();
        let today = compute_today_view(&all, &ordering, now, self.tz, &self.timezone);
        Ok(compute_next_view(&all, &today, now, self.tz, &self.timezone))
    }

    pub fn board(&self) -> Result<BoardResult, EngineError> {
        let db = self.db.lock().unwrap();
        let all = fetch_all_tasks(&db)?;
        let ordering = load_ordering(&db)?;
        let now = Utc::now();
        let today_str = local_date_of(now, self.tz);

        let context = self.context();
        let today = compute_today_view(&all, &ordering, now, self.tz, &self.timezone);
        let next = compute_next_view(&all, &today, now, self.tz, &self.timezone);

        let mut projects_set = BTreeSet::new();
        for t in &all {
            if let Some(p) = &t.project {
                if !p.trim().is_empty() {
                    projects_set.insert(p.clone());
                }
            }
        }

        let mut tasks = all;
        tasks.sort_by(|a, b| compare_tasks(a, b, now, &today_str, self.tz));

        Ok(BoardResult {
            context,
            today,
            next,
            tasks,
            projects: projects_set.into_iter().collect(),
            ordering,
        })
    }

    // -----------------------------------------------------------------------
    // Custom Drag & Drop Ordering (with Undo + Reset)
    // -----------------------------------------------------------------------

    pub fn move_task(&self, task_id: &str, input: MoveTaskInput) -> Result<BoardResult, EngineError> {
        if !["today", "upcoming", "all"].contains(&input.view.as_str()) {
            return Err(EngineError::Validation("view must be today, upcoming, or all".into()));
        }

        {
            let db = self.db.lock().unwrap();
            let mut task = fetch_task(&db, task_id)?;
            let mut changed_task = false;
            let now = now_utc_iso();

            // Support cross-date move in Upcoming
            if let Some(target_date) = input.target_date {
                let d = normalize_opt_date(Some(target_date))?;
                if task.scheduled_date != d || task.scheduled_at.is_some() {
                    // Preserve local clock time if task had scheduled_at
                    if let (Some(sa), Some(ref new_d)) = (&task.scheduled_at, &d) {
                        if let Ok(dt) = DateTime::parse_from_rfc3339(sa) {
                            let tz = parse_tz(&task.timezone).unwrap_or(self.tz);
                            let time_part = dt.with_timezone(&tz).format("%H:%M:%S").to_string();
                            let combined = format!("{new_d}T{time_part}");
                            task.scheduled_at = normalize_opt_instant(Some(combined), tz)?;
                            task.scheduled_date = None;
                        } else {
                            task.scheduled_date = d;
                            task.scheduled_at = None;
                        }
                    } else {
                        task.scheduled_date = d;
                        task.scheduled_at = None;
                    }
                    changed_task = true;
                }
            }

            // Support cross-project move in All
            match input.target_project {
                PatchField::Missing => {}
                PatchField::Null => {
                    if task.project.is_some() {
                        task.project = None;
                        changed_task = true;
                    }
                }
                PatchField::Value(p) => {
                    let cleaned = clean_opt_string(Some(p));
                    if task.project != cleaned {
                        task.project = cleaned;
                        changed_task = true;
                    }
                }
            }

            if changed_task {
                task.version += 1;
                task.updated_at = now;
                persist_task_update(&db, &task)?;
            }

            // Snapshot previous groups for undo, then update group ordering
            let prev_json: String = db
                .query_row("SELECT groups FROM list_ordering WHERE singleton = 1", [], |r| r.get(0))
                .unwrap_or_else(|_| "[]".to_string());
            let mut groups: Vec<OrderedGroup> = serde_json::from_str(&prev_json).unwrap_or_default();

            groups.retain(|g| !(g.view == input.view && g.key == input.group_key));
            groups.push(OrderedGroup {
                view: input.view,
                key: input.group_key,
                task_ids: input.ordered_ids,
            });

            let next_json = serde_json::to_string(&groups)
                .map_err(|e| EngineError::Internal(e.to_string()))?;
            db.execute(
                "UPDATE list_ordering SET revision = revision + 1, groups = ?1, undo = ?2 WHERE singleton = 1",
                params![next_json, prev_json],
            )?;
        }

        self.emit("task.updated", Some(task_id.to_string()), None);
        self.board()
    }

    pub fn undo_order(&self) -> Result<BoardResult, EngineError> {
        {
            let db = self.db.lock().unwrap();
            let undo_json: Option<String> = db
                .query_row("SELECT undo FROM list_ordering WHERE singleton = 1", [], |r| r.get(0))
                .optional()?
                .flatten();
            if let Some(prev) = undo_json {
                db.execute(
                    "UPDATE list_ordering SET revision = revision + 1, groups = ?1, undo = NULL WHERE singleton = 1",
                    params![prev],
                )?;
            }
        }
        self.emit("task.updated", None, None);
        self.board()
    }

    pub fn reset_order(&self, view: Option<String>) -> Result<BoardResult, EngineError> {
        {
            let db = self.db.lock().unwrap();
            let prev_json: String = db
                .query_row("SELECT groups FROM list_ordering WHERE singleton = 1", [], |r| r.get(0))
                .unwrap_or_else(|_| "[]".to_string());
            let mut groups: Vec<OrderedGroup> = serde_json::from_str(&prev_json).unwrap_or_default();
            if let Some(v) = view {
                groups.retain(|g| g.view != v);
            } else {
                groups.clear();
            }
            let next_json = serde_json::to_string(&groups)
                .map_err(|e| EngineError::Internal(e.to_string()))?;
            db.execute(
                "UPDATE list_ordering SET revision = revision + 1, groups = ?1, undo = ?2 WHERE singleton = 1",
                params![next_json, prev_json],
            )?;
        }
        self.emit("task.updated", None, None);
        self.board()
    }

    // -----------------------------------------------------------------------
    // Reminders (Scheduler support)
    // -----------------------------------------------------------------------

    pub fn list_reminders(&self, status: Option<String>) -> Result<Vec<Reminder>, EngineError> {
        let db = self.db.lock().unwrap();
        let sql = if status.is_some() {
            "SELECT id, task_id, fire_at, status, attempts, last_error, submitted_at, channel, created_at, updated_at
             FROM reminders WHERE status = ?1 ORDER BY fire_at ASC LIMIT 200"
        } else {
            "SELECT id, task_id, fire_at, status, attempts, last_error, submitted_at, channel, created_at, updated_at
             FROM reminders ORDER BY fire_at DESC LIMIT 200"
        };
        let mut stmt = db.prepare(sql)?;
        let rows = if let Some(st) = status {
            stmt.query_map(params![st], map_reminder_row)?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            stmt.query_map([], map_reminder_row)?
                .collect::<Result<Vec<_>, _>>()?
        };
        Ok(rows)
    }

    /// Finds due pending reminders (fire_at <= now) for todo tasks and marks them submitted/missed.
    pub fn claim_due_reminders(&self) -> Result<Vec<(Reminder, Task, bool)>, EngineError> {
        let now_dt = Utc::now();
        let now_iso = format_utc_iso(now_dt);
        let late_cutoff = format_utc_iso(now_dt - Duration::minutes(2));

        let claimed = {
            let db = self.db.lock().unwrap();
            let mut stmt = db.prepare(
                "SELECT r.id, r.task_id, r.fire_at, r.status, r.attempts, r.last_error, r.submitted_at, r.channel, r.created_at, r.updated_at
                 FROM reminders r
                 INNER JOIN tasks t ON t.id = r.task_id
                 WHERE r.status = 'pending' AND t.status = 'todo' AND r.fire_at <= ?1
                 ORDER BY r.fire_at ASC",
            )?;
            let due: Vec<Reminder> = stmt
                .query_map(params![now_iso], map_reminder_row)?
                .collect::<Result<Vec<_>, _>>()?;
            drop(stmt);

            let mut results = Vec::new();
            for mut rem in due {
                let late = rem.fire_at < late_cutoff;
                let next_status = if late { "missed" } else { "submitted" };
                db.execute(
                    "UPDATE reminders
                     SET status = ?1, attempts = attempts + 1, submitted_at = ?2, channel = 'windows-toast', cue_emitted_at = ?2, updated_at = ?2
                     WHERE id = ?3",
                    params![next_status, now_iso, rem.id],
                )?;
                rem.status = next_status.to_string();
                rem.attempts += 1;
                rem.submitted_at = Some(now_iso.clone());
                rem.channel = Some("windows-toast".to_string());
                rem.updated_at = now_iso.clone();
                if let Ok(task) = fetch_task(&db, &rem.task_id) {
                    results.push((rem, task, late));
                }
            }
            results
        };

        for (rem, task, late) in &claimed {
            let mut related = HashMap::new();
            related.insert("taskId".into(), task.id.clone());
            related.insert("title".into(), task.title.clone());
            related.insert("fireAt".into(), rem.fire_at.clone());
            related.insert("late".into(), late.to_string());
            self.emit("reminder.fired", Some(rem.id.clone()), Some(related));
        }
        Ok(claimed)
    }
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn resolve_timezone(conn: &Connection) -> String {
    if let Ok(Some(stored)) = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'timezone'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()
    {
        if stored.parse::<Tz>().is_ok() {
            return stored;
        }
    }
    let detected = iana_time_zone::get_timezone().unwrap_or_else(|_| "Asia/Shanghai".to_string());
    let valid = if detected.parse::<Tz>().is_ok() {
        detected
    } else {
        "Asia/Shanghai".to_string()
    };
    let _ = conn.execute(
        "INSERT INTO settings(key, value) VALUES ('timezone', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![valid],
    );
    valid
}

fn now_utc_iso() -> String {
    format_utc_iso(Utc::now())
}

fn format_utc_iso(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn parse_tz(tz: &str) -> Result<Tz, EngineError> {
    tz.parse::<Tz>()
        .map_err(|_| EngineError::Validation(format!("Invalid IANA timezone: {tz}")))
}

fn normalize_priority(p: Option<&str>) -> Result<String, EngineError> {
    match p.unwrap_or("none") {
        "none" | "low" | "medium" | "high" => Ok(p.unwrap_or("none").to_string()),
        other => Err(EngineError::Validation(format!("Invalid priority: {other}"))),
    }
}

fn priority_rank(p: &str) -> i32 {
    match p {
        "high" => 3,
        "medium" => 2,
        "low" => 1,
        _ => 0,
    }
}

fn clean_opt_string(v: Option<String>) -> Option<String> {
    v.and_then(|s| {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    })
}

fn normalize_opt_date(v: Option<String>) -> Result<Option<String>, EngineError> {
    match v {
        None => Ok(None),
        Some(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
                .map_err(|_| EngineError::Validation(format!("Expected YYYY-MM-DD, got {trimmed}")))?;
            Ok(Some(trimmed.to_string()))
        }
    }
}

fn normalize_opt_instant(v: Option<String>, tz: Tz) -> Result<Option<String>, EngineError> {
    match v {
        None => Ok(None),
        Some(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
                return Ok(Some(format_utc_iso(dt.with_timezone(&Utc))));
            }
            // Local ISO date-time without offset (e.g. "2026-12-10T09:30" or "2026-12-10T09:30:00")
            let parsed_naive = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S")
                .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M"))
                .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S"))
                .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M"))
                .map_err(|_| {
                    EngineError::Validation(format!("Invalid ISO-8601 timestamp: {trimmed}"))
                })?;
            let local_dt = tz
                .from_local_datetime(&parsed_naive)
                .earliest()
                .ok_or_else(|| {
                    EngineError::Validation(format!("Non-existent local time: {trimmed}"))
                })?;
            Ok(Some(format_utc_iso(local_dt.with_timezone(&Utc))))
        }
    }
}

fn local_date_of(dt: DateTime<Utc>, tz: Tz) -> String {
    dt.with_timezone(&tz).format("%Y-%m-%d").to_string()
}

fn local_date_of_iso(iso: &str, tz: Tz) -> Option<String> {
    DateTime::parse_from_rfc3339(iso)
        .ok()
        .map(|dt| dt.with_timezone(&tz).format("%Y-%m-%d").to_string())
}

fn local_hm_of_iso(iso: &str, tz: Tz) -> String {
    DateTime::parse_from_rfc3339(iso)
        .map(|dt| dt.with_timezone(&tz).format("%H:%M").to_string())
        .unwrap_or_default()
}

fn check_version(task: &Task, expected: Option<i64>) -> Result<(), EngineError> {
    if let Some(exp) = expected {
        if task.version != exp {
            return Err(EngineError::VersionConflict {
                id: task.id.clone(),
                expected: exp,
                current: task.version,
            });
        }
    }
    Ok(())
}

fn map_task_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get("id")?,
        title: r.get("title")?,
        notes: r.get("notes")?,
        project: r.get("project")?,
        priority: r.get("priority")?,
        estimate_minutes: r.get("estimate_minutes")?,
        scheduled_date: r.get("scheduled_date")?,
        scheduled_at: r.get("scheduled_at")?,
        due_date: r.get("due_date")?,
        due_at: r.get("due_at")?,
        reminder_at: r.get("reminder_at")?,
        timezone: r.get("timezone")?,
        status: r.get("status")?,
        completed_at: r.get("completed_at")?,
        series_id: r.get("series_id")?,
        occurrence_date: r.get("occurrence_date")?,
        version: r.get("version")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        attachments: vec![],
    })
}

fn map_reminder_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Reminder> {
    Ok(Reminder {
        id: r.get(0)?,
        task_id: r.get(1)?,
        fire_at: r.get(2)?,
        status: r.get(3)?,
        attempts: r.get(4)?,
        last_error: r.get(5)?,
        submitted_at: r.get(6)?,
        channel: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
    })
}

fn fetch_task(db: &Connection, id: &str) -> Result<Task, EngineError> {
    let mut task = db
        .query_row("SELECT * FROM tasks WHERE id = ?1", params![id], map_task_row)
        .optional()?
        .ok_or_else(|| EngineError::NotFound(format!("Task not found: {id}")))?;
    task.attachments = fetch_attachments(db, &task.id)?;
    Ok(task)
}

fn fetch_all_tasks(db: &Connection) -> Result<Vec<Task>, EngineError> {
    let mut stmt = db.prepare("SELECT * FROM tasks")?;
    let mut tasks = stmt
        .query_map([], map_task_row)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut att_stmt = db.prepare(
        "SELECT id, task_id, name, media_type, size, sha256, created_at FROM attachments ORDER BY created_at ASC",
    )?;
    let mut att_map: HashMap<String, Vec<AttachmentMeta>> = HashMap::new();
    let rows = att_stmt.query_map([], |r| {
        Ok(AttachmentMeta {
            id: r.get(0)?,
            task_id: r.get(1)?,
            name: r.get(2)?,
            media_type: r.get(3)?,
            size: r.get(4)?,
            sha256: r.get(5)?,
            created_at: r.get(6)?,
        })
    })?;
    for row in rows {
        let meta = row?;
        att_map.entry(meta.task_id.clone()).or_default().push(meta);
    }
    for t in &mut tasks {
        if let Some(list) = att_map.remove(&t.id) {
            t.attachments = list;
        }
    }
    Ok(tasks)
}

fn fetch_attachments(db: &Connection, task_id: &str) -> Result<Vec<AttachmentMeta>, EngineError> {
    let mut stmt = db.prepare(
        "SELECT id, task_id, name, media_type, size, sha256, created_at FROM attachments WHERE task_id = ?1 ORDER BY created_at ASC",
    )?;
    let list = stmt
        .query_map(params![task_id], |r| {
            Ok(AttachmentMeta {
                id: r.get(0)?,
                task_id: r.get(1)?,
                name: r.get(2)?,
                media_type: r.get(3)?,
                size: r.get(4)?,
                sha256: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(list)
}

fn persist_task_update(db: &Connection, task: &Task) -> Result<(), EngineError> {
    db.execute(
        "UPDATE tasks SET
           title = ?1, notes = ?2, project = ?3, priority = ?4, estimate_minutes = ?5,
           scheduled_date = ?6, scheduled_at = ?7, due_date = ?8, due_at = ?9,
           reminder_at = ?10, timezone = ?11, status = ?12, completed_at = ?13,
           version = ?14, updated_at = ?15
         WHERE id = ?16",
        params![
            task.title,
            task.notes,
            task.project,
            task.priority,
            task.estimate_minutes,
            task.scheduled_date,
            task.scheduled_at,
            task.due_date,
            task.due_at,
            task.reminder_at,
            task.timezone,
            task.status,
            task.completed_at,
            task.version,
            task.updated_at,
            task.id,
        ],
    )?;
    Ok(())
}

fn cancel_pending_reminders(db: &Connection, task_id: &str, now: &str) -> Result<(), EngineError> {
    db.execute(
        "UPDATE reminders SET status = 'cancelled', updated_at = ?1 WHERE task_id = ?2 AND status = 'pending'",
        params![now, task_id],
    )?;
    Ok(())
}

fn sync_reminder(
    db: &Connection,
    task_id: &str,
    fire_at: Option<&str>,
    now: &str,
) -> Result<(), EngineError> {
    cancel_pending_reminders(db, task_id, now)?;
    if let Some(at) = fire_at {
        let id = format!("r_{}", Uuid::new_v4().simple());
        db.execute(
            "INSERT INTO reminders (id, task_id, fire_at, status, attempts, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'pending', 0, ?4, ?4)",
            params![id, task_id, at, now],
        )?;
    }
    Ok(())
}

fn load_ordering(db: &Connection) -> Result<OrderingState, EngineError> {
    let row = db
        .query_row(
            "SELECT revision, groups, undo FROM list_ordering WHERE singleton = 1",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()?;
    if let Some((revision, groups_json, undo)) = row {
        let groups: Vec<OrderedGroup> = serde_json::from_str(&groups_json).unwrap_or_default();
        let has_custom_order = !groups.is_empty();
        Ok(OrderingState {
            revision,
            groups,
            can_undo: undo.is_some(),
            has_custom_order,
        })
    } else {
        Ok(OrderingState::default())
    }
}

// ---------------------------------------------------------------------------
// Sorting & Today / Next logic (matches TodoCue engine rules)
// ---------------------------------------------------------------------------

fn task_tz(t: &Task, fallback: Tz) -> Tz {
    t.timezone.parse::<Tz>().unwrap_or(fallback)
}

fn plan_date(t: &Task, fallback: Tz) -> Option<String> {
    if let Some(d) = &t.scheduled_date {
        return Some(d.clone());
    }
    if let Some(sa) = &t.scheduled_at {
        return local_date_of_iso(sa, task_tz(t, fallback));
    }
    None
}

fn due_date_local(t: &Task, fallback: Tz) -> Option<String> {
    if let Some(d) = &t.due_date {
        return Some(d.clone());
    }
    if let Some(da) = &t.due_at {
        return local_date_of_iso(da, task_tz(t, fallback));
    }
    None
}

fn is_overdue(t: &Task, now_iso: &str, today: &str) -> bool {
    if let Some(da) = &t.due_at {
        return da.as_str() < now_iso;
    }
    if let Some(dd) = &t.due_date {
        return dd.as_str() < today;
    }
    false
}

fn is_due_today(t: &Task, today: &str, fallback: Tz) -> bool {
    due_date_local(t, fallback).as_deref() == Some(today)
}

fn scheduled_in_future(t: &Task, now_iso: &str, today: &str) -> bool {
    if let Some(sa) = &t.scheduled_at {
        return sa.as_str() > now_iso;
    }
    if let Some(sd) = &t.scheduled_date {
        return sd.as_str() > today;
    }
    false
}

fn scheduled_reached(t: &Task, now_iso: &str, today: &str) -> bool {
    if let Some(sa) = &t.scheduled_at {
        return sa.as_str() <= now_iso;
    }
    if let Some(sd) = &t.scheduled_date {
        return sd.as_str() <= today;
    }
    false
}

fn group_of(t: &Task, now_iso: &str, today: &str, fallback: Tz) -> &'static str {
    if is_overdue(t, now_iso, today) {
        "overdue"
    } else if is_due_today(t, today, fallback) {
        "due_today"
    } else if scheduled_reached(t, now_iso, today) {
        "scheduled_reached"
    } else {
        "unscheduled"
    }
}

fn group_rank(g: &str) -> i32 {
    match g {
        "overdue" => 0,
        "due_today" => 1,
        "scheduled_reached" => 2,
        _ => 3,
    }
}

fn status_rank(s: &str) -> i32 {
    match s {
        "todo" => 0,
        "done" => 1,
        "skipped" => 2,
        _ => 3,
    }
}

fn compare_tasks(a: &Task, b: &Task, now: DateTime<Utc>, today: &str, fallback: Tz) -> std::cmp::Ordering {
    let now_iso = format_utc_iso(now);
    let sr = status_rank(&a.status).cmp(&status_rank(&b.status));
    if sr != std::cmp::Ordering::Equal {
        return sr;
    }
    if a.status != "todo" {
        let ka = a.completed_at.as_deref().unwrap_or(&a.updated_at);
        let kb = b.completed_at.as_deref().unwrap_or(&b.updated_at);
        return kb.cmp(ka);
    }

    let fa = scheduled_in_future(a, &now_iso, today);
    let fb = scheduled_in_future(b, &now_iso, today);
    if fa != fb {
        return if fa {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Less
        };
    }
    if fa && fb {
        let pa = plan_date(a, fallback).unwrap_or_default();
        let pb = plan_date(b, fallback).unwrap_or_default();
        if pa != pb {
            return pa.cmp(&pb);
        }
    }

    let ga = group_rank(group_of(a, &now_iso, today, fallback));
    let gb = group_rank(group_of(b, &now_iso, today, fallback));
    if ga != gb {
        return ga.cmp(&gb);
    }

    let pr = priority_rank(&b.priority).cmp(&priority_rank(&a.priority));
    if pr != std::cmp::Ordering::Equal {
        return pr;
    }

    let da = a.due_at.as_deref().or(a.due_date.as_deref());
    let db = b.due_at.as_deref().or(b.due_date.as_deref());
    match (da, db) {
        (Some(x), Some(y)) if x != y => return x.cmp(y),
        (Some(_), None) => return std::cmp::Ordering::Less,
        (None, Some(_)) => return std::cmp::Ordering::Greater,
        _ => {}
    }

    let pa = plan_date(a, fallback);
    let pb = plan_date(b, fallback);
    match (pa, pb) {
        (Some(x), Some(y)) if x != y => return x.cmp(&y),
        (Some(_), None) => return std::cmp::Ordering::Less,
        (None, Some(_)) => return std::cmp::Ordering::Greater,
        _ => {}
    }

    a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id))
}

fn compute_today_view(
    all: &[Task],
    ordering: &OrderingState,
    now: DateTime<Utc>,
    tz: Tz,
    tz_str: &str,
) -> TodayResult {
    let now_iso = format_utc_iso(now);
    let today = local_date_of(now, tz);
    let mut items: Vec<TodayItem> = Vec::new();
    let mut completed: Vec<Task> = Vec::new();

    for t in all {
        if t.status == "done" {
            if let Some(ref ca) = t.completed_at {
                if local_date_of_iso(ca, tz).as_deref() == Some(today.as_str()) {
                    completed.push(t.clone());
                }
            }
            continue;
        }
        if t.status != "todo" {
            continue;
        }

        let mut reasons = Vec::new();
        if is_overdue(t, &now_iso, &today) {
            reasons.push("overdue".to_string());
        } else if is_due_today(t, &today, tz) {
            reasons.push("due_today".to_string());
        }

        if let Some(sd) = plan_date(t, tz) {
            if sd == today {
                reasons.push("scheduled_today".to_string());
            } else if sd.as_str() < today.as_str() {
                reasons.push("carried_over".to_string());
            }
        }

        if reasons.is_empty() {
            continue;
        }

        let section = if reasons.iter().any(|r| r == "overdue") {
            "overdue"
        } else if reasons.iter().any(|r| r == "due_today") {
            "must"
        } else {
            "scheduled"
        };

        items.push(TodayItem {
            task: t.clone(),
            reasons,
            section: section.to_string(),
        });
    }

    let section_rank = |s: &str| match s {
        "overdue" => 0,
        "must" => 1,
        _ => 2,
    };

    items.sort_by(|a, b| {
        section_rank(&a.section)
            .cmp(&section_rank(&b.section))
            .then_with(|| compare_tasks(&a.task, &b.task, now, &today, tz))
    });

    // Apply custom per-section ordering if present
    let mut custom_positions: HashMap<(&str, &str), usize> = HashMap::new();
    for g in &ordering.groups {
        if g.view == "today" {
            for (idx, tid) in g.task_ids.iter().enumerate() {
                custom_positions.insert((g.key.as_str(), tid.as_str()), idx);
            }
        }
    }
    if !custom_positions.is_empty() {
        items.sort_by(|a, b| {
            let sr = section_rank(&a.section).cmp(&section_rank(&b.section));
            if sr != std::cmp::Ordering::Equal {
                return sr;
            }
            let pa = custom_positions
                .get(&(a.section.as_str(), a.task.id.as_str()))
                .copied()
                .unwrap_or(usize::MAX);
            let pb = custom_positions
                .get(&(b.section.as_str(), b.task.id.as_str()))
                .copied()
                .unwrap_or(usize::MAX);
            pa.cmp(&pb)
                .then_with(|| compare_tasks(&a.task, &b.task, now, &today, tz))
        });
    }

    completed.sort_by(|a, b| b.completed_at.cmp(&a.completed_at));
    let remaining = items.len();

    TodayResult {
        date: today,
        timezone: tz_str.to_string(),
        now: now_iso,
        remaining,
        items,
        completed,
    }
}

fn compute_next_view(
    all: &[Task],
    today_res: &TodayResult,
    now: DateTime<Utc>,
    tz: Tz,
    tz_str: &str,
) -> NextResult {
    let now_iso = format_utc_iso(now);
    let today = local_date_of(now, tz);

    let mut candidates: Vec<NextCandidate> = all
        .iter()
        .filter(|t| t.status == "todo" && !scheduled_in_future(t, &now_iso, &today))
        .map(|t| {
            let group = group_of(t, &now_iso, &today, tz);
            let reason = describe_reason(t, group, &today, tz);
            NextCandidate {
                task: t.clone(),
                group: group.to_string(),
                reason,
            }
        })
        .collect();

    let today_pos: HashMap<&str, usize> = today_res
        .items
        .iter()
        .enumerate()
        .map(|(i, item)| (item.task.id.as_str(), i))
        .collect();

    candidates.sort_by(|a, b| {
        let pa = today_pos.get(a.task.id.as_str()).copied().unwrap_or(usize::MAX);
        let pb = today_pos.get(b.task.id.as_str()).copied().unwrap_or(usize::MAX);
        pa.cmp(&pb)
            .then_with(|| compare_tasks(&a.task, &b.task, now, &today, tz))
    });

    let next = candidates.first().cloned();
    NextResult {
        now: now_iso,
        timezone: tz_str.to_string(),
        next,
        candidates,
    }
}

fn describe_reason(t: &Task, group: &str, today: &str, fallback: Tz) -> String {
    let tz = task_tz(t, fallback);
    match group {
        "overdue" => {
            if let Some(da) = &t.due_at {
                format!("已逾期 · 截止 {}", local_hm_of_iso(da, tz))
            } else if let Some(dd) = &t.due_date {
                format!("已逾期 · 截止 {dd}")
            } else {
                "已逾期".to_string()
            }
        }
        "due_today" => {
            if let Some(da) = &t.due_at {
                format!("今天 {} 截止", local_hm_of_iso(da, tz))
            } else {
                "今天截止".to_string()
            }
        }
        "scheduled_reached" => {
            if let Some(sa) = &t.scheduled_at {
                let d = local_date_of_iso(sa, tz).unwrap_or_default();
                if d == today {
                    format!("计划 {} 开始", local_hm_of_iso(sa, tz))
                } else {
                    format!("{d} 的计划尚未完成")
                }
            } else if t.scheduled_date.as_deref() == Some(today) {
                "今天计划处理".to_string()
            } else if let Some(sd) = &t.scheduled_date {
                format!("{sd} 的计划尚未完成")
            } else {
                "今天计划处理".to_string()
            }
        }
        _ => {
            if let Some(dd) = &t.due_date {
                format!("截止 {dd} · 未安排时间")
            } else {
                "随时可开始".to_string()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn crud_today_next_and_ordering_work() {
        let conn = open_in_memory().unwrap();
        let engine = TaskEngine::new(conn).unwrap();
        let today = engine.context().today;

        let t1 = engine
            .create_task(CreateTaskInput {
                title: "写架构文档".into(),
                project: Some("Work".into()),
                priority: Some("high".into()),
                scheduled_date: Some(today.clone()),
                ..Default::default()
            })
            .unwrap();

        let t2 = engine
            .create_task(CreateTaskInput {
                title: "回复邮件".into(),
                project: Some("Work".into()),
                priority: Some("low".into()),
                scheduled_date: Some(today.clone()),
                ..Default::default()
            })
            .unwrap();

        let board = engine.board().unwrap();
        assert_eq!(board.today.remaining, 2);
        assert_eq!(board.today.items[0].task.id, t1.id);
        assert_eq!(board.next.next.as_ref().unwrap().task.id, t1.id);

        // Reorder so t2 comes first
        let moved = engine
            .move_task(
                &t2.id,
                MoveTaskInput {
                    view: "today".into(),
                    group_key: "scheduled".into(),
                    ordered_ids: vec![t2.id.clone(), t1.id.clone()],
                    target_date: None,
                    target_project: PatchField::Missing,
                },
            )
            .unwrap();
        assert_eq!(moved.today.items[0].task.id, t2.id);
        assert!(moved.ordering.can_undo);

        // Undo restores original order
        let undone = engine.undo_order().unwrap();
        assert_eq!(undone.today.items[0].task.id, t1.id);

        // Complete and reopen
        let done = engine.complete_task(&t1.id, Some(1)).unwrap();
        assert_eq!(done.status, "done");
        assert_eq!(engine.today_view().unwrap().remaining, 1);
        assert_eq!(engine.today_view().unwrap().completed.len(), 1);

        let reopened = engine.reopen_task(&t1.id, Some(done.version)).unwrap();
        assert_eq!(reopened.status, "todo");

        // Optimistic version conflict check
        let conflict = engine.complete_task(&t1.id, Some(1));
        assert!(matches!(conflict, Err(EngineError::VersionConflict { .. })));
    }
}
