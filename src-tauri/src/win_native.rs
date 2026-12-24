use crate::settings::DockEdge;
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

#[derive(Debug, Clone, Copy)]
pub struct WorkRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub scale: f64,
}

impl WorkRect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Computes physical work area of the monitor containing the cursor (or primary monitor).
#[cfg(windows)]
pub fn active_monitor_work_rect(window: &WebviewWindow) -> WorkRect {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO,
        MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let scale = window.scale_factor().unwrap_or(1.0);
    unsafe {
        let mut pt = POINT::default();
        let hmon = if GetCursorPos(&mut pt).is_ok() {
            MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
        } else if let Ok(hwnd) = window.hwnd() {
            MonitorFromWindow(
                windows::Win32::Foundation::HWND(hwnd.0 as *mut _),
                MONITOR_DEFAULTTONEAREST,
            )
        } else {
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST)
        };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            let r = info.rcWork;
            return WorkRect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
                scale,
            };
        }
    }
    WorkRect {
        left: 0,
        top: 0,
        right: (1920.0 * scale) as i32,
        bottom: (1040.0 * scale) as i32,
        scale,
    }
}

#[cfg(not(windows))]
pub fn active_monitor_work_rect(_window: &WebviewWindow) -> WorkRect {
    WorkRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
        scale: 1.0,
    }
}

/// Places the main Dial panel neatly on the right side of the active monitor's work area
/// without overlapping the Windows taskbar.
pub fn position_panel_on_work_area(window: &WebviewWindow, width_dip: f64, height_dip: f64) {
    let rect = active_monitor_work_rect(window);
    let scale = rect.scale;
    let margin = (16.0 * scale).round() as i32;
    let max_h = (rect.height() - margin * 2).max((420.0 * scale) as i32);
    let phys_w = (width_dip * scale).round() as i32;
    let phys_h = ((height_dip * scale).round() as i32).min(max_h);

    let x = rect.right - phys_w - margin;
    let y = rect.top + ((rect.height() - phys_h) / 2).max(margin);

    let _ = window.set_size(PhysicalSize::new(phys_w as u32, phys_h as u32));
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// Restores the panel to its remembered position if valid, otherwise snaps to the right edge.
pub fn position_panel_or_restore(
    window: &WebviewWindow,
    width_dip: f64,
    height_dip: f64,
    saved_x: Option<i32>,
    saved_y: Option<i32>,
) {
    if let (Some(x), Some(y)) = (saved_x, saved_y) {
        let scale = window.scale_factor().unwrap_or(1.0);
        let phys_w = (width_dip * scale).round() as u32;
        let phys_h = (height_dip * scale).round() as u32;
        let _ = window.set_size(PhysicalSize::new(phys_w, phys_h));
        let _ = window.set_position(PhysicalPosition::new(x, y));
    } else {
        position_panel_on_work_area(window, width_dip, height_dip);
    }
}

/// Only a different monitor can start a follow timer. Ignore unavailable cursor data.
pub fn capsule_follow_target(window: &WebviewWindow) -> Option<tauri::Monitor> {
    let cursor = window.cursor_position().ok()?;
    let target = window.monitor_from_point(cursor.x, cursor.y).ok()??;
    let current = window.current_monitor().ok()??;
    (target.position() != current.position()).then_some(target)
}

pub fn move_capsule_to_monitor(
    window: &WebviewWindow,
    monitor: &tauri::Monitor,
    edge: &DockEdge,
    anchor: f64,
    size: (f64, f64),
) {
    let area = monitor.work_area();
    let rect = WorkRect {
        left: area.position.x,
        top: area.position.y,
        right: area.position.x + area.size.width as i32,
        bottom: area.position.y + area.size.height as i32,
        scale: monitor.scale_factor(),
    };
    let (position, size) = capsule_bounds(rect, edge, anchor, size.0, size.1);
    // Move before resizing so Windows processes any DPI change on the target display.
    let _ = window.set_position(position);
    let _ = window.set_size(size);
}

/// Places the docked capsule on Top, Left, or Right edge of the work area using `anchor` (0..=1).
pub fn position_capsule(
    window: &WebviewWindow,
    edge: &DockEdge,
    anchor: f64,
    width_dip: f64,
    height_dip: f64,
) {
    let rect = monitor_work_rect_for_window(window);
    let (position, size) = capsule_bounds(rect, edge, anchor, width_dip, height_dip);
    let _ = set_capsule_bounds(window, position, size);
}

pub fn cursor_over_capsule(rail: &WebviewWindow) -> bool {
    let (Ok(cursor), Ok(pos), Ok(size)) = (rail.cursor_position(), rail.outer_position(), rail.outer_size()) else {
        return false;
    };
    (0.0..size.width as f64).contains(&(cursor.x - pos.x as f64))
        && (0.0..size.height as f64).contains(&(cursor.y - pos.y as f64))
}

// Only the card is clamped at a corner. Use the actual rail bounds, including
// any DPI rounding, so the pointer can travel between adjacent windows.
fn flyout_bounds(
    rect: WorkRect,
    edge: &DockEdge,
    pill: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    width: f64,
    height: f64,
) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let pad = (6.0 * rect.scale).round() as i32;
    let left = rect.left + pad;
    let top = rect.top + pad;
    let right = rect.right - pad;
    let bottom = rect.bottom - pad;
    let next_x = pill.x + size.width as i32;
    let next_y = pill.y + size.height as i32;
    let (max_w, max_h) = match edge {
        DockEdge::Left => (right - next_x, bottom - top),
        DockEdge::Right => (pill.x - left, bottom - top),
        DockEdge::Top => (right - left, bottom - next_y),
    };
    let w = ((width * rect.scale).round() as i32).clamp(1, max_w.max(1));
    let h = ((height * rect.scale).round() as i32).clamp(1, max_h.max(1));
    let y = pill.y.clamp(top, (bottom - h).max(top));
    let (x, y) = match edge {
        DockEdge::Left => (next_x, y),
        DockEdge::Right => (pill.x - w, y),
        DockEdge::Top => {
            let x = pill.x + (size.width as i32 - w) / 2;
            (x.clamp(left, (right - w).max(left)), next_y)
        }
    };
    (PhysicalPosition::new(x, y), PhysicalSize::new(w as u32, h as u32))
}

pub fn position_flyout(
    rail: &WebviewWindow,
    card: &WebviewWindow,
    edge: &DockEdge,
    width: f64,
    height: f64,
) -> tauri::Result<()> {
    let (pos, size) = flyout_bounds(
        monitor_work_rect_for_window(rail),
        edge,
        rail.outer_position()?,
        rail.outer_size()?,
        width,
        height,
    );
    set_capsule_bounds(card, pos, size)
}

fn set_capsule_bounds(
    window: &WebviewWindow,
    pos: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
) -> tauri::Result<()> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE};
        // Move and resize together, without an intermediate frame at the old origin.
        let hwnd = windows::Win32::Foundation::HWND(window.hwnd()?.0 as *mut _);
        unsafe {
            if SetWindowPos(hwnd, HWND_TOPMOST, pos.x, pos.y, size.width as i32,
                size.height as i32, SWP_NOACTIVATE).is_ok() {
                return Ok(());
            }
        }
    }
    window.set_position(pos)?;
    window.set_size(size)
}

fn capsule_bounds(
    rect: WorkRect,
    edge: &DockEdge,
    anchor: f64,
    width_dip: f64,
    height_dip: f64,
) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let scale = rect.scale;
    let phys_w = (width_dip * scale).round() as i32;
    let phys_h = (height_dip * scale).round() as i32;
    let pad = (6.0 * scale).round() as i32;
    let a = anchor.clamp(0.0, 1.0);

    let span_x = (rect.width() - phys_w - pad * 2).max(0) as f64;
    let span_y = (rect.height() - phys_h - pad * 2).max(0) as f64;
    let y = rect.top + pad + (span_y * a).round() as i32;
    let (x, y) = match edge {
        DockEdge::Top => (rect.left + pad + (span_x * a).round() as i32, rect.top + pad),
        DockEdge::Right => (rect.right - phys_w - pad, y),
        DockEdge::Left => (rect.left + pad, y),
    };

    (
        PhysicalPosition::new(x, y),
        PhysicalSize::new(phys_w as u32, phys_h as u32),
    )
}

/// Computes the work area of the monitor that currently contains `window`.
#[cfg(windows)]
pub fn monitor_work_rect_for_window(window: &WebviewWindow) -> WorkRect {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    let scale = window.scale_factor().unwrap_or(1.0);
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            let hmon = MonitorFromWindow(
                windows::Win32::Foundation::HWND(hwnd.0 as *mut _),
                MONITOR_DEFAULTTONEAREST,
            );
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut info).as_bool() {
                let r = info.rcWork;
                return WorkRect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                    scale,
                };
            }
        }
    }
    active_monitor_work_rect(window)
}

#[cfg(not(windows))]
pub fn monitor_work_rect_for_window(window: &WebviewWindow) -> WorkRect {
    active_monitor_work_rect(window)
}

/// Given where the user dropped the capsule, determines the nearest dock edge (Left/Right/Top)
/// and normalized anchor position (0.0..=1.0) along that edge.
pub fn snap_capsule_edge_and_anchor(window: &WebviewWindow) -> Option<(DockEdge, f64)> {
    let pos = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    let rect = monitor_work_rect_for_window(window);
    let scale = rect.scale;
    let pad = (6.0 * scale).round() as i32;

    // Edge-to-edge gaps so tall/wide pills snap fairly to Top, Left, or Right
    let gap_top = (pos.y - rect.top).max(0);
    let gap_left = (pos.x - rect.left).max(0);
    let gap_right = (rect.right - (pos.x + size.width as i32)).max(0);
    let top_band = (96.0 * scale).round() as i32;
    let side_hug = (24.0 * scale).round() as i32;
    let deep_top = (44.0 * scale).round() as i32;

    let edge = if gap_top <= deep_top
        || (gap_top <= top_band && gap_left > side_hug && gap_right > side_hug)
        || (gap_top < gap_left && gap_top < gap_right)
    {
        DockEdge::Top
    } else if gap_left <= gap_right {
        DockEdge::Left
    } else {
        DockEdge::Right
    };

    let anchor = match edge {
        DockEdge::Top => {
            let span = (rect.width() - size.width as i32 - pad * 2).max(1) as f64;
            ((pos.x - rect.left - pad) as f64 / span).clamp(0.0, 1.0)
        }
        DockEdge::Left | DockEdge::Right => {
            let span = (rect.height() - size.height as i32 - pad * 2).max(1) as f64;
            ((pos.y - rect.top - pad) as f64 / span).clamp(0.0, 1.0)
        }
    };

    Some((edge, anchor))
}

#[cfg(windows)]
pub fn is_left_mouse_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 }
}

#[cfg(not(windows))]
pub fn is_left_mouse_down() -> bool {
    false
}

/// Applies clean Windows 10/11 window styles: toolwindow flag for capsule (never shows in Alt+Tab),
/// non-activating when passive, and no ugly GDI jagged clipping.
#[cfg(windows)]
pub fn style_capsule_window(window: &WebviewWindow, interactive: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    if let Ok(raw) = window.hwnd() {
        let hwnd = HWND(raw.0 as *mut _);
        unsafe {
            let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            ex |= WS_EX_TOOLWINDOW.0;
            if interactive {
                ex &= !WS_EX_NOACTIVATE.0;
            } else {
                ex |= WS_EX_NOACTIVATE.0;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn style_capsule_window(_window: &WebviewWindow, _interactive: bool) {}

/// Shows a window without stealing keyboard focus from the user's active application.
#[cfg(windows)]
pub fn show_no_activate(window: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SW_SHOWNOACTIVATE,
    };
    if let Ok(raw) = window.hwnd() {
        let hwnd = HWND(raw.0 as *mut _);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn show_no_activate(window: &WebviewWindow) {
    let _ = window.show();
}

// A SW_SHOWNOACTIVATE preview may still be marked hidden in Tao. In that case
// hide() alone is a no-op. Also sync Tao for cards explicitly shown on pin.
pub fn hide_capsule_window(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Ok(raw) = window.hwnd() {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
        unsafe {
            let _ = ShowWindow(HWND(raw.0 as *mut _), SW_HIDE);
        }
    }
    let _ = window.hide();
}

/// (cursor outside both windows, dismiss immediately)
#[cfg(windows)]
pub fn capsule_pointer_state(window: &WebviewWindow, card: &WebviewWindow) -> (bool, bool) {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};

    unsafe {
        let left_down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
        let right_down = (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0;
        let escape = (GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000) != 0;
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return (false, escape);
        }
        let outside = [window, card].iter().all(|w| {
            let mut rect = RECT::default();
            w.hwnd().is_ok_and(|raw| {
                GetWindowRect(HWND(raw.0 as *mut _), &mut rect).is_ok()
                    && (pt.x < rect.left || pt.x >= rect.right || pt.y < rect.top || pt.y >= rect.bottom)
            })
        });
        (outside, escape || (outside && (left_down || right_down)))
    }
}

#[cfg(not(windows))]
pub fn capsule_pointer_state(_window: &WebviewWindow, _card: &WebviewWindow) -> (bool, bool) {
    (false, false)
}

/// Detects true borderless fullscreen applications (games, fullscreen video) on the capsule's monitor,
/// ignoring normal maximized windows and the Windows desktop/taskbar.
#[cfg(windows)]
pub fn is_fullscreen_active(window: &WebviewWindow) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
        GetWindowThreadProcessId, GWL_STYLE, WS_CAPTION,
    };

    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == std::process::id() {
            return false;
        }
        // Normal decorated maximized window has WS_CAPTION
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        if style & WS_CAPTION.0 != 0 {
            return false;
        }
        let mut cls = [0u16; 128];
        let len = GetClassNameW(fg, &mut cls);
        let class_name = String::from_utf16_lossy(&cls[..len.max(0) as usize]);
        if matches!(
            class_name.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }

        let Ok(own_hwnd) = window.hwnd() else {
            return false;
        };
        let own_mon = MonitorFromWindow(HWND(own_hwnd.0 as *mut _), MONITOR_DEFAULTTONEAREST);
        let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if own_mon != fg_mon {
            return false;
        }

        let mut fg_rect = RECT::default();
        if GetWindowRect(fg, &mut fg_rect).is_err() {
            return false;
        }
        let mut mon_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(fg_mon, &mut mon_info).as_bool() {
            return false;
        }
        let m = mon_info.rcMonitor;
        fg_rect.left <= m.left
            && fg_rect.top <= m.top
            && fg_rect.right >= m.right
            && fg_rect.bottom >= m.bottom
    }
}

#[cfg(not(windows))]
pub fn is_fullscreen_active(_window: &WebviewWindow) -> bool {
    false
}

/// Sends a native Windows 10/11 Toast notification using WinRT XML.
#[cfg(windows)]
pub fn send_windows_toast(title: &str, body: &str, task_id: &str) {
    use windows::core::HSTRING;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

    const AUMID: &str = "com.todocue.win";
    ensure_aumid_registered(AUMID, "TodoCue");

    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    };

    let t = esc(title);
    let b = esc(body);
    let id = esc(task_id);

    // Windows 10/11 requires <actions> for scenario="reminder"; fall back to plain toast if rejected.
    let reminder_xml = format!(
        r#"<toast scenario="reminder" launch="todocue://task/{id}"><visual><binding template="ToastGeneric"><text>{t}</text><text>{b}</text></binding></visual><actions><action content="知道了" activationType="system" arguments="dismiss"/></actions></toast>"#
    );
    let plain_xml = format!(
        r#"<toast launch="todocue://task/{id}"><visual><binding template="ToastGeneric"><text>{t}</text><text>{b}</text></binding></visual></toast>"#
    );

    let try_show = |xml: &str| -> windows::core::Result<()> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        let notifier =
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?;
        notifier.Show(&toast)?;
        Ok(())
    };

    if try_show(&reminder_xml).is_err() {
        let _ = try_show(&plain_xml);
    }
}

#[cfg(windows)]
fn ensure_aumid_registered(aumid: &str, display_name: &str) {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, REG_SZ,
    };
    unsafe {
        let subkey = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{aumid}"));
        let mut hkey = HKEY::default();
        if RegCreateKeyW(HKEY_CURRENT_USER, &subkey, &mut hkey).is_ok() {
            let value_name = HSTRING::from("DisplayName");
            let mut wide: Vec<u16> = display_name.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_mut_ptr() as *const u8, wide.len() * 2);
            let _ = RegSetValueExW(hkey, &value_name, 0, REG_SZ, Some(bytes));
            let _ = RegCloseKey(hkey);
        }
    }
}

#[cfg(not(windows))]
pub fn send_windows_toast(_title: &str, _body: &str, _task_id: &str) {}

/// Renders a crisp 32x32 RGBA system tray icon: graphite rounded tile + signal orange open Cue ring
/// + live orange activity dot when tasks remain today.
pub fn render_tray_rgba(remaining: usize) -> Vec<u8> {
    const SIZE: usize = 32;
    let mut buf = vec![0u8; SIZE * SIZE * 4];
    let cx = 15.5_f32;
    let cy = 15.5_f32;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32;
            let fy = y as f32;
            let idx = (y * SIZE + x) * 4;

            // Rounded square background (graphite #1C1D20)
            let dx = (fx - cx).abs() - 9.0;
            let dy = (fy - cy).abs() - 9.0;
            let outside = (dx.max(0.0).hypot(dy.max(0.0))) - 6.0;
            if outside <= 0.5 {
                let alpha = ((0.5 - outside).clamp(0.0, 1.0) * 255.0) as u8;
                buf[idx] = 0x1C;
                buf[idx + 1] = 0x1D;
                buf[idx + 2] = 0x20;
                buf[idx + 3] = alpha;

                // Signal orange open ring (#F26A2E)
                let dist = (fx - cx).hypot(fy - cy);
                let angle = (fy - cy).atan2(fx - cx); // -PI..PI
                let in_ring = (dist - 8.5).abs() <= 2.3;
                // Gap at upper-right (-0.95 .. -0.15 rad)
                let in_gap = angle > -1.05 && angle < -0.15;
                if in_ring && !in_gap {
                    buf[idx] = 0xF2;
                    buf[idx + 1] = 0x6A;
                    buf[idx + 2] = 0x2E;
                    buf[idx + 3] = 255;
                }

                // Cue dot in upper-right gap (brighter/larger when remaining > 0)
                let dot_x = cx + 6.4;
                let dot_y = cy - 5.4;
                let dot_r = if remaining > 0 { 2.7 } else { 1.8 };
                if (fx - dot_x).hypot(fy - dot_y) <= dot_r {
                    buf[idx] = if remaining > 0 { 0xFF } else { 0x9A };
                    buf[idx + 1] = if remaining > 0 { 0x8A } else { 0x9D };
                    buf[idx + 2] = if remaining > 0 { 0x52 } else { 0xA3 };
                    buf[idx + 3] = 255;
                }
            }
        }
    }
    buf
}

#[cfg(test)]
mod capsule_tests {
    use super::*;

    #[test]
    fn single_balance_uses_a_compact_viewport_at_the_same_anchor() {
        let rect = WorkRect { left: 0, top: 0, right: 1920, bottom: 1032, scale: 1.25 };
        for edge in [DockEdge::Top, DockEdge::Left, DockEdge::Right] {
            let bounds = |dual| {
                let (w, h) = crate::collapsed_capsule_size(&edge, true, dual);
                capsule_bounds(rect, &edge, 0.5, w, h)
            };
            let (pos, size) = bounds(false);
            let (wide, both) = bounds(true);
            if edge == DockEdge::Top {
                assert_eq!(size.width, 210);
                assert_eq!(pos.x * 2 + size.width as i32, wide.x * 2 + both.width as i32);
                assert_eq!(pos.y, wide.y);
            } else {
                assert_eq!(size.height, 140);
                assert_eq!(pos.x, wide.x);
                assert!(size.height < both.height);
            }
        }
    }

    #[test]
    fn bottom_rail_is_adjacent_to_both_cards_without_moving() {
        let rect = WorkRect { left: 0, top: 0, right: 1920, bottom: 1032, scale: 1.0 };
        for edge in [DockEdge::Left, DockEdge::Right] {
            let (w, h) = crate::collapsed_capsule_size(&edge, true, true);
            let (pill, size) = capsule_bounds(rect, &edge, 0.885714, w, h);
            assert_eq!(pill.y, 793);
            for (w,h) in [(374.,286.), (548.,620.)] {
                let (pos, card) = flyout_bounds(rect, &edge, pill, size, w, h);
                assert_eq!(pos.y + card.height as i32, 1026);
                if edge == DockEdge::Left {
                    assert_eq!(pos.x, pill.x + size.width as i32);
                } else {
                    assert_eq!(pos.x + card.width as i32, pill.x);
                }
            }
        }
    }

    #[test]
    fn top_flyout_respects_scaled_monitor_corners() {
        let rect = WorkRect { left: -1080, top: -120, right: 0, bottom: 780, scale: 1.5 };
        for anchor in [0., 1.] {
            let (w, h) = crate::collapsed_capsule_size(&DockEdge::Top, true, true);
            let (pill, size) = capsule_bounds(rect, &DockEdge::Top, anchor, w, h);
            assert_eq!(size, PhysicalSize::new(336, 57));
            let (pos, card) = flyout_bounds(rect, &DockEdge::Top, pill, size, 548., 620.);
            assert_eq!(pos.y, pill.y + 57);
            assert!(pos.x >= -1071 && pos.x + card.width as i32 <= -9);
            assert_eq!(pos.y + card.height as i32, 771);
        }
    }

    #[test]
    fn docking_uses_target_work_area_and_scale() {
        let rect = WorkRect {
            left: -1080,
            top: -120,
            right: 0,
            bottom: 1752,
            scale: 1.5,
        };
        for (edge, x, y, width, height) in [
            (DockEdge::Left, -1071, 732, 90, 168),
            (DockEdge::Right, -99, 732, 90, 168),
            (DockEdge::Top, -654, -111, 228, 57),
        ] {
            let (w, h) = crate::collapsed_capsule_size(&edge, false, false);
            let (position, size) = capsule_bounds(rect, &edge, 0.5, w, h);
            assert_eq!(position, PhysicalPosition::new(x, y));
            assert_eq!(size, PhysicalSize::new(width, height));
        }
    }
}
