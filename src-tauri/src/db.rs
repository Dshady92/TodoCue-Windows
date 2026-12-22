use crate::model::EngineError;
use chrono::Utc;
use rusqlite::Connection;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const CURRENT_SCHEMA_VERSION: i64 = 4;

/// Resolves TodoCue home directory: honors `TODOCUE_HOME`, otherwise `~/.todocue`.
pub fn resolve_todocue_home() -> PathBuf {
    if let Ok(custom) = std::env::var("TODOCUE_HOME") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    home.join(".todocue")
}

pub fn database_path(home: &Path) -> PathBuf {
    home.join("todocue.sqlite")
}

pub fn open_database(path: &Path) -> Result<Connection, EngineError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| EngineError::Internal(e.to_string()))?;
    }
    let conn = Connection::open(path)?;
    init_connection(&conn, Some(path))?;
    Ok(conn)
}

#[cfg(test)]
pub fn open_in_memory() -> Result<Connection, EngineError> {
    let conn = Connection::open_in_memory()?;
    init_connection(&conn, None)?;
    Ok(conn)
}

fn init_connection(conn: &Connection, file_path: Option<&Path>) -> Result<(), EngineError> {
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA foreign_keys = ON;
        PRAGMA busy_timeout = 5000;
        CREATE TABLE IF NOT EXISTS schema_migrations (
          version INTEGER PRIMARY KEY,
          name TEXT NOT NULL,
          applied_at TEXT NOT NULL
        );
        ",
    )?;

    let mut stmt = conn.prepare("SELECT version FROM schema_migrations ORDER BY version")?;
    let applied: HashSet<i64> = stmt
        .query_map([], |row| row.get::<_, i64>(0))?
        .collect::<Result<HashSet<_>, _>>()?;
    drop(stmt);

    let migrations: &[(i64, &str, &str)] = &[
        (
            1,
            "initial",
            r#"
            CREATE TABLE IF NOT EXISTS settings (
              key TEXT PRIMARY KEY,
              value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS series (
              id TEXT PRIMARY KEY,
              title TEXT NOT NULL,
              notes TEXT,
              project TEXT,
              priority TEXT NOT NULL DEFAULT 'none',
              estimate_minutes INTEGER,
              rule_kind TEXT NOT NULL,
              weekdays TEXT,
              scheduled_time TEXT,
              reminder_time TEXT,
              timezone TEXT NOT NULL,
              start_date TEXT NOT NULL,
              end_date TEXT,
              status TEXT NOT NULL DEFAULT 'active',
              stopped_at TEXT,
              generated_through TEXT,
              version INTEGER NOT NULL DEFAULT 1,
              created_at TEXT NOT NULL,
              updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS tasks (
              id TEXT PRIMARY KEY,
              title TEXT NOT NULL,
              notes TEXT,
              project TEXT,
              priority TEXT NOT NULL DEFAULT 'none',
              estimate_minutes INTEGER,
              scheduled_date TEXT,
              scheduled_at TEXT,
              due_date TEXT,
              due_at TEXT,
              reminder_at TEXT,
              timezone TEXT NOT NULL,
              status TEXT NOT NULL DEFAULT 'todo',
              completed_at TEXT,
              series_id TEXT REFERENCES series(id),
              occurrence_date TEXT,
              version INTEGER NOT NULL DEFAULT 1,
              created_at TEXT NOT NULL,
              updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS tasks_status_idx ON tasks(status);
            CREATE INDEX IF NOT EXISTS tasks_scheduled_idx ON tasks(scheduled_date, scheduled_at);
            CREATE INDEX IF NOT EXISTS tasks_due_idx ON tasks(due_date, due_at);
            CREATE INDEX IF NOT EXISTS tasks_completed_idx ON tasks(completed_at);
            CREATE UNIQUE INDEX IF NOT EXISTS tasks_series_occurrence_idx ON tasks(series_id, occurrence_date) WHERE series_id IS NOT NULL;

            CREATE TABLE IF NOT EXISTS reminders (
              id TEXT PRIMARY KEY,
              task_id TEXT NOT NULL REFERENCES tasks(id),
              fire_at TEXT NOT NULL,
              status TEXT NOT NULL DEFAULT 'pending',
              attempts INTEGER NOT NULL DEFAULT 0,
              last_error TEXT,
              submitted_at TEXT,
              channel TEXT,
              next_attempt_at TEXT,
              created_at TEXT NOT NULL,
              updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS reminders_pending_idx ON reminders(status, fire_at);
            CREATE INDEX IF NOT EXISTS reminders_task_idx ON reminders(task_id);

            CREATE TABLE IF NOT EXISTS idempotency (
              key TEXT PRIMARY KEY,
              request_hash TEXT NOT NULL,
              status_code INTEGER NOT NULL,
              response_body TEXT NOT NULL,
              created_at TEXT NOT NULL
            );
            "#,
        ),
        (
            2,
            "task_attachments_and_reminder_cues",
            r#"
            CREATE TABLE IF NOT EXISTS attachments (
              id TEXT PRIMARY KEY,
              task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
              name TEXT NOT NULL,
              media_type TEXT NOT NULL,
              size INTEGER NOT NULL CHECK(size >= 0 AND size <= 10485760),
              sha256 TEXT NOT NULL,
              content BLOB NOT NULL,
              created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS attachments_task_idx ON attachments(task_id);
            ALTER TABLE reminders ADD COLUMN cue_emitted_at TEXT;
            "#,
        ),
        (
            3,
            "list_ordering",
            r#"
            CREATE TABLE IF NOT EXISTS list_ordering (
              singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
              revision INTEGER NOT NULL DEFAULT 0,
              groups TEXT NOT NULL DEFAULT '[]',
              undo TEXT
            );
            INSERT OR IGNORE INTO list_ordering(singleton) VALUES (1);
            CREATE TRIGGER IF NOT EXISTS ordering_task_insert AFTER INSERT ON tasks BEGIN
              UPDATE list_ordering SET revision = revision + 1, undo = NULL;
            END;
            CREATE TRIGGER IF NOT EXISTS ordering_task_update AFTER UPDATE ON tasks BEGIN
              UPDATE list_ordering SET revision = revision + 1, undo = NULL;
            END;
            CREATE TRIGGER IF NOT EXISTS ordering_task_delete AFTER DELETE ON tasks BEGIN
              UPDATE list_ordering SET revision = revision + 1, undo = NULL;
            END;
            "#,
        ),
        (
            4,
            "periodic_reminders",
            r#"
            CREATE TABLE IF NOT EXISTS periodic_reminders (id TEXT PRIMARY KEY, data TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS periodic_occurrences (
              id TEXT PRIMARY KEY,
              rule_id TEXT NOT NULL REFERENCES periodic_reminders(id) ON DELETE CASCADE,
              rule_version INTEGER NOT NULL,
              scheduled_at TEXT NOT NULL,
              data TEXT NOT NULL,
              UNIQUE(rule_id, rule_version, scheduled_at)
            );
            CREATE INDEX IF NOT EXISTS periodic_occurrences_rule_idx ON periodic_occurrences(rule_id);
            "#,
        ),
    ];

    let pending: Vec<_> = migrations
        .iter()
        .filter(|(v, _, _)| !applied.contains(v))
        .collect();

    if !pending.is_empty() {
        // Backup existing DB before applying schema migrations
        if !applied.is_empty() {
            if let Some(p) = file_path {
                if let Some(parent) = p.parent() {
                    let backup_dir = parent.join("backups");
                    let _ = fs::create_dir_all(&backup_dir);
                    let stamp = Utc::now().format("%Y-%m-%dT%H-%M-%S").to_string();
                    let backup = backup_dir.join(format!(
                        "todocue-{}-pre-v{}.sqlite",
                        stamp, pending[0].0
                    ));
                    let escaped = backup.to_string_lossy().replace('\'', "''");
                    let _ = conn.execute_batch(&format!("VACUUM INTO '{escaped}';"));
                }
            }
        }

        let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        for (version, name, sql) in pending {
            conn.execute_batch("BEGIN IMMEDIATE;")?;
            if let Err(err) = conn.execute_batch(sql) {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(EngineError::Internal(format!(
                    "Migration v{version} ({name}) failed: {err}"
                )));
            }
            if let Err(err) = conn.execute(
                "INSERT INTO schema_migrations(version, name, applied_at) VALUES (?1, ?2, ?3)",
                rusqlite::params![version, name, now],
            ) {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(err.into());
            }
            conn.execute_batch("COMMIT;")?;
        }
    }

    Ok(())
}
