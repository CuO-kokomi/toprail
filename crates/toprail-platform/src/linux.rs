//! Linux platform integration:
//! - Wayland: runtime-loaded `libgtk-layer-shell.so.0` (`Layer::Top`, `Edge::Top`, `exclusive_zone = 0`,
//!   `keyboard_mode = None | OnDemand`) + GDK/Cairo `input_shape_combine_region` (`wl_surface.set_input_region`)
//! - Honest GNOME Shell (Mutter) detection returning `FallbackMode::TrayPopover`
//! - X11: EWMH dock/above/sticky/skip-taskbar hints + XShape `SK::INPUT` click-through region
//! - `/proc/<pid>/stat` parent-PID walker + Hyprland/Sway IPC / X11 `_NET_ACTIVE_WINDOW` terminal focus

use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::Mutex;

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

#[repr(C)]
struct CairoRectangleInt {
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
}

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

/// Applies `gdk_window_input_shape_combine_region` on a GTK3 `GtkWidget*` via runtime symbols
/// so Wayland (`wl_surface.set_input_region`) and GTK/X11 get exact per-rect click-through.
unsafe fn apply_gtk_input_region(gtk_window: *mut c_void, rect: &ActiveRect) -> bool {
    if gtk_window.is_null() {
        return false;
    }
    let handle = libc::dlopen(std::ptr::null(), libc::RTLD_LAZY);
    if handle.is_null() {
        return false;
    }
    let sym_get_win = CString::new("gtk_widget_get_window").ok();
    let sym_region_create = CString::new("cairo_region_create_rectangle").ok();
    let sym_region_destroy = CString::new("cairo_region_destroy").ok();
    let sym_combine = CString::new("gdk_window_input_shape_combine_region").ok();

    let (Some(s1), Some(s2), Some(s3), Some(s4)) = (
        sym_get_win,
        sym_region_create,
        sym_region_destroy,
        sym_combine,
    ) else {
        return false;
    };

    let p_get_win = libc::dlsym(handle, s1.as_ptr());
    let p_region_create = libc::dlsym(handle, s2.as_ptr());
    let p_region_destroy = libc::dlsym(handle, s3.as_ptr());
    let p_combine = libc::dlsym(handle, s4.as_ptr());
    if p_get_win.is_null()
        || p_region_create.is_null()
        || p_region_destroy.is_null()
        || p_combine.is_null()
    {
        return false;
    }

    let get_win: unsafe extern "C" fn(*mut c_void) -> *mut c_void = std::mem::transmute(p_get_win);
    let create_region: unsafe extern "C" fn(*const CairoRectangleInt) -> *mut c_void =
        std::mem::transmute(p_region_create);
    let destroy_region: unsafe extern "C" fn(*mut c_void) = std::mem::transmute(p_region_destroy);
    let combine: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int) =
        std::mem::transmute(p_combine);

    let gdk_win = get_win(gtk_window);
    if gdk_win.is_null() {
        return false;
    }
    let cr = CairoRectangleInt {
        x: rect.x.round() as c_int,
        y: rect.y.round() as c_int,
        width: rect.width.round().max(1.0) as c_int,
        height: rect.height.round().max(1.0) as c_int,
    };
    let region = create_region(&cr);
    if region.is_null() {
        return false;
    }
    combine(gdk_win, region, 0, 0);
    destroy_region(region);
    true
}

pub fn detect_capability() -> WindowingCapability {
    let gdk_backend = std::env::var("GDK_BACKEND")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some() && gdk_backend != "x11";
    if is_wayland {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if desktop.contains("gnome") {
            return WindowingCapability::TrayPopoverFallback;
        }
        if let Some(api) = unsafe { GtkLayerShellApi::load() } {
            if unsafe { (api.is_supported)() != 0 } {
                return WindowingCapability::LinuxWaylandLayerShell;
            }
        }
        WindowingCapability::TrayPopoverFallback
    } else {
        WindowingCapability::LinuxX11Overlay
    }
}

#[derive(Default)]
struct LinuxWindowInner {
    gtk_window: Option<usize>,
    x11_window: Option<u32>,
    capability: Option<WindowingCapability>,
    fallback: FallbackMode,
    placement: PlacementMode,
    floating_offset: Option<(f64, f64)>,
    layer_shell: Option<GtkLayerShellApi>,
    hover_cb: Option<HoverCallback>,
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
        _envelope: HudEnvelope,
        placement: PlacementMode,
    ) -> Result<MonitorMetrics, PlatformError> {
        let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
            detail: "window_lock_poisoned".into(),
        })?;
        guard.placement = placement;

        match handle {
            NativeWindowHandle::LinuxGtkWindow(ptr) if !ptr.is_null() => {
                guard.gtk_window = Some(ptr as usize);
                if let Some(api) = unsafe { GtkLayerShellApi::load() } {
                    if unsafe { (api.is_supported)() != 0 } {
                        unsafe {
                            (api.init_for_window)(ptr);
                            (api.set_layer)(ptr, GTK_LAYER_SHELL_LAYER_TOP);
                            (api.set_anchor)(ptr, GTK_LAYER_SHELL_EDGE_TOP, 1);
                            (api.set_exclusive_zone)(ptr, 0);
                            let top_margin = match placement {
                                PlacementMode::FlushTop => 0,
                                PlacementMode::FloatingTop => {
                                    HudEnvelope::FLOATING_TOP_GAP as c_int
                                }
                            };
                            (api.set_margin)(ptr, GTK_LAYER_SHELL_EDGE_TOP, top_margin);
                            (api.set_keyboard_mode)(ptr, GTK_LAYER_SHELL_KEYBOARD_NONE);
                        }
                        guard.layer_shell = Some(api);
                        guard.capability = Some(WindowingCapability::LinuxWaylandLayerShell);
                        guard.fallback = FallbackMode::None;
                    } else {
                        guard.capability = Some(WindowingCapability::TrayPopoverFallback);
                        guard.fallback = FallbackMode::TrayPopover;
                    }
                } else {
                    guard.capability = Some(WindowingCapability::TrayPopoverFallback);
                    guard.fallback = FallbackMode::TrayPopover;
                }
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

        Ok(MonitorMetrics {
            id: "linux-primary".into(),
            origin_x: 0.0,
            origin_y: 0.0,
            width_logical: 1920.0,
            height_logical: 1080.0,
            scale_factor: 1.0,
            has_hardware_notch: false,
            top_safe_inset: 0.0,
            notch_width_logical: 0.0,
            notch_height_logical: 0.0,
        })
    }

    fn update_active_rect(&self, rect: ActiveRect) -> Result<(), PlatformError> {
        let guard = self.inner.lock().map_err(|_| PlatformError::Failed {
            detail: "window_lock_poisoned".into(),
        })?;
        if let Some(ptr) = guard.gtk_window {
            let _ = unsafe { apply_gtk_input_region(ptr as *mut c_void, &rect) };
            if let Some(ref api) = guard.layer_shell {
                let mode = if rect.wants_keyboard {
                    GTK_LAYER_SHELL_KEYBOARD_ON_DEMAND
                } else {
                    GTK_LAYER_SHELL_KEYBOARD_NONE
                };
                unsafe {
                    (api.set_keyboard_mode)(ptr as *mut c_void, mode);
                }
            }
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
        if let (Some(ptr), Some(ref api)) = (guard.gtk_window, &guard.layer_shell) {
            let mode = if wants_keyboard {
                GTK_LAYER_SHELL_KEYBOARD_ON_DEMAND
            } else {
                GTK_LAYER_SHELL_KEYBOARD_NONE
            };
            unsafe {
                (api.set_keyboard_mode)(ptr as *mut c_void, mode);
            }
        }
        Ok(())
    }

    fn set_placement(&self, placement: PlacementMode) -> Result<(), PlatformError> {
        let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
            detail: "window_lock_poisoned".into(),
        })?;
        guard.placement = placement;
        let dy = guard.floating_offset.map(|(_, y)| y).unwrap_or(0.0);
        if let (Some(ptr), Some(ref api)) = (guard.gtk_window, &guard.layer_shell) {
            let margin = match placement {
                PlacementMode::FlushTop => 0,
                PlacementMode::FloatingTop => {
                    (HudEnvelope::FLOATING_TOP_GAP + dy).max(0.0).round() as c_int
                }
            };
            unsafe {
                (api.set_margin)(ptr as *mut c_void, GTK_LAYER_SHELL_EDGE_TOP, margin);
            }
        }
        Ok(())
    }

    fn set_floating_offset(&self, offset: Option<(f64, f64)>) -> Result<(), PlatformError> {
        let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
            detail: "window_lock_poisoned".into(),
        })?;
        guard.floating_offset = offset;
        if guard.placement == PlacementMode::FloatingTop {
            let dy = offset.map(|(_, y)| y).unwrap_or(0.0);
            if let (Some(ptr), Some(ref api)) = (guard.gtk_window, &guard.layer_shell) {
                let margin = (HudEnvelope::FLOATING_TOP_GAP + dy).max(0.0).round() as c_int;
                unsafe {
                    (api.set_margin)(ptr as *mut c_void, GTK_LAYER_SHELL_EDGE_TOP, margin);
                }
            }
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
        None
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
