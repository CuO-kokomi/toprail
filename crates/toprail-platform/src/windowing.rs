use serde::{Deserialize, Serialize};
use toprail_core::ActiveRect;

/// Geometry & hardware-notch metadata for the monitor hosting the Toprail HUD.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct MonitorMetrics {
    pub id: String,
    pub width_logical: f64,
    pub height_logical: f64,
    pub scale_factor: f64,
    pub has_hardware_notch: bool,
    pub top_safe_inset: f64,
}

/// Default max-envelope dimensions (logical pixels) for the transparent HUD window.
/// All collapse/expand spring morphs run inside this fixed envelope to avoid OS `setFrame` flicker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudEnvelope {
    pub width: f64,
    pub height: f64,
    pub overshoot_margin_x: f64,
    pub overshoot_margin_bottom: f64,
}

impl Default for HudEnvelope {
    fn default() -> Self {
        Self {
            width: 960.0,
            height: 380.0,
            overshoot_margin_x: 24.0,
            overshoot_margin_bottom: 16.0,
        }
    }
}

/// Shared hit-testing state updated by the frontend whenever the visible island rect changes.
#[derive(Debug, Clone, Copy)]
pub struct InteractiveRegionState {
    pub rect: ActiveRect,
    pub cursor_inside: bool,
}

impl Default for InteractiveRegionState {
    fn default() -> Self {
        Self {
            rect: ActiveRect {
                x: 350.0,
                y: 0.0,
                width: 260.0,
                height: 38.0,
                wants_keyboard: false,
                expanded: false,
            },
            cursor_inside: false,
        }
    }
}
