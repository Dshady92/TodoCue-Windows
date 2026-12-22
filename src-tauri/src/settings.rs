use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DockEdge {
    Top,
    Left,
    Right,
}

impl Default for DockEdge {
    fn default() -> Self {
        Self::Right
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DesktopSettings {
    pub language: String,          // "zh-CN" | "en"
    pub theme: String,             // "system" | "light" | "dark"
    pub panel_width: f64,          // 320..=640
    pub panel_height: f64,         // 420..=1000
    pub panel_x: Option<i32>,      // remembered physical X (None = snap right)
    pub panel_y: Option<i32>,      // remembered physical Y
    pub panel_pinned: bool,        // always-on-top & stay open on Esc/blur
    pub show_in_taskbar: bool,     // Windows-specific: allow Alt+Tab & Taskbar icon
    pub capsule_enabled: bool,     // show docked edge capsule
    pub vibe_enabled: bool,
    pub vibe_window: String,
    pub capsule_edge: DockEdge,    // "top" | "left" | "right"
    pub capsule_anchor: f64,       // 0.04..=0.90 position ratio along the docked edge
    pub quiet_fullscreen: bool,    // hide capsule during fullscreen video/games
    pub global_shortcut: String,   // e.g. "Alt+Shift+Space"
    pub autostart: bool,           // launch at Windows login
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            language: "zh-CN".to_string(),
            theme: "system".to_string(),
            panel_width: 360.0,
            panel_height: 700.0,
            panel_x: None,
            panel_y: None,
            panel_pinned: true,
            show_in_taskbar: true,
            capsule_enabled: true,
            vibe_enabled: crate::vibebar::installed(),
            vibe_window: "weekly".into(),
            capsule_edge: DockEdge::Right,
            capsule_anchor: 0.24,
            quiet_fullscreen: true,
            global_shortcut: "Alt+Shift+Space".to_string(),
            autostart: false,
        }
    }
}

impl DesktopSettings {
    pub fn sanitize(&mut self) {
        if !matches!(self.vibe_window.as_str(), "weekly" | "five_hour") {
            self.vibe_window = "weekly".into();
        }
        if self.language != "zh-CN" && self.language != "en" {
            self.language = "zh-CN".to_string();
        }
        if !["system", "light", "dark"].contains(&self.theme.as_str()) {
            self.theme = "system".to_string();
        }
        self.panel_width = self.panel_width.clamp(320.0, 640.0);
        self.panel_height = self.panel_height.clamp(420.0, 1200.0);
        if !self.capsule_anchor.is_finite() {
            self.capsule_anchor = 0.24;
        }
        self.capsule_anchor = self.capsule_anchor.clamp(0.0, 1.0);
    }

    pub fn load(home: &Path) -> Self {
        let path = home.join("desktop-win-settings.json");
        let mut settings = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<DesktopSettings>(&s).ok())
            .unwrap_or_default();
        settings.sanitize();
        settings
    }

    pub fn save(&self, home: &Path) -> Result<(), String> {
        fs::create_dir_all(home).map_err(|e| e.to_string())?;
        let path = home.join("desktop-win-settings.json");
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, json).map_err(|e| e.to_string())
    }
}
