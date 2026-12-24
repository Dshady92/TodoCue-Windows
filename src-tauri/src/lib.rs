mod api_server;
mod db;
mod engine;
mod model;
mod scheduler;
mod settings;
mod vibebar;
mod win_native;

use engine::TaskEngine;
use model::*;
use settings::{DesktopSettings, DockEdge};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub struct AppState {
    pub home: PathBuf,
    pub engine: Arc<TaskEngine>,
    pub settings: Mutex<DesktopSettings>,
    pub connection: Mutex<Option<ConnectionInfo>>,
    pub capsule_expanded: AtomicBool,
    pub capsule_auto_hide: AtomicBool,
    pub capsule_dragging: AtomicBool,
    dual_quota: AtomicBool,
    pub capsule_hidden_by_fullscreen: AtomicBool,
    pub last_tray_click: Mutex<Option<Instant>>,
}

impl AppState {
    fn capsule_size(&self, settings: &DesktopSettings) -> (f64, f64) {
        collapsed_capsule_size(
            &settings.capsule_edge,
            settings.vibe_enabled,
            self.dual_quota.load(Ordering::SeqCst),
        )
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CapsulePresentArgs {
    expanded: bool,
    auto_hide: bool,
    interactive: bool,
    width: f64,
    height: f64,
}

// ---------------------------------------------------------------------------
// Task Engine IPC Commands (direct zero-latency Rust calls)
// ---------------------------------------------------------------------------

#[tauri::command]
fn get_board(state: State<'_, AppState>) -> Result<BoardResult, String> {
    state.engine.board().map_err(|e| e.to_string())
}

#[tauri::command]
fn create_task(state: State<'_, AppState>, input: CreateTaskInput) -> Result<Task, String> {
    state.engine.create_task(input).map_err(|e| e.to_string())
}

#[tauri::command]
fn update_task(
    state: State<'_, AppState>,
    id: String,
    input: UpdateTaskInput,
) -> Result<Task, String> {
    state
        .engine
        .update_task(&id, input)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn complete_task(
    state: State<'_, AppState>,
    id: String,
    expected_version: Option<i64>,
) -> Result<Task, String> {
    state
        .engine
        .complete_task(&id, expected_version)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn reopen_task(
    state: State<'_, AppState>,
    id: String,
    expected_version: Option<i64>,
) -> Result<Task, String> {
    state
        .engine
        .reopen_task(&id, expected_version)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_task(
    state: State<'_, AppState>,
    id: String,
    expected_version: Option<i64>,
) -> Result<Task, String> {
    state
        .engine
        .cancel_task(&id, expected_version)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn snooze_task(
    state: State<'_, AppState>,
    id: String,
    input: SnoozeInput,
) -> Result<Task, String> {
    state
        .engine
        .snooze_task(&id, input)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_task(
    state: State<'_, AppState>,
    id: String,
    expected_version: Option<i64>,
) -> Result<Task, String> {
    state
        .engine
        .delete_task(&id, expected_version)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn move_task(
    state: State<'_, AppState>,
    id: String,
    input: MoveTaskInput,
) -> Result<BoardResult, String> {
    state
        .engine
        .move_task(&id, input)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn undo_order(state: State<'_, AppState>) -> Result<BoardResult, String> {
    state.engine.undo_order().map_err(|e| e.to_string())
}

#[tauri::command]
fn reset_order(state: State<'_, AppState>, view: Option<String>) -> Result<BoardResult, String> {
    state.engine.reset_order(view).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Settings, Windowing & Windows Integration IPC Commands
// ---------------------------------------------------------------------------

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> DesktopSettings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    mut next: DesktopSettings,
) -> Result<DesktopSettings, String> {
    next.sanitize();
    let prev = state.settings.lock().unwrap().clone();
    next.save(&state.home)?;
    *state.settings.lock().unwrap() = next.clone();

    apply_panel_settings(&app, &next);
    apply_capsule_settings(&app, &next);

    if prev.global_shortcut != next.global_shortcut {
        let _ = register_global_shortcut(&app, &next.global_shortcut);
    }
    if prev.autostart != next.autostart {
        let autolaunch = app.autolaunch();
        if next.autostart {
            let _ = autolaunch.enable();
        } else {
            let _ = autolaunch.disable();
        }
    }

    let _ = app.emit("settings:changed", &next);
    Ok(next)
}

#[tauri::command]
fn get_connection_info(state: State<'_, AppState>) -> serde_json::Value {
    let conn = state.connection.lock().unwrap().clone();
    serde_json::json!({
        "home": state.home.to_string_lossy(),
        "databasePath": db::database_path(&state.home).to_string_lossy(),
        "connection": conn,
    })
}

#[tauri::command]
fn panel_show(app: AppHandle, focus: Option<bool>, route: Option<String>) {
    reveal_panel(&app, focus.unwrap_or(true), route);
}

#[tauri::command]
fn panel_hide(app: AppHandle) {
    if let Some(win) = app.get_webview_window("panel") {
        let _ = win.hide();
    }
}

#[tauri::command]
fn panel_toggle(app: AppHandle) {
    toggle_panel(&app);
}

#[tauri::command]
fn panel_snap_right(app: AppHandle, state: State<'_, AppState>) {
    let mut s = state.settings.lock().unwrap();
    s.panel_x = None;
    s.panel_y = None;
    let _ = s.save(&state.home);
    let snapshot = s.clone();
    drop(s);
    if let Some(win) = app.get_webview_window("panel") {
        win_native::position_panel_on_work_area(&win, snapshot.panel_width, snapshot.panel_height);
    }
}

#[tauri::command]
fn capsule_start_drag(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let Some(win) = app.get_webview_window("capsule") else {
        return Ok(());
    };
    state.capsule_dragging.store(true, Ordering::SeqCst);
    dismiss_flyout(&app, &state);
    win_native::style_capsule_window(&win, true);
    if let Err(err) = win.start_dragging() {
        state.capsule_dragging.store(false, Ordering::SeqCst);
        win_native::style_capsule_window(&win, false);
        return Err(err.to_string());
    }

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        // Wait briefly for OS drag loop to start, then wait until left mouse is released
        tokio::time::sleep(Duration::from_millis(80)).await;
        while win_native::is_left_mouse_down() {
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        let st = handle.state::<AppState>();
        if let Some(cap) = handle.get_webview_window("capsule") {
            if let Some((edge, anchor)) = win_native::snap_capsule_edge_and_anchor(&cap) {
                let mut s = st.settings.lock().unwrap();
                s.capsule_edge = edge.clone();
                s.capsule_anchor = anchor;
                let _ = s.save(&st.home);
                let next = s.clone();
                drop(s);

                let (w, h) = st.capsule_size(&next);
                win_native::style_capsule_window(&cap, false);
                win_native::position_capsule(&cap, &edge, anchor, w, h);
                let _ = handle.emit("settings:changed", &next);
            }
        }
        st.capsule_dragging.store(false, Ordering::SeqCst);
    });
    Ok(())
}

fn dismiss_flyout(app: &AppHandle, state: &AppState) {
    if state.capsule_expanded.swap(false, Ordering::SeqCst) {
        if let Some(card) = app.get_webview_window("flyout") {
            win_native::hide_capsule_window(&card);
        }
        let _ = app.emit_to("flyout", "capsule:outside", ());
    }
}

#[tauri::command]
fn capsule_present(app: AppHandle, state: State<'_, AppState>, args: CapsulePresentArgs) {
    let (Some(rail), Some(card)) = (app.get_webview_window("capsule"), app.get_webview_window("flyout")) else {
        return;
    };
    if !args.expanded {
        state.capsule_expanded.store(false, Ordering::SeqCst);
        win_native::hide_capsule_window(&card);
        return;
    }
    let settings = state.settings.lock().unwrap().clone();
    if !settings.capsule_enabled || state.capsule_dragging.load(Ordering::SeqCst)
        || state.capsule_hidden_by_fullscreen.load(Ordering::SeqCst)
    {
        let _ = app.emit_to("flyout", "capsule:outside", ());
        return;
    }
    state.capsule_auto_hide.store(args.auto_hide, Ordering::SeqCst);
    state.capsule_expanded.store(true, Ordering::SeqCst);
    win_native::style_capsule_window(&card, args.interactive);
    if win_native::position_flyout(&rail, &card, &settings.capsule_edge, args.width, args.height).is_err() {
        dismiss_flyout(&app, &state);
        return;
    }
    if args.interactive {
        let _ = card.show();
        let _ = card.set_focus();
    } else if !card.is_visible().unwrap_or(false) {
        win_native::show_no_activate(&card);
    }
}

#[tauri::command]
fn open_data_folder(state: State<'_, AppState>) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(&state.home)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn send_test_notification() {
    win_native::send_windows_toast(
        "TodoCue Windows 通知测试",
        "原生通知通道已就绪，任务到点后会在此提醒你。",
        "test",
    );
}

// ---------------------------------------------------------------------------
// Internal window, tray & shortcut helpers
// ---------------------------------------------------------------------------

fn reveal_panel(app: &AppHandle, focus: bool, route: Option<String>) {
    if let Some(win) = app.get_webview_window("panel") {
        let visible = win.is_visible().unwrap_or(false);
        if !visible {
            let s = app.state::<AppState>().settings.lock().unwrap().clone();
            win_native::position_panel_or_restore(
                &win,
                s.panel_width,
                s.panel_height,
                s.panel_x,
                s.panel_y,
            );
        }
        let _ = win.unminimize();
        let _ = win.show();
        if focus {
            let _ = win.set_focus();
        }
        if let Some(r) = route {
            let _ = app.emit_to("panel", "panel:route", r);
        }
    }
}

fn toggle_panel(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("panel") {
        let visible = win.is_visible().unwrap_or(false);
        if visible {
            let _ = win.hide();
        } else {
            reveal_panel(app, true, None);
        }
    }
}

fn apply_panel_settings(app: &AppHandle, s: &DesktopSettings) {
    if let Some(win) = app.get_webview_window("panel") {
        let _ = win.set_always_on_top(s.panel_pinned);
        let _ = win.set_skip_taskbar(!s.show_in_taskbar);
        if let Ok(scale) = win.scale_factor() {
            let _ = win.set_size(tauri::PhysicalSize::new(
                (s.panel_width * scale).round() as u32,
                (s.panel_height * scale).round() as u32,
            ));
        }
    }
}

fn apply_capsule_settings(app: &AppHandle, s: &DesktopSettings) {
    if let Some(win) = app.get_webview_window("capsule") {
        if !s.capsule_enabled {
            dismiss_flyout(app, &app.state::<AppState>());
            win_native::hide_capsule_window(&win);
            return;
        }
        let (w, h) = app.state::<AppState>().capsule_size(s);
        win_native::style_capsule_window(&win, false);
        win_native::position_capsule(&win, &s.capsule_edge, s.capsule_anchor, w, h);
        win_native::show_no_activate(&win);
    }
}

fn collapsed_capsule_size(edge: &DockEdge, vibe_enabled: bool, dual: bool) -> (f64, f64) {
    // Reserve the widest percentage in each layout, plus 6 DIP of shadow on each side.
    match (edge, vibe_enabled, dual) {
        (DockEdge::Top, false, _) => (152.0, 38.0),
        (DockEdge::Top, true, false) => (168.0, 38.0),
        (DockEdge::Top, true, true) => (224.0, 38.0),
        (_, false, _) => (60.0, 112.0),
        (_, true, false) => (72.0, 112.0),
        (_, true, true) => (72.0, 132.0),
    }
}

fn sync_quota_layout(app: &AppHandle, dual: bool) {
    if app.state::<AppState>().dual_quota.load(Ordering::SeqCst) == dual {
        return;
    }
    let Some(rail) = app.get_webview_window("capsule") else { return };
    // The next poll retries after a drag or open card. Never resize under the pointer.
    let _ = app.run_on_main_thread(move || {
        let state = rail.state::<AppState>();
        if !can_follow_cursor(&state) || win_native::cursor_over_capsule(&rail) {
            return;
        }
        let settings = state.settings.lock().unwrap().clone();
        if !settings.vibe_enabled || state.dual_quota.swap(dual, Ordering::SeqCst) == dual {
            return;
        }
        let (w, h) = state.capsule_size(&settings);
        win_native::position_capsule(&rail, &settings.capsule_edge, settings.capsule_anchor, w, h);
    });
}

fn register_global_shortcut(app: &AppHandle, shortcut_str: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let trimmed = shortcut_str.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let parsed: Shortcut = trimmed
        .parse()
        .map_err(|e| format!("Invalid shortcut '{trimmed}': {e}"))?;
    gs.on_shortcut(parsed, |app_handle, _shortcut, event| {
        if event.state() == ShortcutState::Pressed {
            toggle_panel(app_handle);
        }
    })
    .map_err(|e| e.to_string())
}

fn setup_tray(app: &AppHandle, remaining: usize) -> Result<(), String> {
    let open = MenuItem::with_id(app, "open", "打开 / 隐藏面板", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let new_task = MenuItem::with_id(app, "new_task", "新建任务", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let toggle_cap = MenuItem::with_id(app, "toggle_capsule", "显示 / 隐藏边缘胶囊", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let snap = MenuItem::with_id(app, "snap_right", "重置面板位置到右侧", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let settings = MenuItem::with_id(app, "settings", "设置…", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let sep = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
    let quit = MenuItem::with_id(app, "quit", "退出 TodoCue", true, None::<&str>)
        .map_err(|e| e.to_string())?;

    let menu = Menu::with_items(
        app,
        &[&open, &new_task, &toggle_cap, &snap, &settings, &sep, &quit],
    )
    .map_err(|e| e.to_string())?;

    let rgba = win_native::render_tray_rgba(remaining);
    let icon = Image::new_owned(rgba, 32, 32);

    let tooltip = if remaining > 0 {
        format!("TodoCue · 今日剩余 {remaining} 项")
    } else {
        "TodoCue · 今日待办已清空".to_string()
    };

    TrayIconBuilder::with_id("main-tray")
        .icon(icon)
        .tooltip(tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => toggle_panel(app),
            "new_task" => reveal_panel(app, true, Some("new_task".into())),
            "toggle_capsule" => {
                let state = app.state::<AppState>();
                let mut next = state.settings.lock().unwrap().clone();
                next.capsule_enabled = !next.capsule_enabled;
                let _ = next.save(&state.home);
                *state.settings.lock().unwrap() = next.clone();
                apply_capsule_settings(app, &next);
                let _ = app.emit("settings:changed", &next);
            }
            "snap_right" => {
                let state = app.state::<AppState>();
                let mut s = state.settings.lock().unwrap();
                s.panel_x = None;
                s.panel_y = None;
                let _ = s.save(&state.home);
                let snapshot = s.clone();
                drop(s);
                if let Some(win) = app.get_webview_window("panel") {
                    win_native::position_panel_on_work_area(
                        &win,
                        snapshot.panel_width,
                        snapshot.panel_height,
                    );
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            "settings" => reveal_panel(app, true, Some("settings".into())),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                let state = app.state::<AppState>();
                let mut last = state.last_tray_click.lock().unwrap();
                let now = Instant::now();
                if last
                    .is_some_and(|prev| now.saturating_duration_since(prev) < Duration::from_millis(350))
                {
                    return;
                }
                *last = Some(now);
                drop(last);
                toggle_panel(app);
            }
        })
        .build(app)
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn update_tray_badge(app: &AppHandle, remaining: usize) {
    if let Some(tray) = app.tray_by_id("main-tray") {
        let rgba = win_native::render_tray_rgba(remaining);
        let _ = tray.set_icon(Some(Image::new_owned(rgba, 32, 32)));
        let tooltip = if remaining > 0 {
            format!("TodoCue · 今日剩余 {remaining} 项")
        } else {
            "TodoCue · 今日待办已清空".to_string()
        };
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

type MonitorOrigin = tauri::PhysicalPosition<i32>;

#[derive(Default)]
struct CapsuleFollow {
    pending: Option<(MonitorOrigin, Instant)>,
}

impl CapsuleFollow {
    fn update(&mut self, target: Option<MonitorOrigin>, now: Instant) -> Option<MonitorOrigin> {
        let Some(target) = target else {
            self.pending = None;
            return None;
        };
        match self.pending {
            Some((origin, since)) if origin == target => {
                if now.duration_since(since) >= Duration::from_secs(1) {
                    self.pending = None;
                    return Some(target);
                }
            }
            _ => self.pending = Some((target, now)),
        }
        None
    }
}

fn can_follow_cursor(state: &AppState) -> bool {
    !state.capsule_expanded.load(Ordering::SeqCst)
        && !state.capsule_dragging.load(Ordering::SeqCst)
        && state.settings.lock().unwrap().capsule_enabled
}

fn sync_fullscreen_visibility(state: &AppState, capsule: &tauri::WebviewWindow) {
    let quiet = {
        let settings = state.settings.lock().unwrap();
        if !settings.capsule_enabled {
            return;
        }
        settings.quiet_fullscreen
    };
    let hidden = quiet && win_native::is_fullscreen_active(capsule);
    let was_hidden = state
        .capsule_hidden_by_fullscreen
        .swap(hidden, Ordering::SeqCst);
    if was_hidden != hidden {
        if hidden {
            dismiss_flyout(capsule.app_handle(), state);
            win_native::hide_capsule_window(capsule);
        } else {
            win_native::show_no_activate(capsule);
        }
    }
}

fn spawn_capsule_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut tick: u64 = 0;
        let mut follow = CapsuleFollow::default();
        let mut outside_since = None;
        loop {
            tokio::time::sleep(Duration::from_millis(80)).await;
            tick += 1;
            let state = app.state::<AppState>();
            let Some(capsule) = app.get_webview_window("capsule") else {
                continue;
            };

            // A non-activating WebView may miss mouseleave or Escape on Windows.
            if !state.capsule_dragging.load(Ordering::SeqCst)
                && state.capsule_expanded.load(Ordering::SeqCst)
                && !state.capsule_hidden_by_fullscreen.load(Ordering::SeqCst)
            {
                let Some(card) = app.get_webview_window("flyout") else { continue };
                let (outside, dismiss) = win_native::capsule_pointer_state(&capsule, &card);
                if outside && state.capsule_auto_hide.load(Ordering::SeqCst) {
                    outside_since.get_or_insert_with(Instant::now);
                } else {
                    outside_since = None;
                }
                if dismiss || outside_since.is_some_and(|t| t.elapsed() >= Duration::from_millis(350)) {
                    outside_since = None;
                    let _ = app.emit_to("flyout", "capsule:outside", ());
                }
            } else {
                outside_since = None;
            }

            let target = if can_follow_cursor(&state) {
                win_native::capsule_follow_target(&capsule).map(|m| *m.position())
            } else {
                None
            };
            if let Some(origin) = follow.update(target, Instant::now()) {
                // Recheck on the UI thread in case a drag or expansion began while queued.
                let _ = app.run_on_main_thread(move || {
                    let state = capsule.state::<AppState>();
                    if !can_follow_cursor(&state) {
                        return;
                    }
                    let Some(monitor) = win_native::capsule_follow_target(&capsule) else {
                        return;
                    };
                    if *monitor.position() != origin {
                        return;
                    }
                    let settings = state.settings.lock().unwrap().clone();
                    let edge = &settings.capsule_edge;
                    win_native::move_capsule_to_monitor(
                        &capsule,
                        &monitor,
                        edge,
                        settings.capsule_anchor,
                        state.capsule_size(&settings),
                    );
                    sync_fullscreen_visibility(&state, &capsule);
                });
            } else if tick % 12 == 0 {
                sync_fullscreen_visibility(&state, &capsule);
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let home = db::resolve_todocue_home();
    let db_path = db::database_path(&home);
    let conn = db::open_database(&db_path).expect("Failed to open ~/.todocue/todocue.sqlite");
    let engine = Arc::new(TaskEngine::new(conn).expect("Failed to initialize TaskEngine"));
    let initial_settings = DesktopSettings::load(&home);
    let initial_remaining = engine
        .today_view()
        .map(|t| t.remaining)
        .unwrap_or(0);

    let app_state = AppState {
        home: home.clone(),
        engine: Arc::clone(&engine),
        settings: Mutex::new(initial_settings.clone()),
        connection: Mutex::new(None),
        capsule_expanded: AtomicBool::new(false),
        capsule_auto_hide: AtomicBool::new(false),
        capsule_dragging: AtomicBool::new(false),
        dual_quota: AtomicBool::new(initial_settings.vibe_enabled && vibebar::initial_dual_quota()),
        capsule_hidden_by_fullscreen: AtomicBool::new(false),
        last_tray_click: Mutex::new(None),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            reveal_panel(app, true, None);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .manage(app_state)
        .manage(vibebar::Reader::default())
        .invoke_handler(tauri::generate_handler![
            vibebar::get_vibe_usage,
            vibebar::open_vibebar,
            get_board,
            create_task,
            update_task,
            complete_task,
            reopen_task,
            cancel_task,
            snooze_task,
            delete_task,
            move_task,
            undo_order,
            reset_order,
            get_settings,
            save_settings,
            get_connection_info,
            panel_show,
            panel_hide,
            panel_toggle,
            panel_snap_right,
            capsule_start_drag,
            capsule_present,
            open_data_folder,
            send_test_notification,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();

            // 1. Position and style the main Dial panel cleanly inside Windows work area
            apply_panel_settings(&handle, &initial_settings);
            if let Some(panel) = handle.get_webview_window("panel") {
                win_native::position_panel_or_restore(
                    &panel,
                    initial_settings.panel_width,
                    initial_settings.panel_height,
                    initial_settings.panel_x,
                    initial_settings.panel_y,
                );
                // Persist position & size, and minimize to tray on close button
                let panel_app = handle.clone();
                panel.on_window_event(move |event| match event {
                    tauri::WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        if let Some(w) = panel_app.get_webview_window("panel") {
                            let _ = w.hide();
                        }
                    }
                    tauri::WindowEvent::Moved(pos) => {
                        if pos.x > -10000 && pos.y > -10000 {
                            let st = panel_app.state::<AppState>();
                            let mut s = st.settings.lock().unwrap();
                            s.panel_x = Some(pos.x);
                            s.panel_y = Some(pos.y);
                            let _ = s.save(&st.home);
                        }
                    }
                    tauri::WindowEvent::Resized(size) => {
                        if let Some(w) = panel_app.get_webview_window("panel") {
                            if let Ok(scale) = w.scale_factor() {
                                let dip_w = (size.width as f64 / scale).clamp(320.0, 640.0);
                                let dip_h = (size.height as f64 / scale).clamp(420.0, 1200.0);
                                let st = panel_app.state::<AppState>();
                                let mut s = st.settings.lock().unwrap();
                                s.panel_width = dip_w.round();
                                s.panel_height = dip_h.round();
                                let _ = s.save(&st.home);
                            }
                        }
                    }
                    _ => {}
                });
            }

            // 2. Keep the docked rail fixed. Only the adjacent card changes bounds.
            let flyout = WebviewWindowBuilder::new(
                &handle,
                "flyout",
                WebviewUrl::App("index.html?window=flyout".into()),
            )
            .title("TodoCue Flyout")
            .inner_size(374.0, 286.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .focused(false)
            .visible(false)
            .build()?;
            let flyout_app = handle.clone();
            flyout.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    dismiss_flyout(&flyout_app, &flyout_app.state::<AppState>());
                }
            });

            let (cw, ch) = handle.state::<AppState>().capsule_size(&initial_settings);
            let capsule = WebviewWindowBuilder::new(
                &handle,
                "capsule",
                WebviewUrl::App("index.html?window=capsule".into()),
            )
            .title("TodoCue Capsule")
            .inner_size(cw, ch)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .visible(false)
            .build()?;

            win_native::style_capsule_window(&capsule, false);
            win_native::position_capsule(
                &capsule,
                &initial_settings.capsule_edge,
                initial_settings.capsule_anchor,
                cw,
                ch,
            );
            if initial_settings.capsule_enabled {
                win_native::show_no_activate(&capsule);
            }

            // 3. System tray + global shortcut
            let _ = setup_tray(&handle, initial_remaining);
            let _ = register_global_shortcut(&handle, &initial_settings.global_shortcut);

            // 4. Start embedded TodoCue-compatible HTTP/SSE local API server
            let api_engine = Arc::clone(&engine);
            let api_home = home.clone();
            let api_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(info) = api_server::start_local_api(api_engine, api_home).await {
                    let st = api_handle.state::<AppState>();
                    *st.connection.lock().unwrap() = Some(info.clone());
                    let _ = api_handle.emit("runtime:connected", info);
                }
            });

            // 5. Bridge engine events -> frontend windows & live tray badge
            let ev_engine = Arc::clone(&engine);
            let ev_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut rx = ev_engine.subscribe();
                while let Ok(ev) = rx.recv().await {
                    let _ = ev_handle.emit("runtime:event", &ev);
                    if let Ok(today) = ev_engine.today_view() {
                        update_tray_badge(&ev_handle, today.remaining);
                    }
                }
            });

            // 6. Start reminder scheduler & capsule watcher
            scheduler::spawn_reminder_scheduler(Arc::clone(&engine), handle.clone());
            spawn_capsule_watcher(handle);

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running TodoCue Windows");
}

#[cfg(test)]
mod follow_tests {
    use super::*;

    #[test]
    fn follows_once_after_one_continuous_second() {
        let mut follow = CapsuleFollow::default();
        let start = Instant::now();
        let target = Some(MonitorOrigin::new(1920, 0));
        assert_eq!(follow.update(target, start), None);
        assert_eq!(follow.update(target, start + Duration::from_millis(999)), None);
        assert_eq!(follow.update(target, start + Duration::from_secs(1)), target);
        assert_eq!(follow.update(None, start + Duration::from_secs(2)), None);
    }

    #[test]
    fn interruption_or_switch_to_a_third_monitor_restarts_dwell() {
        let target = Some(MonitorOrigin::new(-1080, -120));
        for interruption in [None, Some(MonitorOrigin::new(1920, 0))] {
            let mut follow = CapsuleFollow::default();
            let start = Instant::now();
            let at = |ms| start + Duration::from_millis(ms);
            assert_eq!(follow.update(target, at(0)), None);
            assert_eq!(follow.update(interruption, at(900)), None);
            assert_eq!(follow.update(target, at(1100)), None);
            assert_eq!(follow.update(target, at(2099)), None);
            assert_eq!(follow.update(target, at(2100)), target);
        }
    }
}
