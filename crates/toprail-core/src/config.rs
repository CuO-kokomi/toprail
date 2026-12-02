use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Loopback hook/server protocol version.
pub const PROTOCOL_VERSION: u32 = 1;

/// Canonical directory name under the OS standard config directory.
pub const APP_CONFIG_DIR_NAME: &str = "toprail";

/// Returns `~/.config/toprail` (Linux/macOS XDG-aligned fallback) or OS standard config dir.
pub fn config_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join(APP_CONFIG_DIR_NAME);
        }
    }
    if let Some(home) = dirs::home_dir() {
        #[cfg(target_os = "windows")]
        {
            if let Some(cfg) = dirs::config_dir() {
                return cfg.join(APP_CONFIG_DIR_NAME);
            }
        }
        return home.join(".config").join(APP_CONFIG_DIR_NAME);
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(APP_CONFIG_DIR_NAME)
}

/// Path to the owner-only `runtime.json` file holding loopback port & Bearer token.
pub fn runtime_file_path() -> PathBuf {
    config_dir().join("runtime.json")
}

/// The 11 supported modular HUD widgets across Tier 1, Tier 2, and Tier 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetId {
    // Tier 1 — Core AI coding fleet
    AgentStatus,
    UsageCost,
    SessionHistory,
    // Tier 2 — Developer companions
    GitStatus,
    SystemStats,
    PortMonitor,
    Docker,
    FocusTimer,
    // Tier 3 — Productivity utilities (explicitly kept)
    Clipboard,
    Translator,
    QuickLaunch,
}

impl WidgetId {
    pub const ALL: [WidgetId; 11] = [
        Self::AgentStatus,
        Self::UsageCost,
        Self::SessionHistory,
        Self::GitStatus,
        Self::SystemStats,
        Self::PortMonitor,
        Self::Docker,
        Self::FocusTimer,
        Self::Clipboard,
        Self::Translator,
        Self::QuickLaunch,
    ];

    pub fn tier(self) -> WidgetTier {
        match self {
            Self::AgentStatus | Self::UsageCost | Self::SessionHistory => WidgetTier::Core,
            Self::GitStatus
            | Self::SystemStats
            | Self::PortMonitor
            | Self::Docker
            | Self::FocusTimer => WidgetTier::Companion,
            Self::Clipboard | Self::Translator | Self::QuickLaunch => WidgetTier::Utility,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetTier {
    Core,
    Companion,
    Utility,
}

/// Per-widget enablement, ordering, and custom configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct WidgetConfig {
    pub id: WidgetId,
    pub enabled: bool,
    pub order: u32,
    #[serde(default = "default_json_object")]
    pub settings: serde_json::Value,
}

fn default_json_object() -> serde_json::Value {
    serde_json::Value::Object(serde_json::Map::new())
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacementMode {
    #[default]
    FlushTop,
    FloatingTop,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayMode {
    #[default]
    CenteredOverlay,
    InlineIsland,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlassTheme {
    #[default]
    Obsidian,
    Frosted,
}

/// User-persisted application preferences.
///
/// Privacy-sensitive features (`clipboard_opt_in`, `global_shortcuts_opt_in`)
/// default strictly to `false`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct AppSettings {
    pub locale: String,
    pub placement: PlacementMode,
    pub glass_theme: GlassTheme,
    pub overlay_mode: OverlayMode,
    #[serde(default = "default_true")]
    pub peek_notifications: bool,
    #[serde(default = "default_true")]
    pub peek_on_status_change: bool,
    pub desktop_notifications: bool,
    pub sound_effects: bool,
    pub launch_at_login: bool,
    pub clipboard_opt_in: bool,
    pub global_shortcuts_opt_in: bool,
    pub preferred_terminal: Option<String>,
    pub preferred_editor: Option<String>,
    pub hud_monitor_id: Option<String>,
    pub active_widgets: Vec<WidgetConfig>,
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_enabled = [
            WidgetId::AgentStatus,
            WidgetId::UsageCost,
            WidgetId::SessionHistory,
            WidgetId::GitStatus,
            WidgetId::SystemStats,
        ];
        let active_widgets = WidgetId::ALL
            .iter()
            .enumerate()
            .map(|(idx, id)| WidgetConfig {
                id: *id,
                enabled: default_enabled.contains(id),
                order: idx as u32,
                settings: default_json_object(),
            })
            .collect();

        Self {
            locale: "en".to_string(),
            placement: PlacementMode::FlushTop,
            glass_theme: GlassTheme::Obsidian,
            overlay_mode: OverlayMode::CenteredOverlay,
            peek_notifications: true,
            peek_on_status_change: true,
            desktop_notifications: true,
            sound_effects: false,
            launch_at_login: false,
            clipboard_opt_in: false,
            global_shortcuts_opt_in: false,
            preferred_terminal: None,
            preferred_editor: None,
            hud_monitor_id: None,
            active_widgets,
        }
    }
}

fn default_corner_radius() -> f64 {
    21.0
}

/// Logical interactive rectangle of the visible island inside the max-envelope
/// transparent HUD window. Reported from frontend to `toprail-platform` to drive
/// native OS click-through, keyboard-focus gating, and behind-window vibrancy masking.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ActiveRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub wants_keyboard: bool,
    pub expanded: bool,
    #[serde(default = "default_corner_radius")]
    pub corner_radius: f64,
    #[serde(default)]
    pub square_top_corners: bool,
    #[serde(default)]
    pub vibrancy_enabled: bool,
}

impl ActiveRect {
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px <= (self.x + self.width) && py >= self.y && py <= (self.y + self.height)
    }
}

/// Loopback server connection metadata written with `0600` / user-only ACL permissions
/// to `runtime.json` so `toprail-hook` can authenticate without hardcoding ports or secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct RuntimeConnectionInfo {
    pub port: u16,
    pub token: String,
    pub pid: u32,
    pub started_at: DateTime<Utc>,
    pub protocol_version: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_rect_deserializes_legacy_and_vibrancy_fields() {
        let legacy_json = r#"{
            "x": 362.0,
            "y": 0.0,
            "width": 284.0,
            "height": 42.0,
            "wants_keyboard": false,
            "expanded": false
        }"#;
        let legacy: ActiveRect = serde_json::from_str(legacy_json).expect("legacy ActiveRect");
        assert_eq!(legacy.corner_radius, 21.0);
        assert!(!legacy.square_top_corners);
        assert!(!legacy.vibrancy_enabled);

        let full = ActiveRect {
            x: 36.0,
            y: 0.0,
            width: 936.0,
            height: 234.0,
            wants_keyboard: true,
            expanded: true,
            corner_radius: 34.0,
            square_top_corners: true,
            vibrancy_enabled: true,
        };
        let encoded = serde_json::to_string(&full).expect("encode full ActiveRect");
        let decoded: ActiveRect = serde_json::from_str(&encoded).expect("decode full ActiveRect");
        assert_eq!(decoded, full);
    }

    #[test]
    fn app_settings_defaults_peek_on_status_change_for_legacy_json() {
        let mut legacy_value = serde_json::to_value(AppSettings::default()).expect("serialize");
        legacy_value
            .as_object_mut()
            .expect("settings object")
            .remove("peek_on_status_change");
        let decoded: AppSettings =
            serde_json::from_value(legacy_value).expect("deserialize legacy AppSettings");
        assert!(decoded.peek_on_status_change);

        let disabled = AppSettings {
            peek_on_status_change: false,
            ..AppSettings::default()
        };
        let roundtrip: AppSettings =
            serde_json::from_str(&serde_json::to_string(&disabled).expect("encode"))
                .expect("decode");
        assert!(!roundtrip.peek_on_status_change);
    }
}
