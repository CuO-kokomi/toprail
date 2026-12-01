//! macOS platform integration:
//! - Borderless non-activating `NSPanel` subclass (`ToprailHudPanel`) at `NSStatusWindowLevel`
//! - Joins all Spaces + full-screen auxiliary + stationary + `Accessory` activation policy
//! - Hardware notch detection via `NSScreen::safeAreaInsets().top > 0`
//! - Dynamic `wants_keyboard` key-window gating without activating the app
//! - Native global + local `NSEvent::MouseMoved` click-through hit-testing (ZERO Accessibility!)
//! - `NSPasteboard` concealed/transient type inspection BEFORE reading clipboard strings
//! - `sysctl` PPID/TTY inspection + GUI app activation (with opt-in AppleScript tab-by-TTY)

use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{sel, ClassType, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSColor, NSEvent,
    NSEventMask, NSPanel, NSPasteboard, NSRunningApplication, NSScreen, NSStatusWindowLevel,
    NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSPoint;
use toprail_core::{ActiveRect, BuiltinAppRole, PlacementMode, SpawnSpec};

use crate::clipboard_guard::{classify_macos_pasteboard_types, ClipboardInspection};
use crate::terminal::TerminalFocusOptions;
use crate::windowing::{
    hit_test_macos_bottom_origin, FallbackMode, HoverCallback, HudEnvelope, InteractiveRegionState,
    MonitorMetrics, NativeWindowHandle, PlatformWindowOps,
};
use crate::{PlatformError, WindowingCapability};

/// Global atomic controlling whether `ToprailHudPanel::canBecomeKeyWindow` returns `YES`.
/// Kept `false` during normal clicks so approving a tool never steals IDE/Terminal focus.
static ALLOWS_KEY_FOCUS: AtomicBool = AtomicBool::new(false);

extern "C-unwind" fn panel_can_become_key(_this: &AnyObject, _cmd: Sel) -> Bool {
    Bool::new(ALLOWS_KEY_FOCUS.load(Ordering::SeqCst))
}

extern "C-unwind" fn panel_can_become_main(_this: &AnyObject, _cmd: Sel) -> Bool {
    Bool::NO
}

/// Registers (once) a lightweight `NSPanel` subclass `ToprailHudPanel` whose key-window
/// eligibility is gated dynamically by `ALLOWS_KEY_FOCUS`.
fn hud_panel_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        let name = CString::new("ToprailHudPanel").expect("static CString");
        if let Some(existing) = AnyClass::get(name.as_c_str()) {
            return existing;
        }
        let superclass = NSPanel::class();
        let mut builder =
            ClassBuilder::new(name.as_c_str(), superclass).expect("register ToprailHudPanel");
        unsafe {
            builder.add_method(
                sel!(canBecomeKeyWindow),
                panel_can_become_key as extern "C-unwind" fn(_, _) -> _,
            );
            builder.add_method(
                sel!(canBecomeMainWindow),
                panel_can_become_main as extern "C-unwind" fn(_, _) -> _,
            );
        }
        builder.register()
    })
}

struct MonitorHandle(usize);
unsafe impl Send for MonitorHandle {}
unsafe impl Sync for MonitorHandle {}

#[derive(Default)]
struct MacOsWindowInner {
    /// Raw `NSWindow*` stored as `usize` (only dereferenced on the main thread).
    window_ptr: Option<usize>,
    envelope: HudEnvelope,
    placement: PlacementMode,
    region: InteractiveRegionState,
    last_monitor: Option<MonitorMetrics>,
    hover_cb: Option<HoverCallback>,
    global_monitor: Option<MonitorHandle>,
    local_monitor: Option<MonitorHandle>,
}

/// macOS `NSPanel` Dynamic Island controller implementing [`PlatformWindowOps`].
pub struct MacOsWindowController {
    inner: Arc<Mutex<MacOsWindowInner>>,
}

impl Default for MacOsWindowController {
    fn default() -> Self {
        Self::new()
    }
}

impl MacOsWindowController {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(MacOsWindowInner::default())),
        }
    }

    fn resolve_target_screen(mtm: MainThreadMarker) -> Option<Retained<NSScreen>> {
        let screens = NSScreen::screens(mtm);
        let mouse: NSPoint = NSEvent::mouseLocation();
        for screen in screens.iter() {
            let f = screen.frame();
            if mouse.x >= f.origin.x
                && mouse.x <= f.origin.x + f.size.width
                && mouse.y >= f.origin.y
                && mouse.y <= f.origin.y + f.size.height
            {
                return Some(screen);
            }
        }
        NSScreen::mainScreen(mtm).or_else(|| screens.firstObject())
    }

    fn screen_to_metrics(screen: &NSScreen, index: usize) -> MonitorMetrics {
        let frame = screen.frame();
        let insets = screen.safeAreaInsets();
        let name = screen.localizedName().to_string();
        let id = if name.is_empty() {
            format!("macos-display-{index}")
        } else {
            name
        };
        MonitorMetrics {
            id,
            origin_x: frame.origin.x,
            origin_y: frame.origin.y,
            width_logical: frame.size.width,
            height_logical: frame.size.height,
            scale_factor: screen.backingScaleFactor(),
            has_hardware_notch: insets.top > 0.0,
            top_safe_inset: insets.top,
        }
    }

    fn apply_mouse_hit_test(inner_arc: &Arc<Mutex<MacOsWindowInner>>) {
        let (window_ptr, rect, prev_inside, hover_cb) = {
            let Ok(guard) = inner_arc.lock() else {
                return;
            };
            let Some(ptr) = guard.window_ptr else {
                return;
            };
            (
                ptr,
                guard.region.rect,
                guard.region.cursor_inside,
                guard.hover_cb.clone(),
            )
        };

        let Some(_mtm) = MainThreadMarker::new() else {
            return;
        };

        let window: &NSWindow = unsafe { &*(window_ptr as *const NSWindow) };
        let frame = window.frame();
        let mouse = NSEvent::mouseLocation();
        let inside = hit_test_macos_bottom_origin(
            mouse.x,
            mouse.y,
            frame.origin.x,
            frame.origin.y,
            frame.size.height,
            &rect,
        );

        window.setIgnoresMouseEvents(!inside);

        if inside != prev_inside {
            if let Ok(mut guard) = inner_arc.lock() {
                guard.region.cursor_inside = inside;
            }
            if let Some(cb) = hover_cb {
                cb(inside);
            }
        }
    }

    fn position_window_on_screen(
        window: &NSWindow,
        envelope: HudEnvelope,
        placement: PlacementMode,
        mtm: MainThreadMarker,
    ) -> Result<MonitorMetrics, PlatformError> {
        let screen = Self::resolve_target_screen(mtm).ok_or_else(|| PlatformError::Failed {
            detail: "no_macos_screen_available".into(),
        })?;
        let metrics = Self::screen_to_metrics(&screen, 0);
        let (x, y) = envelope.compute_macos_origin(&metrics, placement);
        let width = envelope.total_width().min(metrics.width_logical);
        let height = envelope.total_height();
        let rect = CGRect::new(CGPoint::new(x, y), CGSize::new(width, height));
        window.setFrame_display(rect, true);
        Ok(metrics)
    }
}

impl Drop for MacOsWindowController {
    fn drop(&mut self) {
        self.stop_hover_tracking();
    }
}

impl PlatformWindowOps for MacOsWindowController {
    fn capability(&self) -> WindowingCapability {
        WindowingCapability::MacOsNsPanel
    }

    fn fallback_mode(&self) -> FallbackMode {
        FallbackMode::None
    }

    fn configure_hud_window(
        &self,
        handle: NativeWindowHandle,
        envelope: HudEnvelope,
        placement: PlacementMode,
    ) -> Result<MonitorMetrics, PlatformError> {
        let mtm = MainThreadMarker::new().ok_or(PlatformError::MainThreadRequired)?;
        let raw_ptr = match handle {
            NativeWindowHandle::MacOsNsWindow(ptr) if !ptr.is_null() => ptr,
            _ => {
                return Err(PlatformError::InvalidArgument {
                    detail: "expected_non_null_macos_ns_window".into(),
                });
            }
        };

        // Run app as an accessory (tray-only, no Dock icon, no app-activation stealing).
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

        // Convert the Tauri NSWindow into our ToprailHudPanel subclass of NSPanel.
        unsafe {
            let panel_cls = hud_panel_class();
            objc2::ffi::object_setClass(raw_ptr.cast(), (panel_cls as *const AnyClass).cast());
        }

        let panel: &NSPanel = unsafe { &*(raw_ptr as *const NSPanel) };
        let window: &NSWindow = panel;

        ALLOWS_KEY_FOCUS.store(false, Ordering::SeqCst);
        window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
        window.setLevel(NSStatusWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
        panel.setFloatingPanel(true);
        window.setHidesOnDeactivate(false);
        window.setOpaque(false);
        window.setHasShadow(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setIgnoresMouseEvents(false);

        let metrics = Self::position_window_on_screen(window, envelope, placement, mtm)?;
        window.orderFrontRegardless();

        if let Ok(mut guard) = self.inner.lock() {
            guard.window_ptr = Some(raw_ptr as usize);
            guard.envelope = envelope;
            guard.placement = placement;
            guard.last_monitor = Some(metrics.clone());
        }

        Self::apply_mouse_hit_test(&self.inner);
        Ok(metrics)
    }

    fn update_active_rect(&self, rect: ActiveRect) -> Result<(), PlatformError> {
        let wants_keyboard = rect.wants_keyboard;
        if let Ok(mut guard) = self.inner.lock() {
            guard.region.rect = rect;
        }
        Self::apply_mouse_hit_test(&self.inner);
        self.set_keyboard_focus(wants_keyboard)
    }

    fn set_keyboard_focus(&self, wants_keyboard: bool) -> Result<(), PlatformError> {
        let prev = ALLOWS_KEY_FOCUS.swap(wants_keyboard, Ordering::SeqCst);
        let Some(_mtm) = MainThreadMarker::new() else {
            return Ok(());
        };
        let window_ptr = self.inner.lock().ok().and_then(|g| g.window_ptr);
        let Some(ptr) = window_ptr else {
            return Ok(());
        };
        let window: &NSWindow = unsafe { &*(ptr as *const NSWindow) };

        if wants_keyboard {
            if !window.isKeyWindow() {
                window.makeKeyWindow();
            }
        } else if prev || window.isKeyWindow() {
            let _ = window.makeFirstResponder(None);
            // Return keyboard focus cleanly to the user's prior frontmost application.
            let workspace = NSWorkspace::sharedWorkspace();
            if let Some(front) = workspace.frontmostApplication() {
                let current_pid = std::process::id() as i32;
                if front.processIdentifier() != current_pid {
                    #[allow(deprecated)]
                    let _ = front.activateWithOptions(NSApplicationActivationOptions::empty());
                }
            }
        }
        Ok(())
    }

    fn set_placement(&self, placement: PlacementMode) -> Result<(), PlatformError> {
        let mtm = MainThreadMarker::new().ok_or(PlatformError::MainThreadRequired)?;
        let (window_ptr, envelope) = {
            let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            guard.placement = placement;
            (guard.window_ptr, guard.envelope)
        };
        if let Some(ptr) = window_ptr {
            let window: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
            let metrics = Self::position_window_on_screen(window, envelope, placement, mtm)?;
            if let Ok(mut guard) = self.inner.lock() {
                guard.last_monitor = Some(metrics);
            }
            Self::apply_mouse_hit_test(&self.inner);
        }
        Ok(())
    }

    fn start_hover_tracking(&self, on_hover: HoverCallback) -> Result<(), PlatformError> {
        let _mtm = MainThreadMarker::new().ok_or(PlatformError::MainThreadRequired)?;
        self.stop_hover_tracking();

        let inner_global = Arc::clone(&self.inner);
        let global_block = RcBlock::new(move |_event: NonNull<NSEvent>| {
            Self::apply_mouse_hit_test(&inner_global);
        });
        let global_monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
            NSEventMask::MouseMoved,
            &global_block,
        );

        let inner_local = Arc::clone(&self.inner);
        let local_block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            Self::apply_mouse_hit_test(&inner_local);
            event.as_ptr()
        });
        let local_monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::MouseMoved,
                &local_block,
            )
        };

        if let Ok(mut guard) = self.inner.lock() {
            guard.hover_cb = Some(on_hover);
            guard.global_monitor =
                global_monitor.map(|m| MonitorHandle(Retained::into_raw(m) as usize));
            guard.local_monitor =
                local_monitor.map(|m| MonitorHandle(Retained::into_raw(m) as usize));
        }

        Self::apply_mouse_hit_test(&self.inner);
        Ok(())
    }

    fn stop_hover_tracking(&self) {
        let (global, local) = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.hover_cb = None;
            (guard.global_monitor.take(), guard.local_monitor.take())
        };
        for handle in [global, local].into_iter().flatten() {
            let ptr = handle.0 as *mut AnyObject;
            if !ptr.is_null() {
                unsafe {
                    if let Some(obj) = Retained::from_raw(ptr) {
                        NSEvent::removeMonitor(&obj);
                    }
                }
            }
        }
    }

    fn current_monitor_metrics(&self) -> Option<MonitorMetrics> {
        if let Some(mtm) = MainThreadMarker::new() {
            if let Some(screen) = Self::resolve_target_screen(mtm) {
                return Some(Self::screen_to_metrics(&screen, 0));
            }
        }
        self.inner.lock().ok().and_then(|g| g.last_monitor.clone())
    }
}

// ============================================================================
// Clipboard Concealment & Frontmost App Inspection (macOS)
// ============================================================================

/// Inspects `NSPasteboard::generalPasteboard().types()` BEFORE reading clipboard text,
/// honoring standard macOS password-manager concealment markers plus frontmost app identity.
pub fn inspect_pasteboard_concealment() -> ClipboardInspection {
    let pasteboard = NSPasteboard::generalPasteboard();
    let type_strings: Vec<String> = pasteboard
        .types()
        .map(|arr| arr.iter().map(|t| t.to_string()).collect())
        .unwrap_or_default();
    let refs: Vec<&str> = type_strings.iter().map(String::as_str).collect();
    let (is_concealed, is_transient, matched_marker) = classify_macos_pasteboard_types(&refs);

    let source_app = frontmost_app_name();

    ClipboardInspection {
        is_concealed,
        is_transient,
        source_app,
        matched_marker,
    }
}

/// Returns the frontmost macOS application's bundle identifier (falling back to localized name).
pub fn frontmost_app_name() -> Option<String> {
    let workspace = NSWorkspace::sharedWorkspace();
    let front = workspace.frontmostApplication()?;
    front
        .bundleIdentifier()
        .or_else(|| front.localizedName())
        .map(|s| s.to_string())
}

// ============================================================================
// Process Tree & Terminal Focusing (macOS)
// ============================================================================

/// Queries `(parent_pid, tty_path)` for `pid` using macOS `libproc` (`PROC_PIDTBSDINFO`).
pub fn query_process_parent_and_tty(pid: u32) -> Option<(u32, Option<String>)> {
    if pid == 0 {
        return None;
    }
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let written = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            (&mut info as *mut libc::proc_bsdinfo).cast::<c_void>(),
            size,
        )
    };
    if written <= 0 || (written as usize) < std::mem::size_of::<libc::proc_bsdinfo>() {
        return None;
    }

    let ppid_u32 = info.pbi_ppid;
    let tdev = info.e_tdev as libc::dev_t;
    let tty = if tdev != -1 && info.e_tdev != 0 {
        unsafe {
            let name_ptr: *const c_char = libc::devname(tdev, libc::S_IFCHR);
            if name_ptr.is_null() {
                None
            } else {
                let raw = CStr::from_ptr(name_ptr).to_string_lossy();
                if raw.is_empty() || raw == "??" {
                    None
                } else {
                    Some(format!("/dev/{raw}"))
                }
            }
        }
    } else {
        None
    };

    Some((ppid_u32, tty))
}

/// Walks the macOS process ancestor chain up to `max_depth` hops, returning ancestor PIDs.
pub fn walk_parent_pids_macos(start_pid: u32, max_depth: usize) -> Vec<u32> {
    let mut chain = Vec::new();
    let mut current = start_pid;
    for _ in 0..max_depth {
        if current <= 1 {
            break;
        }
        chain.push(current);
        let Some((ppid, _)) = query_process_parent_and_tty(current) else {
            break;
        };
        if ppid <= 1 || ppid == current {
            break;
        }
        current = ppid;
    }
    chain
}

/// Focuses the macOS GUI terminal/IDE hosting `pid`, optionally selecting the exact TTY tab
/// via AppleScript when `opts.allow_applescript_tab_focus` is enabled.
pub fn focus_session_terminal_macos(
    pid: Option<u32>,
    opts: &TerminalFocusOptions,
) -> Result<(), PlatformError> {
    let Some(target_pid) = pid.filter(|p| *p > 0) else {
        return Err(PlatformError::InvalidArgument {
            detail: "missing_session_pid".into(),
        });
    };

    let tty = query_process_parent_and_tty(target_pid).and_then(|(_, t)| t);
    let chain = walk_parent_pids_macos(target_pid, 16);

    for ancestor in chain {
        if let Some(app) =
            NSRunningApplication::runningApplicationWithProcessIdentifier(ancestor as libc::pid_t)
        {
            if app.activationPolicy() == NSApplicationActivationPolicy::Regular {
                let bundle_id = app
                    .bundleIdentifier()
                    .map(|b| b.to_string())
                    .unwrap_or_default();

                if opts.allow_applescript_tab_focus {
                    if let (Some(tty_path), Some(script)) = (
                        tty.as_deref(),
                        build_applescript_tab_focus(&bundle_id, tty.as_deref().unwrap_or("")),
                    ) {
                        let _ = tty_path;
                        let ok = std::process::Command::new("/usr/bin/osascript")
                            .arg("-e")
                            .arg(script)
                            .status()
                            .map(|s| s.success())
                            .unwrap_or(false);
                        if ok {
                            return Ok(());
                        }
                    }
                }

                #[allow(deprecated)]
                let _ = app.activateWithOptions(NSApplicationActivationOptions::empty());
                return Ok(());
            }
        }
    }

    Err(PlatformError::Failed {
        detail: "host_terminal_app_not_found".into(),
    })
}

/// Builds a strictly validated AppleScript snippet to focus the tab matching `tty`
/// in Terminal.app, iTerm2, or Otty.
pub fn build_applescript_tab_focus(bundle_id: &str, tty: &str) -> Option<String> {
    // Defense-in-depth: TTY must strictly match `/dev/[a-zA-Z0-9._/-]+`.
    if !tty.starts_with("/dev/")
        || !tty
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-'))
    {
        return None;
    }

    match bundle_id {
        "com.apple.Terminal" => Some(format!(
            "tell application id \"com.apple.Terminal\"\n\
             repeat with w in windows\n\
             repeat with t in tabs of w\n\
             if tty of t is \"{tty}\" then\n\
             set selected tab of w to t\n\
             set index of w to 1\n\
             activate\n\
             return true\n\
             end if\n\
             end repeat\n\
             end repeat\n\
             end tell\n\
             error \"tab not found\""
        )),
        "com.googlecode.iterm2" => Some(format!(
            "tell application id \"com.googlecode.iterm2\"\n\
             repeat with w in windows\n\
             repeat with t in tabs of w\n\
             repeat with s in sessions of t\n\
             if tty of s is \"{tty}\" then\n\
             tell w to select\n\
             tell t to select\n\
             tell s to select\n\
             activate\n\
             return true\n\
             end if\n\
             end repeat\n\
             end repeat\n\
             end tell\n\
             error \"session not found\""
        )),
        other if other.to_ascii_lowercase().contains("otty") => {
            if !other
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            {
                return None;
            }
            Some(format!(
                "tell application id \"{other}\"\n\
                 repeat with w in windows\n\
                 repeat with t in tabs of w\n\
                 if tty of t is \"{tty}\" then\n\
                 set selected of t to true\n\
                 set index of w to 1\n\
                 activate\n\
                 return true\n\
                 end if\n\
                 end repeat\n\
                 end repeat\n\
                 end tell\n\
                 error \"tab not found\""
            ))
        }
        _ => None,
    }
}

// ============================================================================
// Built-in Role Launcher (macOS)
// ============================================================================

pub fn resolve_builtin_role(role: BuiltinAppRole) -> Option<SpawnSpec> {
    let (program, args) = match role {
        BuiltinAppRole::Terminal => ("/usr/bin/open", vec!["-a".into(), "Terminal".into()]),
        BuiltinAppRole::FileManager => ("/usr/bin/open", vec!["-a".into(), "Finder".into()]),
        BuiltinAppRole::Browser => ("/usr/bin/open", vec!["https://toprail.dev".into()]),
        BuiltinAppRole::SystemMonitor => (
            "/usr/bin/open",
            vec!["-a".into(), "Activity Monitor".into()],
        ),
        BuiltinAppRole::Editor => (
            "/usr/bin/open",
            vec!["-a".into(), "Visual Studio Code".into()],
        ),
    };
    Some(SpawnSpec {
        program: program.into(),
        args,
        cwd: None,
        env: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applescript_tab_focus_validates_tty_and_bundle_id() {
        let script = build_applescript_tab_focus("com.apple.Terminal", "/dev/ttys004")
            .expect("Terminal script should build");
        assert!(script.contains("/dev/ttys004"));

        let iterm = build_applescript_tab_focus("com.googlecode.iterm2", "/dev/ttys001")
            .expect("iTerm2 script should build");
        assert!(iterm.contains("com.googlecode.iterm2"));

        let otty = build_applescript_tab_focus("dev.otty.app", "/dev/ttys002")
            .expect("Otty script should build");
        assert!(otty.contains("dev.otty.app"));

        // Reject injection attempts in TTY or bundle ID
        assert!(build_applescript_tab_focus(
            "com.apple.Terminal",
            "/dev/ttys001\"; do shell script \"id"
        )
        .is_none());
        assert!(build_applescript_tab_focus("com.unknown.app", "/dev/ttys001").is_none());
        assert!(build_applescript_tab_focus("otty\"bad", "/dev/ttys001").is_none());
    }

    #[test]
    fn libproc_queries_current_process_parent() {
        let pid = std::process::id();
        let (ppid, _tty) = query_process_parent_and_tty(pid).expect("current pid should resolve");
        assert!(ppid > 0);
    }

    #[test]
    fn registers_toprail_hud_panel_subclass() {
        let cls = hud_panel_class();
        assert_eq!(cls.name().to_str().unwrap(), "ToprailHudPanel");
        // Verify NSPanel adds no instance bytes beyond NSWindow so `object_setClass` is memory-safe.
        assert!(
            NSPanel::class().instance_size() <= NSWindow::class().instance_size(),
            "NSPanel instance size must not exceed NSWindow instance size"
        );
    }

    #[test]
    fn pasteboard_concealment_smoke_runs_without_reading_text() {
        let _inspection = inspect_pasteboard_concealment();
    }
}
