//! Linux platform integration:
//! - Wayland: runtime-loaded `libgtk-layer-shell.so.0` (`Layer::Top`, `Edge::Top`, `exclusive_zone = 0`,
//!   `keyboard_mode = None | OnDemand`) + GDK/Cairo `input_shape_combine_region` (`wl_surface.set_input_region`)
//! - Honest GNOME Shell (Mutter) detection returning `FallbackMode::TrayPopover`
//! - X11: EWMH dock/above/sticky/skip-taskbar hints + XShape `SK::INPUT` click-through region
//! - `/proc/<pid>/stat` parent-PID walker + Hyprland/Sway IPC / X11 `_NET_ACTIVE_WINDOW` terminal focus

use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::Mutex;

use gtk::glib::translate::from_glib_none;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib};
use toprail_core::{ActiveRect, BuiltinAppRole, PlacementMode, SpawnSpec};
use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, SK, SO};
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ClipOrdering, ConnectionExt as XprotoExt, EventMask, PropMode,
    Rectangle, CLIENT_MESSAGE_EVENT,
};

use crate::clipboard_guard::ClipboardInspection;
use crate::windowing::{
    FallbackMode, HoverCallback, HudEnvelope, MonitorMetrics, NativeWindowHandle, PlatformWindowOps,
};
use crate::{PlatformError, WindowingCapability};

// gtk-layer-shell enum values (stable C ABI)
const GTK_LAYER_SHELL_LAYER_TOP: c_int = 2;
const GTK_LAYER_SHELL_EDGE_TOP: c_int = 2;
const GTK_LAYER_SHELL_KEYBOARD_NONE: c_int = 0;
const GTK_LAYER_SHELL_KEYBOARD_ON_DEMAND: c_int = 2;

struct GtkLayerShellApi {
    _lib: *mut c_void,
    is_supported: unsafe extern "C" fn() -> c_int,
    init_for_window: unsafe extern "C" fn(*mut c_void),
    set_layer: unsafe extern "C" fn(*mut c_void, c_int),
    set_anchor: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    set_exclusive_zone: unsafe extern "C" fn(*mut c_void, c_int),
    set_margin: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    set_keyboard_mode: unsafe extern "C" fn(*mut c_void, c_int),
}

unsafe impl Send for GtkLayerShellApi {}
unsafe impl Sync for GtkLayerShellApi {}

impl GtkLayerShellApi {
    unsafe fn load() -> Option<Self> {
        let names = ["libgtk-layer-shell.so.0", "libgtk-layer-shell.so"];
        let mut lib = std::ptr::null_mut();
        for name in names {
            let c_name = CString::new(name).ok()?;
            lib = libc::dlopen(c_name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if !lib.is_null() {
                break;
            }
        }
        if lib.is_null() {
            return None;
        }
        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let c = CString::new($name).ok()?;
                let ptr = libc::dlsym(lib, c.as_ptr());
                if ptr.is_null() {
                    libc::dlclose(lib);
                    return None;
                }
                std::mem::transmute::<*mut c_void, $ty>(ptr)
            }};
        }
        Some(Self {
            _lib: lib,
            is_supported: sym!("gtk_layer_is_supported", unsafe extern "C" fn() -> c_int),
            init_for_window: sym!(
                "gtk_layer_init_for_window",
                unsafe extern "C" fn(*mut c_void)
            ),
            set_layer: sym!(
                "gtk_layer_set_layer",
                unsafe extern "C" fn(*mut c_void, c_int)
            ),
            set_anchor: sym!(
                "gtk_layer_set_anchor",
                unsafe extern "C" fn(*mut c_void, c_int, c_int)
            ),
            set_exclusive_zone: sym!(
                "gtk_layer_set_exclusive_zone",
                unsafe extern "C" fn(*mut c_void, c_int)
            ),
            set_margin: sym!(
                "gtk_layer_set_margin",
                unsafe extern "C" fn(*mut c_void, c_int, c_int)
            ),
            set_keyboard_mode: sym!(
                "gtk_layer_set_keyboard_mode",
                unsafe extern "C" fn(*mut c_void, c_int)
            ),
        })
    }
}

/// GNOME Wayland does not implement layer-shell. Prefer the XWayland display
/// only if one is advertised, and respect any explicit backend set by the user.
pub fn prefer_xwayland(desktop: &str, wayland: bool, x11: bool, explicit_backend: bool) -> bool {
    wayland
        && x11
        && !explicit_backend
        && desktop
            .split(':')
            .any(|d| d.eq_ignore_ascii_case("gnome") || d.eq_ignore_ascii_case("ubuntu"))
}

/// Never initialize GTK from the pre-Tauri constructor or a background worker.
/// The actual display type is authoritative once the window exists.
pub fn detect_capability() -> WindowingCapability {
    if gtk::is_initialized_main_thread() {
        if let Some(display) = gdk::Display::default() {
            if display.backend().is_x11() {
                return WindowingCapability::LinuxX11Overlay;
            }
            if display.backend().is_wayland() && supported_layer_shell().is_some() {
                return WindowingCapability::LinuxWaylandLayerShell;
            }
            return WindowingCapability::TrayPopoverFallback;
        }
    }
    if std::env::var_os("DISPLAY").is_some()
        && (std::env::var_os("WAYLAND_DISPLAY").is_none()
            || std::env::var("GDK_BACKEND").is_ok_and(|b| b.starts_with("x11")))
    {
        WindowingCapability::LinuxX11Overlay
    } else {
        WindowingCapability::TrayPopoverFallback
    }
}

fn supported_layer_shell() -> Option<GtkLayerShellApi> {
    let api = unsafe { GtkLayerShellApi::load() }?;
    (unsafe { (api.is_supported)() } != 0).then_some(api)
}

fn primary_metrics(display: &gdk::Display) -> Option<MonitorMetrics> {
    let monitor = display.primary_monitor().or_else(|| display.monitor(0))?;
    let geo = monitor.geometry();
    let work = monitor.workarea();
    Some(MonitorMetrics {
        id: "linux-primary".into(),
        origin_x: geo.x() as f64,
        origin_y: geo.y() as f64,
        width_logical: geo.width().max(1) as f64,
        height_logical: geo.height().max(1) as f64,
        scale_factor: monitor.scale_factor().max(1) as f64,
        has_hardware_notch: false,
        top_safe_inset: (work.y() - geo.y()).max(0) as f64,
        notch_width_logical: 0.0,
        notch_height_logical: 0.0,
    })
}

#[derive(Default)]
struct LinuxWindowInner {
    gtk_window: Option<glib::SendWeakRef<gtk::Window>>,
    monitor: Option<MonitorMetrics>,
    envelope: HudEnvelope,
    x11_window: Option<u32>,
    capability: Option<WindowingCapability>,
    fallback: FallbackMode,
    placement: PlacementMode,
    floating_offset: Option<(f64, f64)>,
    layer_shell: Option<GtkLayerShellApi>,
    hover_cb: Option<HoverCallback>,
}

impl LinuxWindowInner {
    fn window(&self) -> Option<gtk::Window> {
        if !gtk::is_initialized_main_thread() {
            return None;
        }
        self.gtk_window.as_ref()?.upgrade()
    }

    fn position(&self) {
        let (Some(window), Some(monitor)) = (self.window(), self.monitor.as_ref()) else {
            return;
        };
        let (x, y) = self.envelope.compute_top_origin_position_with_offset(
            monitor,
            self.placement,
            self.floating_offset,
        );
        if self.capability == Some(WindowingCapability::LinuxX11Overlay) {
            window.move_(x as i32, y as i32);
        } else if let Some(api) = &self.layer_shell {
            // Layer surfaces already account for the panel's exclusive zone.
            let margin = if self.placement == PlacementMode::FlushTop {
                0
            } else {
                (y - monitor.origin_y - monitor.top_safe_inset).max(0.0) as c_int
            };
            unsafe {
                (api.set_margin)(window.as_ptr().cast(), GTK_LAYER_SHELL_EDGE_TOP, margin);
            }
        }
    }

    fn keyboard(&self, wants: bool) {
        if let (Some(window), Some(api)) = (self.window(), &self.layer_shell) {
            let mode = if wants {
                GTK_LAYER_SHELL_KEYBOARD_ON_DEMAND
            } else {
                GTK_LAYER_SHELL_KEYBOARD_NONE
            };
            unsafe {
                (api.set_keyboard_mode)(window.as_ptr().cast(), mode);
            }
        }
    }
}

/// Linux Wayland (`gtk-layer-shell` + GNOME fallback) and X11 (`x11rb` EWMH + XShape) controller.
pub struct LinuxWindowController {
    inner: Mutex<LinuxWindowInner>,
}

impl Default for LinuxWindowController {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxWindowController {
    pub fn new() -> Self {
        let cap = detect_capability();
        let fallback = if cap == WindowingCapability::TrayPopoverFallback {
            FallbackMode::TrayPopover
        } else {
            FallbackMode::None
        };
        Self {
            inner: Mutex::new(LinuxWindowInner {
                capability: Some(cap),
                fallback,
                ..Default::default()
            }),
        }
    }

    fn configure_x11_window(win_id: u32) -> Result<(), PlatformError> {
        let (conn, _screen_num) = x11rb::connect(None).map_err(|e| PlatformError::Failed {
            detail: e.to_string(),
        })?;
        let intern = |name: &[u8]| -> Option<u32> {
            conn.intern_atom(false, name)
                .ok()?
                .reply()
                .ok()
                .map(|r| r.atom)
        };

        if let (Some(prop_type), Some(dock_atom)) = (
            intern(b"_NET_WM_WINDOW_TYPE"),
            intern(b"_NET_WM_WINDOW_TYPE_DOCK"),
        ) {
            let _ = conn.change_property(
                PropMode::REPLACE,
                win_id,
                prop_type,
                AtomEnum::ATOM,
                32,
                1,
                &dock_atom.to_ne_bytes(),
            );
        }

        if let Some(prop_state) = intern(b"_NET_WM_STATE") {
            let states: Vec<u32> = [
                b"_NET_WM_STATE_ABOVE".as_slice(),
                b"_NET_WM_STATE_STICKY".as_slice(),
                b"_NET_WM_STATE_SKIP_TASKBAR".as_slice(),
                b"_NET_WM_STATE_SKIP_PAGER".as_slice(),
            ]
            .into_iter()
            .filter_map(intern)
            .collect();
            let mut bytes = Vec::with_capacity(states.len() * 4);
            for atom in &states {
                bytes.extend_from_slice(&atom.to_ne_bytes());
            }
            let _ = conn.change_property(
                PropMode::REPLACE,
                win_id,
                prop_state,
                AtomEnum::ATOM,
                32,
                states.len() as u32,
                &bytes,
            );
        }
        let _ = conn.flush();
        Ok(())
    }

    fn apply_x11_input_shape(win_id: u32, rect: &ActiveRect) -> Result<(), PlatformError> {
        let (conn, _) = x11rb::connect(None).map_err(|e| PlatformError::Failed {
            detail: e.to_string(),
        })?;
        let xrect = Rectangle {
            x: rect.x.round() as i16,
            y: rect.y.round() as i16,
            width: rect.width.round().max(1.0) as u16,
            height: rect.height.round().max(1.0) as u16,
        };
        let _ = shape::rectangles(
            &conn,
            SO::SET,
            SK::INPUT,
            ClipOrdering::UNSORTED,
            win_id,
            0,
            0,
            &[xrect],
        );
        let _ = conn.flush();
        Ok(())
    }
}

impl PlatformWindowOps for LinuxWindowController {
    fn capability(&self) -> WindowingCapability {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.capability)
            .unwrap_or_else(detect_capability)
    }

    fn fallback_mode(&self) -> FallbackMode {
        self.inner
            .lock()
            .ok()
            .map(|g| g.fallback)
            .unwrap_or(FallbackMode::TrayPopover)
    }

    fn configure_hud_window(
        &self,
        handle: NativeWindowHandle,
        envelope: HudEnvelope,
        placement: PlacementMode,
    ) -> Result<MonitorMetrics, PlatformError> {
        let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
            detail: "window_lock_poisoned".into(),
        })?;
        guard.placement = placement;
        guard.envelope = envelope;
        if !gtk::is_initialized_main_thread() {
            return Err(PlatformError::MainThreadRequired);
        }
        let display = gdk::Display::default().ok_or(PlatformError::Unsupported)?;
        let metrics = primary_metrics(&display).ok_or(PlatformError::Unsupported)?;
        guard.monitor = Some(metrics.clone());

        match handle {
            NativeWindowHandle::LinuxGtkWindow(ptr) if !ptr.is_null() => {
                // Tauri passes a GtkApplicationWindow on *both* Wayland and X11.
                let window: gtk::Window =
                    unsafe { from_glib_none(ptr.cast::<gtk::ffi::GtkWindow>()) };
                guard.gtk_window = Some(window.downgrade().into());
                guard.layer_shell = None;
                guard.x11_window = None;
                window.set_focus_on_map(false);
                window.set_skip_taskbar_hint(true);
                window.set_skip_pager_hint(true);
                let backend = window.display().backend();
                if backend.is_x11() {
                    // GDK writes the EWMH hints before mapping and scales the shape and
                    // coordinates for HiDPI. No new X connection on each animation frame.
                    window.set_type_hint(gdk::WindowTypeHint::Dock);
                    window.set_keep_above(true);
                    window.stick();
                    guard.capability = Some(WindowingCapability::LinuxX11Overlay);
                    guard.fallback = FallbackMode::None;
                } else if let Some(api) = (backend.is_wayland() && !window.is_realized())
                    .then(supported_layer_shell)
                    .flatten()
                {
                    unsafe {
                        (api.init_for_window)(ptr);
                        (api.set_layer)(ptr, GTK_LAYER_SHELL_LAYER_TOP);
                        (api.set_anchor)(ptr, GTK_LAYER_SHELL_EDGE_TOP, 1);
                        (api.set_exclusive_zone)(ptr, 0);
                        (api.set_keyboard_mode)(ptr, GTK_LAYER_SHELL_KEYBOARD_NONE);
                    }
                    guard.layer_shell = Some(api);
                    guard.capability = Some(WindowingCapability::LinuxWaylandLayerShell);
                    guard.fallback = FallbackMode::None;
                } else {
                    guard.capability = Some(WindowingCapability::TrayPopoverFallback);
                    guard.fallback = FallbackMode::TrayPopover;
                }
                let width = envelope.total_width().min(metrics.width_logical) as i32;
                let height = envelope.total_height().min(metrics.height_logical) as i32;
                window.set_default_size(width, height);
                window.resize(width, height);
                guard.position();
            }
            NativeWindowHandle::LinuxX11Window(win_id) if win_id != 0 => {
                guard.x11_window = Some(win_id);
                Self::configure_x11_window(win_id)?;
                guard.capability = Some(WindowingCapability::LinuxX11Overlay);
                guard.fallback = FallbackMode::None;
            }
            _ => {
                return Err(PlatformError::InvalidArgument {
                    detail: "expected_linux_gtk_or_x11_window_handle".into(),
                });
            }
        }

        Ok(metrics)
    }

    fn update_active_rect(&self, rect: ActiveRect) -> Result<(), PlatformError> {
        let guard = self.inner.lock().map_err(|_| PlatformError::Failed {
            detail: "window_lock_poisoned".into(),
        })?;
        if let Some(window) = guard.window() {
            let area = cairo::RectangleInt::new(
                rect.x.round() as i32,
                rect.y.round() as i32,
                rect.width.round().max(1.0) as i32,
                rect.height.round().max(1.0) as i32,
            );
            window.input_shape_combine_region(Some(&cairo::Region::create_rectangle(&area)));
            guard.keyboard(rect.wants_keyboard);
        }
        if let Some(win_id) = guard.x11_window {
            let _ = Self::apply_x11_input_shape(win_id, &rect);
        }
        Ok(())
    }

    fn set_keyboard_focus(&self, wants_keyboard: bool) -> Result<(), PlatformError> {
        let guard = self.inner.lock().map_err(|_| PlatformError::Failed {
            detail: "window_lock_poisoned".into(),
        })?;
        guard.keyboard(wants_keyboard);
        Ok(())
    }

    fn set_placement(&self, placement: PlacementMode) -> Result<(), PlatformError> {
        let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
            detail: "window_lock_poisoned".into(),
        })?;
        guard.placement = placement;
        guard.position();
        Ok(())
    }

    fn set_floating_offset(&self, offset: Option<(f64, f64)>) -> Result<(), PlatformError> {
        let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
            detail: "window_lock_poisoned".into(),
        })?;
        guard.floating_offset = offset;
        if guard.placement == PlacementMode::FloatingTop {
            guard.position();
        }
        Ok(())
    }

    fn start_hover_tracking(&self, on_hover: HoverCallback) -> Result<(), PlatformError> {
        if let Ok(mut guard) = self.inner.lock() {
            guard.hover_cb = Some(on_hover);
        }
        Ok(())
    }

    fn stop_hover_tracking(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.hover_cb = None;
        }
    }

    fn current_monitor_metrics(&self) -> Option<MonitorMetrics> {
        self.inner.lock().ok()?.monitor.clone()
    }
}

// ============================================================================
// Clipboard Concealment & Active Window Inspection (Linux)
// ============================================================================

/// Inspects Linux clipboard password-manager hints (`x-kde-passwordManagerHint`) and active WM_CLASS.
pub fn inspect_clipboard_concealment() -> ClipboardInspection {
    let source_app = frontmost_app_name();
    let mut is_concealed = false;
    let mut matched_marker = None;

    // On Wayland, `wl-paste --list-types` exposes MIME targets without reading secret bytes.
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        if let Ok(out) = std::process::Command::new("wl-paste")
            .arg("--list-types")
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if text
                    .lines()
                    .any(|l| l.trim() == "x-kde-passwordManagerHint")
                {
                    is_concealed = true;
                    matched_marker = Some("x-kde-passwordManagerHint".into());
                }
            }
        }
    }

    ClipboardInspection {
        is_concealed,
        is_transient: false,
        source_app,
        matched_marker,
    }
}

pub fn clipboard_change_count() -> Option<i64> {
    None
}

pub fn read_clipboard_text() -> Result<Option<String>, PlatformError> {
    let candidates: &[(&str, &[&str])] = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        &[
            ("wl-paste", &["--no-newline"]),
            ("xclip", &["-o", "-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--output"]),
        ]
    } else {
        &[
            ("xclip", &["-o", "-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--output"]),
            ("wl-paste", &["--no-newline"]),
        ]
    };

    for (bin, args) in candidates {
        if let Ok(out) = std::process::Command::new(bin).args(*args).output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout).into_owned();
                return Ok(if text.is_empty() { None } else { Some(text) });
            }
        }
    }
    Ok(None)
}

pub fn write_clipboard_text(text: &str) -> Result<(), PlatformError> {
    use std::io::Write;
    use std::process::Stdio;

    let candidates: &[(&str, &[&str])] = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-i", "-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    } else {
        &[
            ("xclip", &["-i", "-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
            ("wl-copy", &[]),
        ]
    };

    for (bin, args) in candidates {
        if let Ok(mut child) = std::process::Command::new(bin)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().map(|s| s.success()).unwrap_or(false) {
                return Ok(());
            }
        }
    }
    Err(PlatformError::Failed {
        detail: "linux_clipboard_helper_unavailable".into(),
    })
}

pub fn frontmost_app_name() -> Option<String> {
    let (conn, screen_num) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen_num)?.root;
    let active_atom = conn
        .intern_atom(false, b"_NET_ACTIVE_WINDOW")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let reply = conn
        .get_property(false, root, active_atom, AtomEnum::WINDOW, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    let win = reply.value32()?.next()?;
    if win == 0 {
        return None;
    }
    let wm_class = conn
        .get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64)
        .ok()?
        .reply()
        .ok()?;
    let raw = String::from_utf8_lossy(&wm_class.value);
    raw.split('\0').find(|s| !s.is_empty()).map(str::to_string)
}

// ============================================================================
// Process Tree & Terminal Focusing (Linux)
// ============================================================================

pub fn walk_parent_pids_linux(start_pid: u32, max_depth: usize) -> Vec<u32> {
    let mut chain = Vec::new();
    let mut current = start_pid;
    for _ in 0..max_depth {
        if current <= 1 {
            break;
        }
        chain.push(current);
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{current}/stat")) else {
            break;
        };
        let Some(after_comm) = stat.rsplit_once(')').map(|(_, rest)| rest) else {
            break;
        };
        let mut fields = after_comm.split_whitespace();
        let _state = fields.next();
        let Some(ppid) = fields.next().and_then(|s| s.parse::<u32>().ok()) else {
            break;
        };
        if ppid <= 1 || ppid == current {
            break;
        }
        current = ppid;
    }
    chain
}

pub fn focus_session_terminal_linux(pid: Option<u32>) -> Result<(), PlatformError> {
    let Some(target_pid) = pid.filter(|p| *p > 0) else {
        return Err(PlatformError::InvalidArgument {
            detail: "missing_session_pid".into(),
        });
    };
    let chain = walk_parent_pids_linux(target_pid, 16);

    // 1. Hyprland IPC
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        for p in &chain {
            if let Ok(status) = std::process::Command::new("hyprctl")
                .args(["dispatch", "focuswindow", &format!("pid:{p}")])
                .status()
            {
                if status.success() {
                    return Ok(());
                }
            }
        }
    }

    // 2. Sway IPC
    if std::env::var_os("SWAYSOCK").is_some() {
        for p in &chain {
            if let Ok(status) = std::process::Command::new("swaymsg")
                .arg(format!("[pid={p}] focus"))
                .status()
            {
                if status.success() {
                    return Ok(());
                }
            }
        }
    }

    // 3. X11 `_NET_ACTIVE_WINDOW` by `_NET_WM_PID`
    if let Ok((conn, screen_num)) = x11rb::connect(None) {
        if let Some(screen) = conn.setup().roots.get(screen_num) {
            let root = screen.root;
            let atom = |n: &[u8]| {
                conn.intern_atom(false, n)
                    .ok()?
                    .reply()
                    .ok()
                    .map(|r| r.atom)
            };
            if let (Some(list_atom), Some(pid_atom), Some(active_atom)) = (
                atom(b"_NET_CLIENT_LIST"),
                atom(b"_NET_WM_PID"),
                atom(b"_NET_ACTIVE_WINDOW"),
            ) {
                if let Some(reply) = conn
                    .get_property(false, root, list_atom, AtomEnum::WINDOW, 0, 1024)
                    .ok()
                    .and_then(|c| c.reply().ok())
                {
                    if let Some(windows) = reply.value32() {
                        let win_vec: Vec<u32> = windows.collect();
                        for candidate_pid in &chain {
                            for &win in &win_vec {
                                let wpid = conn
                                    .get_property(false, win, pid_atom, AtomEnum::CARDINAL, 0, 1)
                                    .ok()
                                    .and_then(|c| c.reply().ok())
                                    .and_then(|r| r.value32()?.next());
                                if wpid == Some(*candidate_pid) {
                                    let event = ClientMessageEvent {
                                        response_type: CLIENT_MESSAGE_EVENT,
                                        format: 32,
                                        sequence: 0,
                                        window: win,
                                        type_: active_atom,
                                        data: [1u32, 0, 0, 0, 0].into(),
                                    };
                                    let _ = conn.send_event(
                                        false,
                                        root,
                                        EventMask::SUBSTRUCTURE_REDIRECT
                                            | EventMask::SUBSTRUCTURE_NOTIFY,
                                        event,
                                    );
                                    let _ = conn.flush();
                                    return Ok(());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Err(PlatformError::Failed {
        detail: "host_terminal_window_not_found".into(),
    })
}

// ============================================================================
// Built-in Role Launcher (Linux)
// ============================================================================

pub fn resolve_builtin_role(role: BuiltinAppRole) -> Option<SpawnSpec> {
    let (program, args) = match role {
        BuiltinAppRole::Terminal => {
            let term = std::env::var("TERMINAL")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .or_else(|| {
                    [
                        "ghostty",
                        "kitty",
                        "alacritty",
                        "wezterm",
                        "gnome-terminal",
                        "konsole",
                        "x-terminal-emulator",
                    ]
                    .into_iter()
                    .find(|bin| which::which(bin).is_ok())
                    .map(str::to_string)
                })
                .unwrap_or_else(|| "x-terminal-emulator".into());
            (term, Vec::new())
        }
        BuiltinAppRole::FileManager => ("xdg-open".into(), vec![".".into()]),
        BuiltinAppRole::Browser => ("xdg-open".into(), vec!["https://toprail.dev".into()]),
        BuiltinAppRole::SystemMonitor => {
            let mon = [
                "gnome-system-monitor",
                "plasma-systemmonitor",
                "ksysguard",
                "htop",
            ]
            .into_iter()
            .find(|bin| which::which(bin).is_ok())
            .unwrap_or("gnome-system-monitor");
            (mon.into(), Vec::new())
        }
        BuiltinAppRole::Editor => {
            let ed = ["code", "cursor", "zed"]
                .into_iter()
                .find(|bin| which::which(bin).is_ok())
                .unwrap_or("code");
            (ed.into(), Vec::new())
        }
    };
    Some(SpawnSpec {
        program,
        args,
        cwd: None,
        env: Default::default(),
    })
}

#[allow(dead_code)]
fn _assert_c_char(_: *const c_char) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_prefers_xwayland_only_when_available_and_not_overridden() {
        assert!(prefer_xwayland("ubuntu:GNOME", true, true, false));
        assert!(prefer_xwayland("GNOME", true, true, false));
        assert!(!prefer_xwayland("ubuntu:GNOME", true, false, false));
        assert!(!prefer_xwayland("ubuntu:GNOME", true, true, true));
        assert!(!prefer_xwayland("ubuntu:GNOME", false, true, false));
        assert!(!prefer_xwayland("KDE", true, true, false));
        assert!(!prefer_xwayland("sway", true, true, false));
    }

    #[test]
    #[ignore = "requires an isolated X11 display; run explicitly under Xvfb in CI"]
    fn gtk_x11_hud_is_mapped_at_the_top() {
        gtk::init().expect("Xvfb");
        let controller = LinuxWindowController::new();
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_decorated(false);
        window.set_resizable(false);
        let envelope = HudEnvelope::default();
        let metrics = controller
            .configure_hud_window(
                NativeWindowHandle::LinuxGtkWindow(window.as_ptr().cast()),
                envelope,
                PlacementMode::FloatingTop,
            )
            .unwrap();
        assert_eq!(
            controller.capability(),
            WindowingCapability::LinuxX11Overlay
        );
        assert_eq!(controller.fallback_mode(), FallbackMode::None);
        assert_eq!(controller.current_monitor_metrics(), Some(metrics.clone()));
        assert_eq!(window.type_hint(), gdk::WindowTypeHint::Dock);
        assert!(window.skips_taskbar_hint());
        window.show_now();
        assert!(window.is_mapped());
        assert_eq!(
            window.size().0,
            envelope.total_width().min(metrics.width_logical) as i32
        );
        let (x, y) = envelope.compute_top_origin_position(&metrics, PlacementMode::FloatingTop);
        assert_eq!(window.position(), (x as i32, y as i32));
        controller.set_placement(PlacementMode::FlushTop).unwrap();
        window.display().sync();
        assert_eq!(window.position().1, metrics.origin_y as i32);
        window.close();
    }
}
