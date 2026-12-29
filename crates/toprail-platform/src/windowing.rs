use std::ffi::c_void;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use toprail_core::{ActiveRect, GlassTheme, PlacementMode};

use crate::{PlatformError, WindowingCapability};

/// Callback fired when the OS cursor enters or leaves the interactive Dynamic Island rect.
pub type HoverCallback = Arc<dyn Fn(bool) + Send + Sync + 'static>;

/// Callback fired when the host monitor geometry, scale factor, or active display changes.
pub type MonitorChangedCallback = Arc<dyn Fn(MonitorMetrics) + Send + Sync + 'static>;

/// Windowing fallback strategy reported when top-anchored overlay positioning is restricted
/// by the host desktop environment (most notably GNOME Shell / Mutter on Wayland).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FallbackMode {
    #[default]
    None,
    TrayPopover,
}

/// Platform-native window handle passed from `toprail-tauri` into `toprail-platform`.
#[derive(Debug, Clone, Copy)]
pub enum NativeWindowHandle {
    MacOsNsWindow(*mut c_void),
    WindowsHwnd(isize),
    LinuxGtkWindow(*mut c_void),
    LinuxX11Window(u32),
}

// Raw OS window handles are only dereferenced on the appropriate OS thread inside platform backends.
unsafe impl Send for NativeWindowHandle {}
unsafe impl Sync for NativeWindowHandle {}

/// Geometry & hardware-notch metadata for the monitor hosting the Toprail HUD.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct MonitorMetrics {
    pub id: String,
    pub origin_x: f64,
    pub origin_y: f64,
    pub width_logical: f64,
    pub height_logical: f64,
    pub scale_factor: f64,
    pub has_hardware_notch: bool,
    pub top_safe_inset: f64,
    #[serde(default)]
    pub notch_width_logical: f64,
    #[serde(default)]
    pub notch_height_logical: f64,
}

/// Fallback logical notch width (pt) when macOS reports `safeAreaInsets.top > 0`
/// but both auxiliary top areas are zero.
pub const DEFAULT_MACOS_NOTCH_WIDTH_LOGICAL: f64 = 184.0;

/// Computes the physical MacBook notch logical `(width, height)` from `NSScreen` safe area
/// top inset and `auxiliaryTopLeftArea` / `auxiliaryTopRightArea` bounds.
///
/// Returns `(0.0, 0.0)` when `top_safe_inset <= 0.0` (non-notched display).
pub fn compute_macos_notch_geometry(
    top_safe_inset: f64,
    aux_left_x: f64,
    aux_left_width: f64,
    aux_right_x: f64,
    aux_right_width: f64,
) -> (f64, f64) {
    if top_safe_inset <= 0.0 {
        return (0.0, 0.0);
    }
    let width = if aux_left_width > 0.0 && aux_right_width > 0.0 {
        let gap = (aux_right_x - (aux_left_x + aux_left_width)).max(0.0);
        if gap > 0.0 {
            gap
        } else {
            DEFAULT_MACOS_NOTCH_WIDTH_LOGICAL
        }
    } else {
        DEFAULT_MACOS_NOTCH_WIDTH_LOGICAL
    };
    (width, top_safe_inset)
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
            width: 1720.0,
            height: 380.0,
            overshoot_margin_x: 24.0,
            overshoot_margin_bottom: 16.0,
        }
    }
}

impl HudEnvelope {
    /// Zero top gap in `FlushTop` mode so the HUD sits truly flush at `screen.frame.maxY`
    /// (both collapsed and expanded) with all 4 corners cleanly inward-rounded.
    pub const FLUSH_TOP_GAP: f64 = 0.0;
    /// Default floating top gap when no OS top menu bar / safe inset is present (e.g. Windows/Linux).
    pub const FLOATING_TOP_GAP: f64 = 4.0;

    /// Default vertical distance from the physical top of `monitor` to the top of the floating
    /// capsule: aligns the capsule's top edge flush with regular maximized app windows (directly
    /// below the macOS menu bar / OS top bar when present, or `FLOATING_TOP_GAP` otherwise).
    pub fn default_floating_top_gap(monitor: &MonitorMetrics) -> f64 {
        if monitor.top_safe_inset > 0.0 {
            monitor.top_safe_inset
        } else {
            Self::FLOATING_TOP_GAP
        }
    }

    pub fn total_width(&self) -> f64 {
        self.width + self.overshoot_margin_x * 2.0
    }

    pub fn total_height(&self) -> f64 {
        self.height + self.overshoot_margin_bottom
    }

    /// Clamps an optional user-dragged floating offset `(dx, dy)` (logical points, `+x` right,
    /// `+y` down from the default floating top-center anchor) so the collapsed capsule stays
    /// strictly inside `monitor`'s visible bounds.
    pub fn clamp_floating_offset(
        monitor: &MonitorMetrics,
        offset: Option<(f64, f64)>,
    ) -> (f64, f64) {
        let Some((dx, dy)) = offset else {
            return (0.0, 0.0);
        };
        if !dx.is_finite() || !dy.is_finite() {
            return (0.0, 0.0);
        }
        // Keep the stretched capsule plus an 8pt margin inside the active monitor.
        // Matches MAX_READABLE_WIDTH in islandMotion.ts for longer locales.
        const STRETCHED_HALF_WIDTH: f64 = 376.0 / 2.0;
        let base_gap = Self::default_floating_top_gap(monitor);
        let max_dx = (monitor.width_logical / 2.0 - STRETCHED_HALF_WIDTH - 8.0).max(0.0);
        let min_dy = -base_gap;
        let max_dy = (monitor.height_logical - base_gap - 44.0).max(0.0);
        (dx.clamp(-max_dx, max_dx), dy.clamp(min_dy, max_dy))
    }

    /// Computes top-left screen coordinates `(x, y)` in a top-origin coordinate system
    /// (Windows / X11 / Wayland logical coordinates).
    pub fn compute_top_origin_position(
        &self,
        monitor: &MonitorMetrics,
        placement: PlacementMode,
    ) -> (f64, f64) {
        self.compute_top_origin_position_with_offset(monitor, placement, None)
    }

    /// Computes top-left screen coordinates `(x, y)` in a top-origin coordinate system, applying
    /// an optional clamped floating offset when `placement == PlacementMode::FloatingTop`.
    pub fn compute_top_origin_position_with_offset(
        &self,
        monitor: &MonitorMetrics,
        placement: PlacementMode,
        floating_offset: Option<(f64, f64)>,
    ) -> (f64, f64) {
        let win_w = self.total_width().min(monitor.width_logical);
        let (dx, dy) = match placement {
            PlacementMode::FlushTop => (0.0, 0.0),
            PlacementMode::FloatingTop => Self::clamp_floating_offset(monitor, floating_offset),
        };
        let x = monitor.origin_x + (monitor.width_logical - win_w) / 2.0 + dx;
        let top_gap = match placement {
            PlacementMode::FlushTop => Self::FLUSH_TOP_GAP,
            PlacementMode::FloatingTop => Self::default_floating_top_gap(monitor),
        };
        let y = monitor.origin_y + top_gap + dy;
        (x.round(), y.round())
    }

    /// Computes bottom-left screen origin `(x, y)` in macOS AppKit coordinates
    /// (where `origin_y` is bottom and `origin_y + height_logical` is the top edge).
    pub fn compute_macos_origin(
        &self,
        monitor: &MonitorMetrics,
        placement: PlacementMode,
    ) -> (f64, f64) {
        let (x, y, _, _) = self.compute_macos_frame(monitor, placement);
        (x, y)
    }

    /// Computes full macOS AppKit frame `(x, y, width, height)` clamped to `monitor.width_logical`
    /// and centered properly even when external displays have negative `origin_x` or non-zero `origin_y`.
    pub fn compute_macos_frame(
        &self,
        monitor: &MonitorMetrics,
        placement: PlacementMode,
    ) -> (f64, f64, f64, f64) {
        self.compute_macos_frame_with_offset(monitor, placement, None)
    }

    /// Computes full macOS AppKit frame `(x, y, width, height)` with an optional clamped floating
    /// offset (`+dx` right, `+dy` downward in logical screen points) when in `FloatingTop` mode.
    pub fn compute_macos_frame_with_offset(
        &self,
        monitor: &MonitorMetrics,
        placement: PlacementMode,
        floating_offset: Option<(f64, f64)>,
    ) -> (f64, f64, f64, f64) {
        let win_w = self.total_width().min(monitor.width_logical).max(260.0);
        let win_h = self.total_height().min(monitor.height_logical).max(120.0);
        let (dx, dy) = match placement {
            PlacementMode::FlushTop => (0.0, 0.0),
            PlacementMode::FloatingTop => Self::clamp_floating_offset(monitor, floating_offset),
        };
        let x = monitor.origin_x + (monitor.width_logical - win_w) / 2.0 + dx;
        let top_y = match placement {
            PlacementMode::FlushTop => {
                monitor.origin_y + monitor.height_logical - Self::FLUSH_TOP_GAP
            }
            PlacementMode::FloatingTop => {
                monitor.origin_y + monitor.height_logical
                    - Self::default_floating_top_gap(monitor)
                    - dy
            }
        };
        let y = top_y - win_h;
        (x.round(), y.round(), win_w.round(), win_h.round())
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
                x: 605.0,
                y: 0.0,
                width: 260.0,
                height: 34.0,
                wants_keyboard: false,
                expanded: false,
                corner_radius: 17.0,
                top_ear_radius: 0.0,
                square_top_corners: false,
                vibrancy_enabled: false,
                collapsed_theme: None,
            },
            cursor_inside: false,
        }
    }
}

/// Converts a top-left-relative DOM [`ActiveRect`] into an AppKit `contentView` subview frame
/// `(origin_x, origin_y, width, height)`, respecting whether `contentView.isFlipped()`.
pub fn active_rect_to_macos_view_frame(
    rect: &ActiveRect,
    content_height: f64,
    content_is_flipped: bool,
) -> (f64, f64, f64, f64) {
    let width = rect.width.max(0.0);
    let height = rect.height.max(0.0);
    let origin_y = if content_is_flipped {
        rect.y
    } else {
        (content_height - rect.y - height).max(0.0)
    };
    (rect.x, origin_y, width, height)
}

/// Evaluates whether a screen cursor `(cursor_x, cursor_y)` in top-origin logical coords
/// lies within `rect` relative to `(win_x, win_y)`.
pub fn hit_test_top_origin(
    cursor_x: f64,
    cursor_y: f64,
    win_x: f64,
    win_y: f64,
    rect: &ActiveRect,
) -> bool {
    let local_x = cursor_x - win_x;
    let local_y = cursor_y - win_y;
    rect.contains(local_x, local_y)
}

/// Evaluates whether a macOS AppKit cursor `(cursor_x, cursor_y)` (bottom-left screen origin)
/// lies within a top-left-relative `rect` inside a window frame `(frame_x, frame_y, frame_h)`.
pub fn hit_test_macos_bottom_origin(
    cursor_x: f64,
    cursor_y: f64,
    frame_x: f64,
    frame_y: f64,
    frame_h: f64,
    rect: &ActiveRect,
) -> bool {
    let local_x = cursor_x - frame_x;
    let window_top_y = frame_y + frame_h;
    let local_y_from_top = window_top_y - cursor_y;
    rect.contains(local_x, local_y_from_top)
}

/// Cross-platform contract implemented by each OS window controller backend.
pub trait PlatformWindowOps: Send + Sync {
    fn capability(&self) -> WindowingCapability;

    fn fallback_mode(&self) -> FallbackMode;

    fn configure_hud_window(
        &self,
        handle: NativeWindowHandle,
        envelope: HudEnvelope,
        placement: PlacementMode,
    ) -> Result<MonitorMetrics, PlatformError>;

    fn update_active_rect(&self, rect: ActiveRect) -> Result<(), PlatformError>;

    fn set_keyboard_focus(&self, wants_keyboard: bool) -> Result<(), PlatformError>;

    fn set_placement(&self, placement: PlacementMode) -> Result<(), PlatformError>;

    fn set_floating_offset(&self, _offset: Option<(f64, f64)>) -> Result<(), PlatformError> {
        Ok(())
    }

    fn set_glass_theme(&self, _theme: GlassTheme) -> Result<(), PlatformError> {
        Ok(())
    }

    fn configure_overlay_window(
        &self,
        _handle: NativeWindowHandle,
        _theme: GlassTheme,
    ) -> Result<(), PlatformError> {
        Ok(())
    }

    fn activate_and_focus_window(&self, _handle: NativeWindowHandle) -> Result<(), PlatformError> {
        Ok(())
    }

    fn start_hover_tracking(&self, on_hover: HoverCallback) -> Result<(), PlatformError>;

    fn stop_hover_tracking(&self);

    fn set_monitor_changed_callback(&self, _cb: Option<MonitorChangedCallback>) {}

    fn reposition_hud_window(&self) -> Result<Option<MonitorMetrics>, PlatformError> {
        Ok(self.current_monitor_metrics())
    }

    fn current_monitor_metrics(&self) -> Option<MonitorMetrics>;
}

/// Unified OS-agnostic manager wrapping the active [`PlatformWindowOps`] backend.
pub struct ToprailWindowManager {
    backend: Box<dyn PlatformWindowOps>,
}

impl Default for ToprailWindowManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ToprailWindowManager {
    pub fn new() -> Self {
        #[cfg(target_os = "macos")]
        let backend: Box<dyn PlatformWindowOps> =
            Box::new(crate::macos::MacOsWindowController::new());

        #[cfg(target_os = "windows")]
        let backend: Box<dyn PlatformWindowOps> =
            Box::new(crate::windows::WindowsWindowController::new());

        #[cfg(target_os = "linux")]
        let backend: Box<dyn PlatformWindowOps> =
            Box::new(crate::linux::LinuxWindowController::new());

        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        let backend: Box<dyn PlatformWindowOps> = Box::new(NoopWindowController);

        Self { backend }
    }

    pub fn with_backend(backend: Box<dyn PlatformWindowOps>) -> Self {
        Self { backend }
    }

    pub fn capability(&self) -> WindowingCapability {
        self.backend.capability()
    }

    pub fn fallback_mode(&self) -> FallbackMode {
        self.backend.fallback_mode()
    }

    pub fn configure_hud_window(
        &self,
        handle: NativeWindowHandle,
        envelope: HudEnvelope,
        placement: PlacementMode,
    ) -> Result<MonitorMetrics, PlatformError> {
        self.backend
            .configure_hud_window(handle, envelope, placement)
    }

    pub fn update_active_rect(&self, rect: ActiveRect) -> Result<(), PlatformError> {
        self.backend.update_active_rect(rect)
    }

    pub fn set_keyboard_focus(&self, wants_keyboard: bool) -> Result<(), PlatformError> {
        self.backend.set_keyboard_focus(wants_keyboard)
    }

    pub fn set_placement(&self, placement: PlacementMode) -> Result<(), PlatformError> {
        self.backend.set_placement(placement)
    }

    pub fn set_floating_offset(&self, offset: Option<(f64, f64)>) -> Result<(), PlatformError> {
        self.backend.set_floating_offset(offset)
    }

    pub fn set_glass_theme(&self, theme: GlassTheme) -> Result<(), PlatformError> {
        self.backend.set_glass_theme(theme)
    }

    pub fn configure_overlay_window(
        &self,
        handle: NativeWindowHandle,
        theme: GlassTheme,
    ) -> Result<(), PlatformError> {
        self.backend.configure_overlay_window(handle, theme)
    }

    pub fn activate_and_focus_window(
        &self,
        handle: NativeWindowHandle,
    ) -> Result<(), PlatformError> {
        self.backend.activate_and_focus_window(handle)
    }

    pub fn start_hover_tracking(&self, on_hover: HoverCallback) -> Result<(), PlatformError> {
        self.backend.start_hover_tracking(on_hover)
    }

    pub fn stop_hover_tracking(&self) {
        self.backend.stop_hover_tracking();
    }

    pub fn set_monitor_changed_callback(&self, cb: Option<MonitorChangedCallback>) {
        self.backend.set_monitor_changed_callback(cb);
    }

    pub fn reposition_hud_window(&self) -> Result<Option<MonitorMetrics>, PlatformError> {
        self.backend.reposition_hud_window()
    }

    pub fn current_monitor_metrics(&self) -> Option<MonitorMetrics> {
        self.backend.current_monitor_metrics()
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
struct NoopWindowController;

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
impl PlatformWindowOps for NoopWindowController {
    fn capability(&self) -> WindowingCapability {
        WindowingCapability::TrayPopoverFallback
    }

    fn fallback_mode(&self) -> FallbackMode {
        FallbackMode::TrayPopover
    }

    fn configure_hud_window(
        &self,
        _handle: NativeWindowHandle,
        _envelope: HudEnvelope,
        _placement: PlacementMode,
    ) -> Result<MonitorMetrics, PlatformError> {
        Err(PlatformError::Unsupported)
    }

    fn update_active_rect(&self, _rect: ActiveRect) -> Result<(), PlatformError> {
        Ok(())
    }

    fn set_keyboard_focus(&self, _wants_keyboard: bool) -> Result<(), PlatformError> {
        Ok(())
    }

    fn set_placement(&self, _placement: PlacementMode) -> Result<(), PlatformError> {
        Ok(())
    }

    fn start_hover_tracking(&self, _on_hover: HoverCallback) -> Result<(), PlatformError> {
        Ok(())
    }

    fn stop_hover_tracking(&self) {}

    fn current_monitor_metrics(&self) -> Option<MonitorMetrics> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_monitor() -> MonitorMetrics {
        MonitorMetrics {
            id: "display-1".into(),
            origin_x: 0.0,
            origin_y: 0.0,
            width_logical: 1512.0,
            height_logical: 982.0,
            scale_factor: 2.0,
            has_hardware_notch: true,
            top_safe_inset: 38.0,
            notch_width_logical: 184.0,
            notch_height_logical: 38.0,
        }
    }

    #[test]
    fn envelope_flush_and_floating_positions_top_origin() {
        let env = HudEnvelope::default();
        let mon = sample_monitor();
        assert_eq!(HudEnvelope::FLUSH_TOP_GAP, 0.0);
        // total_width = 1720 + 48 = 1768; clamped to 1512 monitor => win_w = 1512, x = 0
        assert_eq!(
            env.compute_top_origin_position(&mon, PlacementMode::FlushTop),
            (0.0, 0.0)
        );
        assert_eq!(
            env.compute_top_origin_position(&mon, PlacementMode::FloatingTop),
            (0.0, mon.top_safe_inset)
        );
        let mut flat_mon = mon;
        flat_mon.top_safe_inset = 0.0;
        assert_eq!(
            env.compute_top_origin_position(&flat_mon, PlacementMode::FloatingTop),
            (0.0, HudEnvelope::FLOATING_TOP_GAP)
        );
    }

    #[test]
    fn envelope_flush_and_floating_positions_macos() {
        let env = HudEnvelope::default();
        let mon = sample_monitor();
        // total_height = 380 + 16 = 396;
        // FlushTop sits truly flush at screen.maxY (0pt gap) => y = 982 - 0 - 396 = 586
        // FloatingTop aligns flush with regular app window top (top_safe_inset = 38pt) => y = 982 - 38 - 396 = 548
        assert_eq!(
            env.compute_macos_origin(&mon, PlacementMode::FlushTop),
            (0.0, 586.0)
        );
        assert_eq!(
            env.compute_macos_origin(&mon, PlacementMode::FloatingTop),
            (0.0, 548.0)
        );
    }

    #[test]
    fn hit_test_top_origin_checks_exact_island_bounds() {
        let rect = ActiveRect {
            x: 374.0,
            y: 0.0,
            width: 260.0,
            height: 38.0,
            wants_keyboard: false,
            expanded: false,
            corner_radius: 21.0,
            top_ear_radius: 10.0,
            square_top_corners: true,
            vibrancy_enabled: false,
            collapsed_theme: None,
        };
        assert!(hit_test_top_origin(252.0 + 400.0, 20.0, 252.0, 0.0, &rect));
        assert!(!hit_test_top_origin(252.0 + 400.0, 60.0, 252.0, 0.0, &rect));
        assert!(!hit_test_top_origin(252.0 + 100.0, 20.0, 252.0, 0.0, &rect));
    }

    #[test]
    fn hit_test_macos_bottom_origin_converts_y_axis() {
        let rect = ActiveRect {
            x: 374.0,
            y: 0.0,
            width: 260.0,
            height: 38.0,
            wants_keyboard: false,
            expanded: false,
            corner_radius: 21.0,
            top_ear_radius: 10.0,
            square_top_corners: true,
            vibrancy_enabled: false,
            collapsed_theme: None,
        };
        // Window frame bottom y = 586, height = 396 => top y = 982.
        // Cursor at y = 965 is 17px below top => inside [0..38].
        assert!(hit_test_macos_bottom_origin(
            252.0 + 450.0,
            965.0,
            252.0,
            586.0,
            396.0,
            &rect
        ));
        // Cursor at y = 920 is 62px below top => outside collapsed 38px pill.
        assert!(!hit_test_macos_bottom_origin(
            252.0 + 450.0,
            920.0,
            252.0,
            586.0,
            396.0,
            &rect
        ));
    }

    #[test]
    fn active_rect_converts_to_macos_view_frame_both_orientations() {
        let rect = ActiveRect {
            x: 36.0,
            y: 0.0,
            width: 936.0,
            height: 234.0,
            wants_keyboard: false,
            expanded: true,
            corner_radius: 34.0,
            top_ear_radius: 12.0,
            square_top_corners: true,
            vibrancy_enabled: true,
            collapsed_theme: None,
        };
        // Standard AppKit bottom-left origin: y = 396 - 0 - 234 = 162
        assert_eq!(
            active_rect_to_macos_view_frame(&rect, 396.0, false),
            (36.0, 162.0, 936.0, 234.0)
        );
        // Flipped top-left origin: y = 0
        assert_eq!(
            active_rect_to_macos_view_frame(&rect, 396.0, true),
            (36.0, 0.0, 936.0, 234.0)
        );
    }

    #[test]
    fn envelope_macos_handles_negative_origin_and_narrow_screen_shrink() {
        let env = HudEnvelope::default();
        // External monitor positioned to the LEFT and ABOVE primary display.
        let left_external = MonitorMetrics {
            id: "external-left".into(),
            origin_x: -1920.0,
            origin_y: 200.0,
            width_logical: 1920.0,
            height_logical: 1080.0,
            scale_factor: 2.0,
            has_hardware_notch: false,
            top_safe_inset: 0.0,
            notch_width_logical: 0.0,
            notch_height_logical: 0.0,
        };
        // win_w = 1768, x = -1920 + (1920 - 1768)/2 = -1844
        // top_y (FlushTop) = 200 + 1080 = 1280, y = 1280 - 396 = 884
        assert_eq!(
            env.compute_macos_frame(&left_external, PlacementMode::FlushTop),
            (-1844.0, 884.0, 1768.0, 396.0)
        );

        // Scaled / narrow display (1024px wide < 1768px envelope): width clamps to 1024, x = origin_x.
        let narrow = MonitorMetrics {
            id: "narrow-scaled".into(),
            origin_x: -1024.0,
            origin_y: -768.0,
            width_logical: 1024.0,
            height_logical: 768.0,
            scale_factor: 2.0,
            has_hardware_notch: false,
            top_safe_inset: 0.0,
            notch_width_logical: 0.0,
            notch_height_logical: 0.0,
        };
        assert_eq!(
            env.compute_macos_frame(&narrow, PlacementMode::FloatingTop),
            (-1024.0, -400.0, 1024.0, 396.0)
        );
    }

    #[test]
    fn envelope_macos_spans_1470_laptop_and_centers_on_wide_displays() {
        let env = HudEnvelope::default();
        assert_eq!(env.total_width(), 1768.0);

        let macbook_1470 = MonitorMetrics {
            id: "macbook-1470".into(),
            origin_x: 0.0,
            origin_y: 0.0,
            width_logical: 1470.0,
            height_logical: 956.0,
            scale_factor: 2.0,
            has_hardware_notch: true,
            top_safe_inset: 37.0,
            notch_width_logical: 180.0,
            notch_height_logical: 37.0,
        };
        // Clamps cleanly to full 1470pt logical screen width so 8 full-size cards fit with zero scaling.
        // top_y (FlushTop) = 956, y = 956 - 396 = 560
        assert_eq!(
            env.compute_macos_frame(&macbook_1470, PlacementMode::FlushTop),
            (0.0, 560.0, 1470.0, 396.0)
        );

        let wide_2560 = MonitorMetrics {
            id: "wide-2560".into(),
            origin_x: 0.0,
            origin_y: 0.0,
            width_logical: 2560.0,
            height_logical: 1440.0,
            scale_factor: 2.0,
            has_hardware_notch: false,
            top_safe_inset: 0.0,
            notch_width_logical: 0.0,
            notch_height_logical: 0.0,
        };
        // Centers full 1768pt envelope: x = (2560 - 1768) / 2 = 396.
        // top_y (FlushTop) = 1440, y = 1440 - 396 = 1044
        assert_eq!(
            env.compute_macos_frame(&wide_2560, PlacementMode::FlushTop),
            (396.0, 1044.0, 1768.0, 396.0)
        );
    }

    #[test]
    fn macos_notch_geometry_adapts_across_scaled_resolutions_and_external_displays() {
        // More Space (1800x1169): narrower logical notch (~162pt), shorter inset (~32pt)
        let (w_more, h_more) = compute_macos_notch_geometry(32.0, 0.0, 819.0, 981.0, 819.0);
        assert_eq!((w_more, h_more), (162.0, 32.0));

        // Default (1512x982): standard logical notch (~184pt), inset (~38pt)
        let (w_def, h_def) = compute_macos_notch_geometry(38.0, 0.0, 664.0, 848.0, 664.0);
        assert_eq!((w_def, h_def), (184.0, 38.0));

        // Larger Text (1147x745): wider logical notch (~221pt), taller inset (~44pt)
        let (w_large, h_large) = compute_macos_notch_geometry(44.0, 0.0, 463.0, 684.0, 463.0);
        assert_eq!((w_large, h_large), (221.0, 44.0));

        // Fallback when auxiliary areas report zero while safeAreaInsets.top > 0
        let (w_fallback, h_fallback) = compute_macos_notch_geometry(37.0, 0.0, 0.0, 0.0, 0.0);
        assert_eq!(
            (w_fallback, h_fallback),
            (DEFAULT_MACOS_NOTCH_WIDTH_LOGICAL, 37.0)
        );

        // External non-notched display: strictly (0.0, 0.0)
        let (w_ext, h_ext) = compute_macos_notch_geometry(0.0, 0.0, 0.0, 0.0, 0.0);
        assert_eq!((w_ext, h_ext), (0.0, 0.0));
    }

    #[test]
    fn floating_offset_clamps_inside_monitor_and_ignores_flush_mode() {
        let env = HudEnvelope::default();
        let mon = sample_monitor(); // 1512 x 982

        // FlushTop ignores floating offset completely.
        assert_eq!(
            env.compute_macos_frame_with_offset(
                &mon,
                PlacementMode::FlushTop,
                Some((200.0, 120.0))
            ),
            env.compute_macos_frame(&mon, PlacementMode::FlushTop)
        );
        assert_eq!(
            env.compute_top_origin_position_with_offset(
                &mon,
                PlacementMode::FlushTop,
                Some((200.0, 120.0))
            ),
            env.compute_top_origin_position(&mon, PlacementMode::FlushTop)
        );

        // FloatingTop applies moderate offset cleanly (+dx right, +dy down).
        let (base_x, base_y, _, _) = env.compute_macos_frame(&mon, PlacementMode::FloatingTop);
        let (off_x, off_y, _, _) = env.compute_macos_frame_with_offset(
            &mon,
            PlacementMode::FloatingTop,
            Some((120.0, 50.0)),
        );
        assert_eq!(off_x, base_x + 120.0);
        assert_eq!(off_y, base_y - 50.0); // AppKit Y increases upward

        let (top_x, top_y) = env.compute_top_origin_position_with_offset(
            &mon,
            PlacementMode::FloatingTop,
            Some((120.0, 50.0)),
        );
        let base_gap = HudEnvelope::default_floating_top_gap(&mon);
        assert_eq!(top_x, 120.0);
        assert_eq!(top_y, base_gap + 50.0);

        // Extreme offsets are strictly clamped inside the monitor's visible area.
        let (clamped_dx, clamped_dy) =
            HudEnvelope::clamp_floating_offset(&mon, Some((9999.0, 9999.0)));
        assert_eq!(clamped_dx, 1512.0 / 2.0 - 196.0);
        assert_eq!(clamped_dy, 982.0 - base_gap - 44.0);

        let (neg_dx, neg_dy) = HudEnvelope::clamp_floating_offset(&mon, Some((-9999.0, -9999.0)));
        assert_eq!(neg_dx, -(1512.0 / 2.0 - 196.0));
        assert_eq!(neg_dy, -base_gap);
    }
}
