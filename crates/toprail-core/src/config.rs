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

pub fn default_translator_preset() -> String {
    "instant_free".to_string()
}

pub fn default_translator_shortcut() -> String {
    "Alt+A".to_string()
}

pub fn default_selection_translate_shortcut() -> String {
    "Alt+D".to_string()
}

pub fn default_screenshot_translate_shortcut() -> String {
    "Alt+S".to_string()
}

pub fn default_palette_shortcut() -> String {
    "CommandOrControl+Shift+K".to_string()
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
    /// Bright macOS Light Frost / light acrylic vibrancy.
    #[serde(rename = "light")]
    Light,
    /// True OLED pitch-black gloss shell with native behind-window blur disabled.
    #[serde(rename = "pure_black")]
    PureBlack,
    /// Fully transparent shell: no native behind-window blur (no Mica/Acrylic/vibrancy).
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollapsedQuotaRingMode {
    #[default]
    FiveHour,
    Bottleneck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollapsedGlassStyle {
    #[default]
    Auto,
    Solid,
    Glass,
}

/// User-persisted application preferences.
///
/// Privacy-sensitive clipboard history (`clipboard_opt_in`) defaults strictly to `false`.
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
    #[serde(default = "default_true")]
    pub show_collapsed_quota_ring: bool,
    #[serde(default)]
    pub collapsed_quota_ring_mode: CollapsedQuotaRingMode,
    /// Rounds the top-left/top-right corners of the collapsed flush-top pill.
    /// `false` (default) keeps the pill square-topped so it merges with the screen edge.
    #[serde(default)]
    pub flush_collapsed_top_rounded: bool,
    /// Background style for the collapsed pill (`auto` = Glass on Windows / Solid on macOS).
    #[serde(default)]
    pub collapsed_glass_style: CollapsedGlassStyle,
    /// Compact 2-icon collapsed capsule that stretches horizontally on status changes.
    /// Defaults to `false` for `flush_top` and `true` when switching to `floating_top`.
    #[serde(default)]
    pub compact_collapsed_pill: bool,
    /// User-dragged horizontal offset (logical pt) relative to the default floating top-center anchor.
    #[serde(default)]
    pub floating_offset_x: Option<f64>,
    /// User-dragged vertical offset (logical pt, +down) relative to the default floating top-center anchor.
    #[serde(default)]
    pub floating_offset_y: Option<f64>,
    pub desktop_notifications: bool,
    pub sound_effects: bool,
    #[serde(default = "default_true")]
    pub launch_at_login: bool,
    /// Automatically check GitHub Releases for newer Toprail versions in the background.
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    /// Automatically download and install updates when a newer GitHub Release is detected.
    #[serde(default)]
    pub auto_install_updates: bool,
    /// Automatically back up and wire hooks for detected AI coding agents on startup.
    #[serde(default = "default_true")]
    pub auto_install_hooks: bool,
    /// Automatically copy translated output to the system clipboard.
    #[serde(default)]
    pub translator_auto_copy: bool,
    pub clipboard_opt_in: bool,
    #[serde(default)]
    pub global_shortcuts_opt_in: bool,
    #[serde(default = "default_true")]
    pub global_shortcuts_enabled: bool,
    #[serde(default = "default_translator_shortcut")]
    pub translator_shortcut: String,
    #[serde(default = "default_selection_translate_shortcut")]
    pub selection_translate_shortcut: String,
    #[serde(default = "default_screenshot_translate_shortcut")]
    pub screenshot_translate_shortcut: String,
    #[serde(default = "default_palette_shortcut")]
    pub palette_shortcut: String,
    #[serde(default = "default_translator_preset")]
    pub translator_preset: String,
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
            show_collapsed_quota_ring: true,
            collapsed_quota_ring_mode: CollapsedQuotaRingMode::FiveHour,
            flush_collapsed_top_rounded: false,
            collapsed_glass_style: CollapsedGlassStyle::Auto,
            compact_collapsed_pill: false,
            floating_offset_x: None,
            floating_offset_y: None,
            desktop_notifications: true,
            sound_effects: false,
            launch_at_login: true,
            auto_check_updates: true,
            auto_install_updates: false,
            auto_install_hooks: true,
            translator_auto_copy: false,
            clipboard_opt_in: false,
            global_shortcuts_opt_in: true,
            global_shortcuts_enabled: true,
            translator_shortcut: default_translator_shortcut(),
            selection_translate_shortcut: default_selection_translate_shortcut(),
            screenshot_translate_shortcut: default_screenshot_translate_shortcut(),
            palette_shortcut: default_palette_shortcut(),
            translator_preset: default_translator_preset(),
            preferred_terminal: None,
            preferred_editor: None,
            hud_monitor_id: None,
            active_widgets,
        }
    }
}

impl AppSettings {
    /// Upgrades legacy `settings.json` configs whose `translator_preset` was `"openai"` (old default)
    /// when the user has not saved an OpenAI API key, routing them seamlessly to `"instant_free"`.
    pub fn upgrade_legacy_translator_preset(&mut self, has_openai_key: bool) -> bool {
        let preset = self.translator_preset.trim();
        if preset.is_empty() || (preset.eq_ignore_ascii_case("openai") && !has_openai_key) {
            self.translator_preset = default_translator_preset();
            return true;
        }
        false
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
    pub top_ear_radius: f64,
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
        assert_eq!(legacy.top_ear_radius, 0.0);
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
            top_ear_radius: 12.0,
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

    #[test]
    fn app_settings_defaults_shortcuts_and_upgrades_legacy_translator_preset() {
        let mut legacy_value = serde_json::to_value(AppSettings::default()).expect("serialize");
        let obj = legacy_value.as_object_mut().expect("settings object");
        for key in [
            "global_shortcuts_enabled",
            "translator_shortcut",
            "selection_translate_shortcut",
            "screenshot_translate_shortcut",
            "palette_shortcut",
            "translator_preset",
            "show_collapsed_quota_ring",
            "collapsed_quota_ring_mode",
            "launch_at_login",
        ] {
            obj.remove(key);
        }

        let decoded: AppSettings =
            serde_json::from_value(legacy_value).expect("deserialize legacy AppSettings");
        assert!(decoded.global_shortcuts_enabled);
        assert_eq!(decoded.translator_shortcut, "Alt+A");
        assert_eq!(decoded.selection_translate_shortcut, "Alt+D");
        assert_eq!(decoded.screenshot_translate_shortcut, "Alt+S");
        assert_eq!(decoded.palette_shortcut, "CommandOrControl+Shift+K");
        assert_eq!(decoded.translator_preset, "instant_free");
        assert!(decoded.show_collapsed_quota_ring);
        assert_eq!(
            decoded.collapsed_quota_ring_mode,
            CollapsedQuotaRingMode::FiveHour
        );
        assert!(decoded.launch_at_login);

        let disabled_ring = AppSettings {
            show_collapsed_quota_ring: false,
            collapsed_quota_ring_mode: CollapsedQuotaRingMode::Bottleneck,
            launch_at_login: false,
            ..AppSettings::default()
        };
        let roundtrip: AppSettings =
            serde_json::from_str(&serde_json::to_string(&disabled_ring).expect("encode"))
                .expect("decode");
        assert!(!roundtrip.show_collapsed_quota_ring);
        assert_eq!(
            roundtrip.collapsed_quota_ring_mode,
            CollapsedQuotaRingMode::Bottleneck
        );
        assert!(!roundtrip.launch_at_login);

        // Legacy explicit "openai" without saved API key upgrades seamlessly to "instant_free".
        let mut legacy_openai = AppSettings {
            translator_preset: "openai".to_string(),
            ..AppSettings::default()
        };
        assert!(legacy_openai.upgrade_legacy_translator_preset(false));
        assert_eq!(legacy_openai.translator_preset, "instant_free");

        // Explicit "openai" WITH saved API key is preserved.
        let mut byok_openai = AppSettings {
            translator_preset: "openai".to_string(),
            ..AppSettings::default()
        };
        assert!(!byok_openai.upgrade_legacy_translator_preset(true));
        assert_eq!(byok_openai.translator_preset, "openai");

        // Other presets (e.g., ollama) are preserved regardless of OpenAI key.
        let mut ollama = AppSettings {
            translator_preset: "ollama".to_string(),
            ..AppSettings::default()
        };
        assert!(!ollama.upgrade_legacy_translator_preset(false));
        assert_eq!(ollama.translator_preset, "ollama");
    }

    #[test]
    fn app_settings_defaults_v11_collapsed_capsule_fields_for_legacy_json() {
        let mut legacy_value = serde_json::to_value(AppSettings::default()).expect("serialize");
        let obj = legacy_value.as_object_mut().expect("settings object");
        for key in [
            "collapsed_glass_style",
            "compact_collapsed_pill",
            "floating_offset_x",
            "floating_offset_y",
        ] {
            obj.remove(key);
        }

        let decoded: AppSettings =
            serde_json::from_value(legacy_value).expect("deserialize legacy AppSettings");
        assert_eq!(decoded.collapsed_glass_style, CollapsedGlassStyle::Auto);
        assert!(!decoded.compact_collapsed_pill);
        assert_eq!(decoded.floating_offset_x, None);
        assert_eq!(decoded.floating_offset_y, None);

        let customized = AppSettings {
            collapsed_glass_style: CollapsedGlassStyle::Glass,
            compact_collapsed_pill: true,
            floating_offset_x: Some(140.0),
            floating_offset_y: Some(36.0),
            ..AppSettings::default()
        };
        let encoded = serde_json::to_string(&customized).expect("encode customized");
        let roundtrip: AppSettings = serde_json::from_str(&encoded).expect("decode customized");
        assert_eq!(roundtrip.collapsed_glass_style, CollapsedGlassStyle::Glass);
        assert!(roundtrip.compact_collapsed_pill);
        assert_eq!(roundtrip.floating_offset_x, Some(140.0));
        assert_eq!(roundtrip.floating_offset_y, Some(36.0));
    }

    #[test]
    fn glass_theme_serde_roundtrip_and_default() {
        assert_eq!(GlassTheme::default(), GlassTheme::Obsidian);
        assert_eq!(AppSettings::default().glass_theme, GlassTheme::Obsidian);

        let cases = [
            (GlassTheme::Obsidian, "\"obsidian\""),
            (GlassTheme::Frosted, "\"frosted\""),
            (GlassTheme::Light, "\"light\""),
            (GlassTheme::PureBlack, "\"pure_black\""),
            (GlassTheme::Clear, "\"clear\""),
        ];

        for (variant, expected_json) in cases {
            let encoded = serde_json::to_string(&variant).expect("encode GlassTheme");
            assert_eq!(encoded, expected_json);
            let decoded: GlassTheme = serde_json::from_str(&encoded).expect("decode GlassTheme");
            assert_eq!(decoded, variant);
        }
    }
}
