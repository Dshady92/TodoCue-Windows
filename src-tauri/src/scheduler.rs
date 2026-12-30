use crate::engine::TaskEngine;
use crate::win_native;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub fn spawn_reminder_scheduler(engine: Arc<TaskEngine>, app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_today = engine.context().today;
        loop {
            interval.tick().await;
            let current_today = engine.context().today;
            if current_today != last_today {
                last_today = current_today;
                engine.emit("day.changed", None, None);
            }
            if let Ok(due_list) = engine.claim_due_reminders() {
                for (rem, task, late) in due_list {
                    let prefix = if late { "错过的提醒 · " } else { "提醒 · " };
                    let title = format!("{prefix}{}", task.title);
                    let body = task
                        .notes
                        .clone()
                        .or_else(|| task.project.clone())
                        .unwrap_or_else(|| "来自 TodoCue 的任务提醒".to_string());
                    win_native::send_windows_toast(&title, &body, &task.id);
                    let _ = app.emit(
                        "reminder:cue",
                        serde_json::json!({
                            "reminderId": rem.id,
                            "taskId": task.id,
                            "title": task.title,
                            "project": task.project,
                            "fireAt": rem.fire_at,
                            "late": late,
                        }),
                    );
                }
            }
        }
    });
}
