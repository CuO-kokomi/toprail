//! Windows platform integration:
//! - Fixed full-envelope transparent Win32 HUD HWND (`WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED`)
//!   with dynamic `WS_EX_TRANSPARENT` click-through and zero per-frame `SetWindowPos` resizes
//! - Native Windows 10/11 DirectComposition (`Windows.UI.Composition`) behind-window GPU Gaussian blur +
//!   saturation (`HostBackdropBrush`) clipped to exact 17px/24px/square-top island silhouettes
//! - Multi-monitor top-center positioning with per-monitor `GetDpiForMonitor` awareness
//! - Crisp ~83Hz `GetCursorPos` hit-testing against `ActiveRect` with startup sticky-hover prevention
//! - Native Win11 dark context menus via `uxtheme.dll` `SetPreferredAppMode(ForceDark)` + `FlushMenuThemes`
//! - Win32 `DwmSetWindowAttribute` rounded overlay corners & `AttachThreadInput` focus
//! - Safe Win32 `GlobalLock`/`GlobalUnlock` `CF_UNICODETEXT` clipboard I/O & concealment guard (zero subprocesses)
//! - Native Windows 10/11 local offline OCR (`Windows.Media.Ocr.OcrEngine`) & `SendInput` Ctrl+C selection capture
//! - ToolHelp32 PPID walker + `EnumWindows` / `SetForegroundWindow` terminal focus

use std::ffi::{c_void, OsString};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use toprail_core::{ActiveRect, BuiltinAppRole, GlassTheme, PlacementMode, SpawnSpec};
use windows_sys::Win32::Foundation::{
    CloseHandle, GlobalFree, BOOL, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE, DWMWA_BORDER_COLOR,
    DWMWA_COLOR_NONE, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, SetFocus, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_C, VK_CONTROL, VK_LMENU, VK_MENU, VK_RMENU,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CallWindowProcW, EnumWindows, GetCursorPos, GetForegroundWindow,
    GetGUIThreadInfo, GetMenu, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, GUITHREADINFO, GUI_INMENUMODE, GUI_POPUPMENUMODE, GUI_SYSTEMMENUMODE,
    GWLP_WNDPROC, GWL_EXSTYLE, GWL_STYLE, GW_HWNDPREV, HWND_TOPMOST, SM_CMONITORS,
    SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE,
    SW_SHOW, WM_MOVE, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCPAINT, WM_SHOWWINDOW,
    WM_SIZE, WM_WINDOWPOSCHANGED, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME,
};

use crate::clipboard_guard::ClipboardInspection;
use crate::windowing::{
    FallbackMode, HoverCallback, HudEnvelope, InteractiveRegionState, MonitorChangedCallback,
    MonitorMetrics, NativeWindowHandle, PlatformWindowOps,
};
use crate::windows_backdrop::{theme_uses_native_backdrop, BackdropState, WindowsBackdropHost};
use crate::windows_region::WindowRegion;
use crate::{PlatformError, WindowingCapability};

const POLL_INTERVAL_MS: u64 = 12; // ~83 Hz for crisp, instant hover transitions
const MONITOR_CHECK_INTERVAL_TICKS: u32 = 40; // ~480 ms
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const EXPANDED_HOVER_HYSTERESIS_LOGICAL: f64 = 6.0;
const OVERLAY_SHADOW_PADDING_LOGICAL: f64 = 12.0;
const OVERLAY_CORNER_RADIUS_LOGICAL: f64 = 24.0;

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
const ACCENT_FLAG_ENABLE_GRADIENT: u32 = 2;

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

fn resolve_set_window_composition_attribute() -> Option<SetWindowCompositionAttributeFn> {
    static FN_PTR: OnceLock<Option<SetWindowCompositionAttributeFn>> = OnceLock::new();
    *FN_PTR.get_or_init(|| unsafe {
        let user32 = GetModuleHandleW(wide_null("user32.dll").as_ptr());
        if user32.is_null() {
            return None;
        }
        let proc = GetProcAddress(user32, c"SetWindowCompositionAttribute".as_ptr().cast())?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            SetWindowCompositionAttributeFn,
        >(proc))
    })
}

/// Encodes `(alpha, r, g, b)` into Windows `ACCENT_POLICY.gradient_color` (`0xAABBGGRR`).
const fn abgr(alpha: u8, r: u8, g: u8, b: u8) -> u32 {
    ((alpha as u32) << 24) | ((b as u32) << 16) | ((g as u32) << 8) | (r as u32)
}

fn acrylic_gradient_for_theme(theme: GlassTheme) -> u32 {
    match theme {
        GlassTheme::Obsidian => abgr(0xB8, 12, 14, 20),
        GlassTheme::Frosted | GlassTheme::Ice => abgr(0x78, 24, 28, 40),
        GlassTheme::Light => abgr(0xCC, 244, 247, 252),
        // Clear & PureBlack never enable native Acrylic; these tints are defensive fallbacks.
        GlassTheme::Clear => abgr(0x40, 8, 10, 14),
        GlassTheme::PureBlack => abgr(0xF0, 4, 5, 8),
    }
}

fn theme_enables_native_vibrancy(theme: GlassTheme) -> bool {
    theme_uses_native_backdrop(theme)
}

fn set_dwm_dark_mode(hwnd: HWND) {
    let dark_mode: u32 = 1;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark_mode as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// Suppresses the Windows 11 DWM window border so no white 1px hairline frames the island.
fn set_dwm_border_none(hwnd: HWND) {
    let none: u32 = DWMWA_COLOR_NONE;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&none as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// Toggles the DWM glass frame extension. `-1` margins are required for the Windows 11
/// system backdrop (Mica/Acrylic); zero margins remove the frame (and its 1px border) for the
/// Windows 10 accent-Acrylic fallback and for all non-vibrancy states.
fn set_dwm_frame_extended(hwnd: HWND, extended: bool) {
    let margins = if extended {
        MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        }
    } else {
        MARGINS {
            cxLeftWidth: 0,
            cxRightWidth: 0,
            cyTopHeight: 0,
            cyBottomHeight: 0,
        }
    };
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

/// Guards the background clipboard watcher from ingesting the transient `Ctrl+C` selection
/// capture during `Alt+D` before the original clipboard contents are restored.
static SELECTION_CAPTURE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

static HUD_SUBCLASSED_HWND: AtomicIsize = AtomicIsize::new(0);
static HUD_ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);

static OVERLAY_SUBCLASSED_HWND: AtomicIsize = AtomicIsize::new(0);
static OVERLAY_ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static OVERLAY_BACKDROP_HOOK: OnceLock<Mutex<Option<Arc<WindowsBackdropHost>>>> = OnceLock::new();

fn overlay_backdrop_hook() -> &'static Mutex<Option<Arc<WindowsBackdropHost>>> {
    OVERLAY_BACKDROP_HOOK.get_or_init(|| Mutex::new(None))
}

fn sync_overlay_backdrop_from_hwnd(hwnd: HWND, host: &WindowsBackdropHost) {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let visible = unsafe { IsWindowVisible(hwnd) != 0 };
    if unsafe { GetWindowRect(hwnd, &mut rect) == 0 } {
        return;
    }
    let w_px = (rect.right - rect.left).max(1);
    let h_px = (rect.bottom - rect.top).max(1);
    let scale = WindowsWindowController::dpi_scale_for_hwnd(hwnd).clamp(1.0, 4.0) as f32;
    let pad_px = (OVERLAY_SHADOW_PADDING_LOGICAL as f32 * scale).round();
    let radius_px = (OVERLAY_CORNER_RADIUS_LOGICAL as f32 * scale).round();
    let inner_w = (w_px as f32 - pad_px * 2.0).max(1.0);
    let inner_h = (h_px as f32 - pad_px * 2.0).max(1.0);
    let bounds = (rect.left, rect.top, w_px, h_px);

    host.update(|b| {
        let bounds_changed = b.window_bounds != bounds || b.hud_hwnd != hwnd as isize;
        b.hud_hwnd = hwnd as isize;
        b.window_bounds = bounds;
        if bounds_changed {
            b.bounds_gen = b.bounds_gen.wrapping_add(1);
        }
        b.x_px = pad_px;
        b.y_px = pad_px;
        b.w_px = inner_w;
        b.h_px = inner_h;
        b.radius_px = radius_px;
        b.square_top_corners = false;
        b.visible = visible && theme_enables_native_vibrancy(b.theme);
        b.hud_visible = visible;
    });
}

/// Subclasses the frameless Overlay HWND to eliminate DWM caption bars AND synchronize the
/// DirectComposition rounded Liquid Glass backdrop on every move, resize, show, and hide.
unsafe extern "system" fn overlay_frameless_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let orig_raw = OVERLAY_ORIG_WNDPROC.load(Ordering::Acquire);
    match msg {
        WM_NCCALCSIZE if wparam != 0 => return 0,
        WM_NCPAINT => return 0,
        WM_NCACTIVATE => return 1,
        WM_NCDESTROY if orig_raw != 0 => {
            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, orig_raw);
            OVERLAY_SUBCLASSED_HWND.store(0, Ordering::Release);
            OVERLAY_ORIG_WNDPROC.store(0, Ordering::Release);
            if let Ok(mut slot) = overlay_backdrop_hook().lock() {
                *slot = None;
            }
        }
        _ => {}
    }

    let result = if orig_raw != 0 {
        let orig: WndProcFn = std::mem::transmute(orig_raw);
        CallWindowProcW(Some(orig), hwnd, msg, wparam, lparam)
    } else {
        0
    };

    if matches!(msg, WM_WINDOWPOSCHANGED | WM_SIZE | WM_MOVE | WM_SHOWWINDOW) {
        if let Ok(slot) = overlay_backdrop_hook().try_lock() {
            if let Some(ref host) = *slot {
                sync_overlay_backdrop_from_hwnd(hwnd, host);
            }
        }
    }
    result
}

fn install_overlay_frameless_subclass(hwnd: HWND) {
    let raw = hwnd as isize;
    if OVERLAY_SUBCLASSED_HWND.load(Ordering::Acquire) == raw {
        return;
    }
    unsafe {
        let prev = SetWindowLongPtrW(
            hwnd,
            GWLP_WNDPROC,
            overlay_frameless_wndproc as *const () as isize,
        );
        if prev != 0 {
            OVERLAY_ORIG_WNDPROC.store(prev, Ordering::Release);
            OVERLAY_SUBCLASSED_HWND.store(raw, Ordering::Release);
        }
    }
}

fn is_window_above(candidate: HWND, reference: HWND) -> bool {
    let mut cur = unsafe { GetWindow(reference, GW_HWNDPREV) };
    let mut steps = 0;
    while !cur.is_null() && steps < 64 {
        if cur == candidate {
            return true;
        }
        cur = unsafe { GetWindow(cur, GW_HWNDPREV) };
        steps += 1;
    }
    false
}

type WndProcFn = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// Subclasses the borderless HUD HWND to suppress `WM_NCCALCSIZE`, `WM_NCPAINT`, and
/// `WM_NCACTIVATE` non-client painting. Without this, activating the HUD (e.g. when `popup_menu`
/// calls `SetForegroundWindow` or when a widget input takes focus) causes Win11 DWM / `tao` to
/// paint a 28px translucent white caption strip across `y = 0..28`.
unsafe extern "system" fn hud_frameless_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let orig_raw = HUD_ORIG_WNDPROC.load(Ordering::Acquire);
    match msg {
        WM_NCCALCSIZE if wparam != 0 => return 0,
        WM_NCPAINT => return 0,
        WM_NCACTIVATE => return 1,
        WM_NCDESTROY if orig_raw != 0 => {
            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, orig_raw);
            HUD_SUBCLASSED_HWND.store(0, Ordering::Release);
            HUD_ORIG_WNDPROC.store(0, Ordering::Release);
        }
        _ => {}
    }
    if orig_raw != 0 {
        let orig: WndProcFn = std::mem::transmute(orig_raw);
        CallWindowProcW(Some(orig), hwnd, msg, wparam, lparam)
    } else {
        0
    }
}

fn install_hud_frameless_subclass(hwnd: HWND) {
    let raw = hwnd as isize;
    if HUD_SUBCLASSED_HWND.load(Ordering::Acquire) == raw {
        return;
    }
    unsafe {
        let prev = SetWindowLongPtrW(
            hwnd,
            GWLP_WNDPROC,
            hud_frameless_wndproc as *const () as isize,
        );
        if prev != 0 {
            HUD_ORIG_WNDPROC.store(prev, Ordering::Release);
            HUD_SUBCLASSED_HWND.store(raw, Ordering::Release);
        }
    }
}

/// Converts the frameless HUD into a pure `WS_POPUP` window without `WS_CAPTION`, `WS_SYSMENU`,
/// `WS_THICKFRAME`, `WS_MINIMIZEBOX`, or `WS_MAXIMIZEBOX`, and installs the frameless WndProc
/// subclass so Windows 11 never paints a synthetic light caption strip or stray close `X`.
fn strip_native_caption(hwnd: HWND) {
    install_hud_frameless_subclass(hwnd);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let strip_mask =
            (WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) as isize;
        let stripped = (style & !strip_mask) | (WS_POPUP as isize);
        if stripped != style {
            SetWindowLongPtrW(hwnd, GWL_STYLE, stripped);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS,
            );
        }
    }
}

fn set_window_composition_acrylic(hwnd: HWND, enabled: bool, theme: GlassTheme) {
    let Some(func) = resolve_set_window_composition_attribute() else {
        return;
    };
    let mut policy = if enabled && theme_enables_native_vibrancy(theme) {
        AccentPolicy {
            accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
            accent_flags: ACCENT_FLAG_ENABLE_GRADIENT,
            gradient_color: acrylic_gradient_for_theme(theme),
            animation_id: 0,
        }
    } else {
        AccentPolicy {
            accent_state: ACCENT_DISABLED,
            accent_flags: 0,
            gradient_color: 0,
            animation_id: 0,
        }
    };
    let mut data = WindowCompositionAttribData {
        attrib: WCA_ACCENT_POLICY,
        pv_data: (&mut policy as *mut AccentPolicy).cast(),
        cb_data: std::mem::size_of::<AccentPolicy>(),
    };
    unsafe {
        let _ = func(hwnd, &mut data);
    }
}

/// Enables Windows 10 1903+ / Windows 11 native dark mode for Win32 `#32768` context menus
/// (both the HUD right-click popup and the system tray popup menu) via `uxtheme.dll`
/// `SetPreferredAppMode(ForceDark)` (ordinal 135) + `FlushMenuThemes()` (ordinal 136).
pub fn enable_dark_mode_menus() {
    unsafe {
        let uxtheme = LoadLibraryW(wide_null("uxtheme.dll").as_ptr());
        if uxtheme.is_null() {
            return;
        }
        if let Some(proc) = GetProcAddress(uxtheme, 135usize as *const u8) {
            let set_preferred_app_mode: unsafe extern "system" fn(i32) -> i32 =
                std::mem::transmute(proc);
            // PreferredAppMode::ForceDark = 2
            let _ = set_preferred_app_mode(2);
        }
        if let Some(proc) = GetProcAddress(uxtheme, 136usize as *const u8) {
            let flush_menu_themes: unsafe extern "system" fn() = std::mem::transmute(proc);
            flush_menu_themes();
        }
    }
}

/// Computes physical-pixel `(x, y, width, height)` for the fixed full-envelope Windows HUD HWND,
/// top-centered on `metrics` at `y = origin_y` (flush) or `origin_y + 8` + clamped floating offset.
fn compute_envelope_hud_bounds(
    envelope: &HudEnvelope,
    placement: PlacementMode,
    floating_offset: Option<(f64, f64)>,
    metrics: &MonitorMetrics,
) -> (i32, i32, i32, i32) {
    let scale = metrics.scale_factor.clamp(1.0, 4.0);
    let w_logical = envelope.total_width().min(metrics.width_logical).max(260.0);
    let h_logical = envelope
        .total_height()
        .min(metrics.height_logical)
        .max(120.0);
    let (dx, dy) = match placement {
        PlacementMode::FlushTop => (0.0, 0.0),
        PlacementMode::FloatingTop => HudEnvelope::clamp_floating_offset(metrics, floating_offset),
    };
    let x_logical = metrics.origin_x + (metrics.width_logical - w_logical) / 2.0 + dx;
    let top_gap = match placement {
        PlacementMode::FlushTop => HudEnvelope::FLUSH_TOP_GAP,
        PlacementMode::FloatingTop => HudEnvelope::FLOATING_TOP_GAP,
    };
    let y_logical = metrics.origin_y + top_gap + dy;

    let x_px = (x_logical * scale).round() as i32;
    let y_px = (y_logical * scale).round() as i32;
    let w_px = (w_logical * scale).round().max(1.0) as i32;
    let h_px = (h_logical * scale).round().max(1.0) as i32;
    (x_px, y_px, w_px, h_px)
}

fn cursor_inside_active_rect(
    local_x: f64,
    local_y: f64,
    rect: &ActiveRect,
    buffer_logical: f64,
) -> bool {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return false;
    }
    local_x >= rect.x - buffer_logical
        && local_x < rect.x + rect.width + buffer_logical
        && local_y >= rect.y - buffer_logical
        && local_y < rect.y + rect.height + buffer_logical
}

#[derive(Default)]
struct WindowsWindowInner {
    hwnd: Option<isize>,
    overlay_hwnd: Option<isize>,
    backdrop: Option<Arc<WindowsBackdropHost>>,
    overlay_backdrop: Option<Arc<WindowsBackdropHost>>,
    envelope: HudEnvelope,
    placement: PlacementMode,
    floating_offset: Option<(f64, f64)>,
    glass_theme: GlassTheme,
    region: InteractiveRegionState,
    applied_clip: Option<WindowRegion>,
    last_hud_bounds: Option<(i32, i32, i32, i32)>,
    last_hud_visible: bool,
    last_overlay_visible: bool,
    frontend_synced: bool,
    last_monitor: Option<MonitorMetrics>,
    last_monitor_count: i32,
    hover_cb: Option<HoverCallback>,
    monitor_changed_cb: Option<MonitorChangedCallback>,
}

/// Windows Win32 Dynamic Island controller implementing [`PlatformWindowOps`].
pub struct WindowsWindowController {
    inner: Arc<Mutex<WindowsWindowInner>>,
    tracking_running: Arc<AtomicBool>,
    tracker_thread: Mutex<Option<JoinHandle<()>>>,
}

impl Default for WindowsWindowController {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsWindowController {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(WindowsWindowInner::default())),
            tracking_running: Arc::new(AtomicBool::new(false)),
            tracker_thread: Mutex::new(None),
        }
    }

    fn dpi_scale_for_monitor(hmon: HMONITOR) -> f64 {
        if !hmon.is_null() {
            let mut dpi_x: u32 = 0;
            let mut dpi_y: u32 = 0;
            let hr = unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
            if hr == 0 && dpi_x > 0 {
                return f64::from(dpi_x) / 96.0;
            }
        }
        1.0
    }

    fn dpi_scale_for_hwnd(hwnd: HWND) -> f64 {
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        if !hmon.is_null() {
            let mut dpi_x: u32 = 0;
            let mut dpi_y: u32 = 0;
            let hr = unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
            if hr == 0 && dpi_x > 0 {
                return f64::from(dpi_x) / 96.0;
            }
        }
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            1.0
        } else {
            f64::from(dpi) / 96.0
        }
    }

    fn monitor_metrics_from_hmon(hmon: HMONITOR) -> MonitorMetrics {
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let ok = !hmon.is_null() && unsafe { GetMonitorInfoW(hmon, &mut info) != 0 };
        let scale = Self::dpi_scale_for_monitor(hmon);

        if ok {
            let r = info.rcMonitor;
            let top_work_inset = (f64::from(info.rcWork.top - r.top) / scale).max(0.0);
            MonitorMetrics {
                id: format!("win32-monitor-{}", hmon as usize),
                origin_x: f64::from(r.left) / scale,
                origin_y: f64::from(r.top) / scale,
                width_logical: f64::from(r.right - r.left) / scale,
                height_logical: f64::from(r.bottom - r.top) / scale,
                scale_factor: scale,
                has_hardware_notch: false,
                top_safe_inset: top_work_inset,
                notch_width_logical: 0.0,
                notch_height_logical: 0.0,
            }
        } else {
            MonitorMetrics {
                id: "win32-primary".into(),
                origin_x: 0.0,
                origin_y: 0.0,
                width_logical: 1920.0,
                height_logical: 1080.0,
                scale_factor: scale,
                has_hardware_notch: false,
                top_safe_inset: 0.0,
                notch_width_logical: 0.0,
                notch_height_logical: 0.0,
            }
        }
    }

    fn active_monitor_metrics() -> MonitorMetrics {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        Self::monitor_metrics_from_hmon(hmon)
    }

    fn window_monitor_metrics(hwnd: HWND) -> MonitorMetrics {
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        Self::monitor_metrics_from_hmon(hmon)
    }

    fn apply_envelope_bounds_for_metrics(
        hwnd: HWND,
        envelope: &HudEnvelope,
        placement: PlacementMode,
        floating_offset: Option<(f64, f64)>,
        metrics: &MonitorMetrics,
        bounds_cache: &mut Option<(i32, i32, i32, i32)>,
        force: bool,
    ) -> (i32, i32, i32, i32) {
        let target = compute_envelope_hud_bounds(envelope, placement, floating_offset, metrics);
        if !force && *bounds_cache == Some(target) {
            return target;
        }
        let (x_px, y_px, w_px, h_px) = target;
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        }
        *bounds_cache = Some(target);
        target
    }

    fn apply_envelope_bounds(
        hwnd: HWND,
        envelope: &HudEnvelope,
        placement: PlacementMode,
        floating_offset: Option<(f64, f64)>,
        bounds_cache: &mut Option<(i32, i32, i32, i32)>,
        force: bool,
    ) -> (MonitorMetrics, (i32, i32, i32, i32)) {
        let metrics = Self::active_monitor_metrics();
        let target = Self::apply_envelope_bounds_for_metrics(
            hwnd,
            envelope,
            placement,
            floating_offset,
            &metrics,
            bounds_cache,
            force,
        );
        (metrics, target)
    }

    fn sync_backdrop_rect(
        backdrop: Option<&Arc<WindowsBackdropHost>>,
        rect: &ActiveRect,
        scale: f64,
        theme: GlassTheme,
    ) {
        let Some(host) = backdrop else {
            return;
        };
        let theme = rect.hud_theme(theme);
        let s = scale.clamp(1.0, 4.0) as f32;
        host.update(|b| {
            b.x_px = rect.x as f32 * s;
            b.y_px = rect.y as f32 * s;
            b.w_px = rect.width as f32 * s;
            b.h_px = rect.height as f32 * s;
            b.radius_px = rect.corner_radius as f32 * s;
            b.square_top_corners = rect.square_top_corners;
            b.visible = rect.vibrancy_enabled && theme_enables_native_vibrancy(theme);
            b.theme = theme;
        });
    }

    fn sync_backdrop_bounds(
        backdrop: Option<&Arc<WindowsBackdropHost>>,
        hud_hwnd: isize,
        bounds: (i32, i32, i32, i32),
        rect: &ActiveRect,
        scale: f64,
        theme: GlassTheme,
    ) {
        let Some(host) = backdrop else {
            return;
        };
        let theme = rect.hud_theme(theme);
        let s = scale.clamp(1.0, 4.0) as f32;
        host.update(|b| {
            b.hud_hwnd = hud_hwnd;
            b.window_bounds = bounds;
            b.bounds_gen = b.bounds_gen.wrapping_add(1);
            b.x_px = rect.x as f32 * s;
            b.y_px = rect.y as f32 * s;
            b.w_px = rect.width as f32 * s;
            b.h_px = rect.height as f32 * s;
            b.radius_px = rect.corner_radius as f32 * s;
            b.square_top_corners = rect.square_top_corners;
            b.visible = rect.vibrancy_enabled && theme_enables_native_vibrancy(theme);
            b.theme = theme;
        });
    }

    /// Toggles `WS_EX_TRANSPARENT` directly for cross-process click-through outside the island
    /// without invoking `SetWindowPos(..., SWP_FRAMECHANGED)`, preventing frame flicker.
    fn set_click_through(hwnd: HWND, pass_through: bool) {
        unsafe {
            let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next = if pass_through {
                cur | (WS_EX_TRANSPARENT as isize)
            } else {
                cur & !(WS_EX_TRANSPARENT as isize)
            };
            if next != cur {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            }
        }
    }

    /// Returns `true` when a native menu or popup menu is currently active on the HUD thread
    /// or foreground GUI thread so background hit-testing never deadlocks or dismisses menus.
    fn is_menu_active(hwnd: HWND) -> bool {
        unsafe {
            if !GetMenu(hwnd).is_null() {
                return true;
            }
            let tid = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
            let mut gui: GUITHREADINFO = std::mem::zeroed();
            gui.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            let menu_mask = GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE;
            if tid != 0
                && GetGUIThreadInfo(tid, &mut gui) != 0
                && ((gui.flags & menu_mask) != 0 || !gui.hwndMenuOwner.is_null())
            {
                return true;
            }
            let mut fg_gui: GUITHREADINFO = std::mem::zeroed();
            fg_gui.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if GetGUIThreadInfo(0, &mut fg_gui) != 0
                && ((fg_gui.flags & menu_mask) != 0 || !fg_gui.hwndMenuOwner.is_null())
            {
                return true;
            }
        }
        false
    }

    fn set_ex_style_flag(hwnd: HWND, flag: u32, enable: bool, async_pos: bool) {
        unsafe {
            let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next = if enable {
                cur | (flag as isize)
            } else {
                cur & !(flag as isize)
            };
            if next != cur {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
                let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED;
                if async_pos {
                    flags |= SWP_ASYNCWINDOWPOS;
                }
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
            }
        }
    }

    fn poll_once(inner_arc: &Arc<Mutex<WindowsWindowInner>>, force_emit_if_inside: bool) {
        let (
            hwnd_raw,
            overlay_hwnd_raw,
            rect,
            prev_inside,
            prev_visible,
            prev_overlay_visible,
            frontend_synced,
            cached_scale,
            hover_cb,
            backdrop,
            overlay_backdrop,
        ) = {
            let Ok(guard) = inner_arc.lock() else {
                return;
            };
            let Some(hwnd) = guard.hwnd else {
                return;
            };
            (
                hwnd,
                guard.overlay_hwnd,
                guard.region.rect,
                guard.region.cursor_inside,
                guard.last_hud_visible,
                guard.last_overlay_visible,
                guard.frontend_synced,
                guard
                    .last_monitor
                    .as_ref()
                    .map(|m| m.scale_factor)
                    .unwrap_or(1.0),
                guard.hover_cb.clone(),
                guard.backdrop.clone(),
                guard.overlay_backdrop.clone(),
            )
        };

        // Keep Overlay DirectComposition backdrop visibility synchronized even if a hide/show
        // bypasses WM_SHOWWINDOW.
        let mut overlay_blocks_hud = false;
        let mut cursor = POINT { x: 0, y: 0 };
        let has_cursor = unsafe { GetCursorPos(&mut cursor) != 0 };

        if let Some(ov_raw) = overlay_hwnd_raw {
            let ov_hwnd = ov_raw as HWND;
            let ov_vis = unsafe { IsWindowVisible(ov_hwnd) != 0 };
            if ov_vis != prev_overlay_visible {
                if let Ok(mut guard) = inner_arc.lock() {
                    guard.last_overlay_visible = ov_vis;
                }
                if let Some(ref ov_host) = overlay_backdrop {
                    sync_overlay_backdrop_from_hwnd(ov_hwnd, ov_host);
                }
            }
            if ov_vis && has_cursor {
                let mut ov_rect = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if unsafe { GetWindowRect(ov_hwnd, &mut ov_rect) != 0 }
                    && cursor.x >= ov_rect.left
                    && cursor.x < ov_rect.right
                    && cursor.y >= ov_rect.top
                    && cursor.y < ov_rect.bottom
                    && is_window_above(ov_hwnd, hwnd_raw as HWND)
                {
                    overlay_blocks_hud = true;
                }
            }
        }

        let hwnd = hwnd_raw as HWND;
        let hud_visible = unsafe { IsWindowVisible(hwnd) != 0 };
        if hud_visible != prev_visible {
            if let Ok(mut guard) = inner_arc.lock() {
                guard.last_hud_visible = hud_visible;
                if !hud_visible {
                    guard.region.cursor_inside = false;
                }
            }
            if let Some(ref host) = backdrop {
                host.update(|b| b.hud_visible = hud_visible);
            }
            if !hud_visible {
                Self::set_click_through(hwnd, true);
                if prev_inside {
                    if let Some(cb) = hover_cb {
                        cb(false);
                    }
                }
                return;
            }
        } else if !hud_visible {
            return;
        }

        // Never toggle click-through or fire false hover-exit while a native popup menu is open.
        if Self::is_menu_active(hwnd) {
            return;
        }

        let mut win_rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if !has_cursor || unsafe { GetWindowRect(hwnd, &mut win_rect) == 0 } {
            return;
        }

        let scale = if cached_scale > 0.5 {
            cached_scale.clamp(1.0, 4.0)
        } else {
            Self::dpi_scale_for_hwnd(hwnd).clamp(1.0, 4.0)
        };
        let local_x = f64::from(cursor.x - win_rect.left) / scale;
        let local_y = f64::from(cursor.y - win_rect.top) / scale;
        let buffer_logical = if rect.expanded {
            EXPANDED_HOVER_HYSTERESIS_LOGICAL
        } else {
            0.0
        };
        let inside = !overlay_blocks_hud
            && cursor_inside_active_rect(local_x, local_y, &rect, buffer_logical);

        // Pass clicks straight through to apps/desktop outside the island rect (or behind Overlay).
        Self::set_click_through(hwnd, !inside);

        let should_emit = if !frontend_synced {
            // Wait until the WebView has mounted and subscribed before latching hover-enter,
            // preventing a sticky `cursor_inside = true` when launched under the cursor.
            false
        } else {
            inside != prev_inside || (force_emit_if_inside && inside)
        };

        if inside != prev_inside {
            if let Ok(mut guard) = inner_arc.lock() {
                guard.region.cursor_inside = inside;
            }
        }
        if should_emit {
            if let Some(cb) = hover_cb {
                cb(inside);
            }
        }
    }

    /// Configures the transparent Overlay (`Toprail Palette`) HWND identically to the HUD:
    /// borderless `WS_POPUP` (retaining `WS_THICKFRAME` for smooth resizing) with zero DWM
    /// system backdrop (eliminating Light-Mode milky tint and DWM drag/theme hangs). Real
    /// 24px rounded behind-window Liquid Glass blur is composited by its DirectComposition
    /// `WindowsBackdropHost` sibling directly beneath this HWND.
    fn apply_overlay_transparent_chrome(hwnd: HWND) {
        install_overlay_frameless_subclass(hwnd);
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let strip_mask = (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) as isize;
            let stripped = (style & !strip_mask) | ((WS_POPUP | WS_THICKFRAME) as isize);
            if stripped != style {
                SetWindowLongPtrW(hwnd, GWL_STYLE, stripped);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOACTIVATE
                        | SWP_FRAMECHANGED
                        | SWP_ASYNCWINDOWPOS,
                );
            }
        }
        set_dwm_dark_mode(hwnd);
        set_dwm_border_none(hwnd);
        set_dwm_frame_extended(hwnd, false);
        set_window_composition_acrylic(hwnd, false, GlassTheme::Clear);
        let backdrop: i32 = DWMSBT_NONE;
        let preference: i32 = DWMWCP_DONOTROUND;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&backdrop as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&preference as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    /// Configures the transparent HUD WebView2 HWND to be borderless, unrounded, and free of any
    /// DWM backdrop or caption strip. Real behind-window rounded Acrylic blur is composited by the
    /// dedicated DirectComposition `WindowsBackdropHost` sibling directly beneath this HWND.
    fn apply_hud_transparent_chrome(hwnd: HWND) {
        strip_native_caption(hwnd);
        set_dwm_dark_mode(hwnd);
        set_dwm_border_none(hwnd);
        set_dwm_frame_extended(hwnd, false);
        set_window_composition_acrylic(hwnd, false, GlassTheme::Clear);
        let backdrop: i32 = DWMSBT_NONE;
        let preference: i32 = DWMWCP_DONOTROUND;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&backdrop as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&preference as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    fn check_monitor_changes(inner_arc: &Arc<Mutex<WindowsWindowInner>>) {
        let (
            hwnd_raw,
            envelope,
            placement,
            floating_offset,
            rect,
            glass_theme,
            prev_monitor,
            prev_count,
            cb,
            backdrop,
        ) = {
            let Ok(guard) = inner_arc.lock() else {
                return;
            };
            let Some(hwnd) = guard.hwnd else {
                return;
            };
            (
                hwnd,
                guard.envelope,
                guard.placement,
                guard.floating_offset,
                guard.region.rect,
                guard.glass_theme,
                guard.last_monitor.clone(),
                guard.last_monitor_count,
                guard.monitor_changed_cb.clone(),
                guard.backdrop.clone(),
            )
        };

        let hwnd = hwnd_raw as HWND;
        if Self::is_menu_active(hwnd) {
            return;
        }

        let current_count = unsafe { GetSystemMetrics(SM_CMONITORS) };
        let current_metrics = Self::window_monitor_metrics(hwnd);

        let monitor_changed = prev_count != current_count
            || match prev_monitor.as_ref() {
                None => true,
                Some(prev) => {
                    prev.id != current_metrics.id
                        || (prev.origin_x - current_metrics.origin_x).abs() > 0.5
                        || (prev.origin_y - current_metrics.origin_y).abs() > 0.5
                        || (prev.width_logical - current_metrics.width_logical).abs() > 0.5
                        || (prev.height_logical - current_metrics.height_logical).abs() > 0.5
                        || (prev.scale_factor - current_metrics.scale_factor).abs() > 0.01
                }
            };

        if monitor_changed {
            let mut bounds_cache = None;
            let target = Self::apply_envelope_bounds_for_metrics(
                hwnd,
                &envelope,
                placement,
                floating_offset,
                &current_metrics,
                &mut bounds_cache,
                true,
            );
            Self::apply_hud_transparent_chrome(hwnd);
            Self::sync_backdrop_bounds(
                backdrop.as_ref(),
                hwnd_raw,
                target,
                &rect,
                current_metrics.scale_factor,
                glass_theme,
            );
            if let Ok(mut guard) = inner_arc.lock() {
                guard.last_monitor = Some(current_metrics.clone());
                guard.last_monitor_count = current_count;
                guard.last_hud_bounds = bounds_cache;
            }
            if let Some(callback) = cb {
                callback(current_metrics);
            }
        } else if let Some(ref host) = backdrop {
            host.check_z_order();
        }
    }
}

impl Drop for WindowsWindowController {
    fn drop(&mut self) {
        self.stop_hover_tracking();
        if let Ok(mut slot) = overlay_backdrop_hook().lock() {
            *slot = None;
        }
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(host) = guard.backdrop.take() {
                host.shutdown();
            }
            if let Some(host) = guard.overlay_backdrop.take() {
                host.shutdown();
            }
        }
    }
}

impl PlatformWindowOps for WindowsWindowController {
    fn capability(&self) -> WindowingCapability {
        WindowingCapability::WindowsWin32Topmost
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
        let hwnd_raw = match handle {
            NativeWindowHandle::WindowsHwnd(h) if h != 0 => h,
            _ => {
                return Err(PlatformError::InvalidArgument {
                    detail: "expected_non_zero_windows_hwnd".into(),
                });
            }
        };
        let hwnd = hwnd_raw as HWND;

        enable_dark_mode_menus();

        let base_flags =
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        unsafe {
            let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next = cur | (base_flags as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
        Self::apply_hud_transparent_chrome(hwnd);

        let (mut initial_rect, glass_theme, floating_offset, existing_backdrop) = self
            .inner
            .lock()
            .ok()
            .map(|g| {
                (
                    g.region.rect,
                    g.glass_theme,
                    g.floating_offset,
                    g.backdrop.clone(),
                )
            })
            .unwrap_or((
                InteractiveRegionState::default().rect,
                GlassTheme::Obsidian,
                None,
                None,
            ));

        let mut bounds_cache = None;
        let (metrics, target_bounds) = Self::apply_envelope_bounds(
            hwnd,
            &envelope,
            placement,
            floating_offset,
            &mut bounds_cache,
            true,
        );
        let mon_count = unsafe { GetSystemMetrics(SM_CMONITORS) };

        let win_w_logical = envelope.total_width().min(metrics.width_logical).max(260.0);
        initial_rect.x = ((win_w_logical - initial_rect.width) / 2.0).max(0.0);
        initial_rect.y = 0.0;
        initial_rect.square_top_corners =
            !initial_rect.expanded && matches!(placement, PlacementMode::FlushTop);

        // Limit the topmost window even before the WebView sends its first frame.
        let initial_clip = WindowRegion::hud(&initial_rect, metrics.scale_factor);
        if !initial_clip.apply(hwnd) {
            return Err(PlatformError::Failed {
                detail: "could not restrict the Windows HUD to the island".into(),
            });
        }
        let hud_visible = unsafe { IsWindowVisible(hwnd) != 0 };
        let scale_f32 = metrics.scale_factor.clamp(1.0, 4.0) as f32;
        let backdrop_host = existing_backdrop.or_else(|| {
            let host = WindowsBackdropHost::start(BackdropState {
                hud_hwnd: hwnd_raw,
                window_bounds: target_bounds,
                x_px: initial_rect.x as f32 * scale_f32,
                y_px: initial_rect.y as f32 * scale_f32,
                w_px: initial_rect.width as f32 * scale_f32,
                h_px: initial_rect.height as f32 * scale_f32,
                radius_px: initial_rect.corner_radius as f32 * scale_f32,
                square_top_corners: initial_rect.square_top_corners,
                visible: initial_rect.vibrancy_enabled
                    && theme_enables_native_vibrancy(glass_theme),
                hud_visible,
                theme: glass_theme,
                bounds_gen: 1,
            });
            if host.is_some() {
                tracing::info!("initialized Windows DirectComposition rounded Acrylic backdrop");
            } else {
                tracing::warn!("Windows DirectComposition backdrop unavailable; using CSS glass");
            }
            host.map(Arc::new)
        });

        Self::sync_backdrop_bounds(
            backdrop_host.as_ref(),
            hwnd_raw,
            target_bounds,
            &initial_rect,
            metrics.scale_factor,
            glass_theme,
        );

        if let Ok(mut guard) = self.inner.lock() {
            guard.hwnd = Some(hwnd_raw);
            guard.backdrop = backdrop_host;
            guard.envelope = envelope;
            guard.placement = placement;
            guard.region.rect = initial_rect;
            guard.applied_clip = Some(initial_clip);
            guard.last_monitor = Some(metrics.clone());
            guard.last_monitor_count = mon_count;
            guard.last_hud_bounds = bounds_cache;
            guard.last_hud_visible = hud_visible;
        }
        Ok(metrics)
    }

    fn set_glass_theme(&self, theme: GlassTheme) -> Result<(), PlatformError> {
        let (overlay_hwnd_raw, rect, scale, backdrop, overlay_backdrop) = {
            let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            guard.glass_theme = theme;
            let scale = guard
                .last_monitor
                .as_ref()
                .map(|m| m.scale_factor)
                .unwrap_or(1.0);
            (
                guard.overlay_hwnd,
                guard.region.rect,
                scale,
                guard.backdrop.clone(),
                guard.overlay_backdrop.clone(),
            )
        };

        Self::sync_backdrop_rect(backdrop.as_ref(), &rect, scale, theme);
        if let Some(ref ov_host) = overlay_backdrop {
            ov_host.update(|b| {
                b.theme = theme;
                b.visible = b.hud_visible && theme_enables_native_vibrancy(theme);
            });
            if let Some(h) = overlay_hwnd_raw {
                sync_overlay_backdrop_from_hwnd(h as HWND, ov_host);
            }
        }
        Ok(())
    }

    fn configure_overlay_window(
        &self,
        handle: NativeWindowHandle,
        theme: GlassTheme,
    ) -> Result<(), PlatformError> {
        let hwnd_raw = match handle {
            NativeWindowHandle::WindowsHwnd(h) if h != 0 => h,
            _ => {
                return Err(PlatformError::InvalidArgument {
                    detail: "expected_non_zero_windows_hwnd".into(),
                });
            }
        };
        let hwnd = hwnd_raw as HWND;
        Self::apply_overlay_transparent_chrome(hwnd);

        let existing = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.overlay_backdrop.clone());

        let mut win_rect = RECT {
            left: 0,
            top: 0,
            right: 820,
            bottom: 460,
        };
        unsafe {
            let _ = GetWindowRect(hwnd, &mut win_rect);
        }
        let visible = unsafe { IsWindowVisible(hwnd) != 0 };
        let w_px = (win_rect.right - win_rect.left).max(1);
        let h_px = (win_rect.bottom - win_rect.top).max(1);
        let scale = Self::dpi_scale_for_hwnd(hwnd).clamp(1.0, 4.0) as f32;
        let pad_px = (OVERLAY_SHADOW_PADDING_LOGICAL as f32 * scale).round();
        let radius_px = (OVERLAY_CORNER_RADIUS_LOGICAL as f32 * scale).round();

        let ov_backdrop = existing.or_else(|| {
            WindowsBackdropHost::start(BackdropState {
                hud_hwnd: hwnd_raw,
                window_bounds: (win_rect.left, win_rect.top, w_px, h_px),
                x_px: pad_px,
                y_px: pad_px,
                w_px: (w_px as f32 - pad_px * 2.0).max(1.0),
                h_px: (h_px as f32 - pad_px * 2.0).max(1.0),
                radius_px,
                square_top_corners: false,
                visible: visible && theme_enables_native_vibrancy(theme),
                hud_visible: visible,
                theme,
                bounds_gen: 1,
            })
            .map(Arc::new)
        });

        if let Some(ref host) = ov_backdrop {
            if let Ok(mut slot) = overlay_backdrop_hook().lock() {
                *slot = Some(Arc::clone(host));
            }
            host.update(|b| b.theme = theme);
            sync_overlay_backdrop_from_hwnd(hwnd, host);
        }

        if let Ok(mut guard) = self.inner.lock() {
            guard.overlay_hwnd = Some(hwnd_raw);
            guard.overlay_backdrop = ov_backdrop;
            guard.last_overlay_visible = visible;
            guard.glass_theme = theme;
        }
        Ok(())
    }

    fn activate_and_focus_window(&self, handle: NativeWindowHandle) -> Result<(), PlatformError> {
        let hwnd_raw = match handle {
            NativeWindowHandle::WindowsHwnd(h) if h != 0 => h,
            _ => {
                return Err(PlatformError::InvalidArgument {
                    detail: "expected_non_zero_windows_hwnd".into(),
                });
            }
        };
        let hwnd = hwnd_raw as HWND;

        // Avoid cross-process `AttachThreadInput` — attaching to a busy, elevated, or UWP
        // foreground thread can deadlock the overlay UI thread on Windows.
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
        }

        if let Ok(guard) = self.inner.lock() {
            if guard.overlay_hwnd == Some(hwnd_raw) {
                if let Some(ref ov_host) = guard.overlay_backdrop {
                    sync_overlay_backdrop_from_hwnd(hwnd, ov_host);
                    ov_host.check_z_order();
                }
            }
        }
        Ok(())
    }

    fn update_active_rect(&self, rect: ActiveRect) -> Result<(), PlatformError> {
        let wants_keyboard = rect.wants_keyboard;
        let (first_sync, glass_theme, scale, backdrop, hwnd, applied_clip) = {
            if let Ok(mut guard) = self.inner.lock() {
                let was_synced = guard.frontend_synced;
                guard.frontend_synced = true;
                guard.region.rect = rect;
                let scale = guard
                    .last_monitor
                    .as_ref()
                    .map(|m| m.scale_factor)
                    .unwrap_or(1.0);
                (
                    !was_synced,
                    guard.glass_theme,
                    scale,
                    guard.backdrop.clone(),
                    guard.hwnd,
                    guard.applied_clip,
                )
            } else {
                (false, GlassTheme::Obsidian, 1.0, None, None, None)
            }
        };

        // This command runs on the UI thread, including after monitor/DPI changes.
        // SetWindowRgn sends window messages synchronously: never hold the state lock here.
        if let Some(raw) = hwnd {
            let clip = WindowRegion::hud(&rect, scale);
            if Some(clip) != applied_clip && clip.apply(raw as HWND) {
                if let Ok(mut guard) = self.inner.lock() {
                    guard.applied_clip = Some(clip);
                }
            }
        }
        Self::sync_backdrop_rect(backdrop.as_ref(), &rect, scale, glass_theme);
        Self::poll_once(&self.inner, first_sync);
        self.set_keyboard_focus(wants_keyboard)
    }

    fn set_keyboard_focus(&self, wants_keyboard: bool) -> Result<(), PlatformError> {
        let hwnd_raw = self.inner.lock().ok().and_then(|g| g.hwnd);
        if let Some(h) = hwnd_raw {
            let hwnd = h as HWND;
            Self::set_ex_style_flag(hwnd, WS_EX_NOACTIVATE, !wants_keyboard, true);
            if wants_keyboard {
                unsafe {
                    let _ = SetForegroundWindow(hwnd);
                }
            }
        }
        Ok(())
    }

    fn set_placement(&self, placement: PlacementMode) -> Result<(), PlatformError> {
        let (hwnd_raw, envelope, floating_offset, rect, glass_theme, backdrop) = {
            let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            guard.placement = placement;
            guard.last_hud_bounds = None;
            (
                guard.hwnd,
                guard.envelope,
                guard.floating_offset,
                guard.region.rect,
                guard.glass_theme,
                guard.backdrop.clone(),
            )
        };
        if let Some(h) = hwnd_raw {
            let hwnd = h as HWND;
            let mut bounds_cache = None;
            // Keep the HUD anchored to the monitor it already occupies: the cursor may be on a
            // different screen (mixed-DPI), and placement/theme changes must not teleport it.
            let metrics = Self::window_monitor_metrics(hwnd);
            let target = Self::apply_envelope_bounds_for_metrics(
                hwnd,
                &envelope,
                placement,
                floating_offset,
                &metrics,
                &mut bounds_cache,
                true,
            );
            Self::apply_hud_transparent_chrome(hwnd);
            Self::sync_backdrop_bounds(
                backdrop.as_ref(),
                h,
                target,
                &rect,
                metrics.scale_factor,
                glass_theme,
            );
            let mon_count = unsafe { GetSystemMetrics(SM_CMONITORS) };
            if let Ok(mut guard) = self.inner.lock() {
                guard.last_monitor = Some(metrics);
                guard.last_monitor_count = mon_count;
                guard.last_hud_bounds = bounds_cache;
            }
        }
        Ok(())
    }

    fn set_floating_offset(&self, offset: Option<(f64, f64)>) -> Result<(), PlatformError> {
        let (hwnd_raw, envelope, placement, rect, glass_theme, backdrop) = {
            let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            guard.floating_offset = offset;
            guard.last_hud_bounds = None;
            (
                guard.hwnd,
                guard.envelope,
                guard.placement,
                guard.region.rect,
                guard.glass_theme,
                guard.backdrop.clone(),
            )
        };
        if placement == PlacementMode::FloatingTop {
            if let Some(h) = hwnd_raw {
                let hwnd = h as HWND;
                let mut bounds_cache = None;
                let metrics = Self::window_monitor_metrics(hwnd);
                let target = Self::apply_envelope_bounds_for_metrics(
                    hwnd,
                    &envelope,
                    placement,
                    offset,
                    &metrics,
                    &mut bounds_cache,
                    true,
                );
                Self::sync_backdrop_bounds(
                    backdrop.as_ref(),
                    h,
                    target,
                    &rect,
                    metrics.scale_factor,
                    glass_theme,
                );
                if let Ok(mut guard) = self.inner.lock() {
                    guard.last_hud_bounds = bounds_cache;
                }
            }
        }
        Ok(())
    }

    fn start_hover_tracking(&self, on_hover: HoverCallback) -> Result<(), PlatformError> {
        self.stop_hover_tracking();
        if let Ok(mut guard) = self.inner.lock() {
            guard.hover_cb = Some(on_hover);
        }

        self.tracking_running.store(true, Ordering::SeqCst);
        let running = Arc::clone(&self.tracking_running);
        let inner = Arc::clone(&self.inner);
        let handle = thread::Builder::new()
            .name("toprail-win32-hit-test".into())
            .spawn(move || {
                let mut tick: u32 = 0;
                while running.load(Ordering::Relaxed) {
                    Self::poll_once(&inner, false);
                    tick = tick.wrapping_add(1);
                    if tick % MONITOR_CHECK_INTERVAL_TICKS == 0 {
                        Self::check_monitor_changes(&inner);
                    }
                    thread::sleep(Duration::from_millis(POLL_INTERVAL_MS));
                }
            })
            .map_err(PlatformError::Io)?;

        if let Ok(mut slot) = self.tracker_thread.lock() {
            *slot = Some(handle);
        }
        Ok(())
    }

    fn stop_hover_tracking(&self) {
        self.tracking_running.store(false, Ordering::SeqCst);
        if let Ok(mut slot) = self.tracker_thread.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
        if let Ok(mut guard) = self.inner.lock() {
            guard.hover_cb = None;
        }
    }

    fn set_monitor_changed_callback(&self, cb: Option<MonitorChangedCallback>) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.monitor_changed_cb = cb;
        }
    }

    fn reposition_hud_window(&self) -> Result<Option<MonitorMetrics>, PlatformError> {
        let (hwnd_raw, envelope, placement, floating_offset, rect, glass_theme, cb, backdrop) = {
            let guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            (
                guard.hwnd,
                guard.envelope,
                guard.placement,
                guard.floating_offset,
                guard.region.rect,
                guard.glass_theme,
                guard.monitor_changed_cb.clone(),
                guard.backdrop.clone(),
            )
        };
        let Some(h) = hwnd_raw else {
            return Ok(self.current_monitor_metrics());
        };
        let hwnd = h as HWND;
        let mut bounds_cache = None;
        // Reposition relative to the monitor the HUD is already on, not wherever the pointer
        // happens to be (the pointer may sit on a mixed-DPI second monitor).
        let metrics = Self::window_monitor_metrics(hwnd);
        let target = Self::apply_envelope_bounds_for_metrics(
            hwnd,
            &envelope,
            placement,
            floating_offset,
            &metrics,
            &mut bounds_cache,
            true,
        );
        let mon_count = unsafe { GetSystemMetrics(SM_CMONITORS) };
        Self::apply_hud_transparent_chrome(hwnd);
        Self::sync_backdrop_bounds(
            backdrop.as_ref(),
            h,
            target,
            &rect,
            metrics.scale_factor,
            glass_theme,
        );
        if let Ok(mut guard) = self.inner.lock() {
            guard.last_monitor = Some(metrics.clone());
            guard.last_monitor_count = mon_count;
            guard.last_hud_bounds = bounds_cache;
        }
        if let Some(callback) = cb {
            callback(metrics.clone());
        }
        Ok(Some(metrics))
    }

    fn current_monitor_metrics(&self) -> Option<MonitorMetrics> {
        self.inner.lock().ok().and_then(|g| g.last_monitor.clone())
    }
}

// ============================================================================
// Clipboard Concealment & Pure Win32 UTF-16LE Clipboard I/O (Windows)
// ============================================================================

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Result<Self, PlatformError> {
        for attempt in 0..6 {
            if unsafe { OpenClipboard(std::ptr::null_mut()) != 0 } {
                return Ok(Self);
            }
            if attempt < 5 {
                thread::sleep(Duration::from_millis(5));
            }
        }
        Err(PlatformError::Failed {
            detail: "windows_open_clipboard_failed".into(),
        })
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Inspects Win32 clipboard concealment formats BEFORE reading clipboard string data.
pub fn inspect_clipboard_concealment() -> ClipboardInspection {
    let exclude_fmt = unsafe {
        RegisterClipboardFormatW(wide_null("ExcludeClipboardContentFromMonitorProcessing").as_ptr())
    };
    let history_fmt =
        unsafe { RegisterClipboardFormatW(wide_null("CanIncludeInClipboardHistory").as_ptr()) };

    let mut is_concealed = false;
    let mut matched_marker = None;

    if exclude_fmt != 0 && unsafe { IsClipboardFormatAvailable(exclude_fmt) != 0 } {
        is_concealed = true;
        matched_marker = Some("ExcludeClipboardContentFromMonitorProcessing".into());
    } else if history_fmt != 0 && unsafe { IsClipboardFormatAvailable(history_fmt) != 0 } {
        if let Ok(_guard) = ClipboardGuard::open() {
            unsafe {
                let handle = GetClipboardData(history_fmt);
                if !handle.is_null() {
                    let size = GlobalSize(handle);
                    let ptr = GlobalLock(handle);
                    if !ptr.is_null() {
                        if size >= std::mem::size_of::<u32>() {
                            let val = *(ptr as *const u32);
                            if val == 0 {
                                is_concealed = true;
                                matched_marker = Some("CanIncludeInClipboardHistory=0".into());
                            }
                        }
                        let _ = GlobalUnlock(handle);
                    }
                }
            }
        }
    }

    ClipboardInspection {
        is_concealed,
        is_transient: SELECTION_CAPTURE_IN_FLIGHT.load(Ordering::SeqCst),
        source_app: frontmost_app_name(),
        matched_marker,
    }
}

pub fn clipboard_change_count() -> Option<i64> {
    Some(i64::from(unsafe { GetClipboardSequenceNumber() }))
}

/// Reads plain text from the Win32 clipboard via native `CF_UNICODETEXT` (UTF-16LE).
/// Zero subprocesses, <0.1ms latency, lossless Unicode/CJK/emoji fidelity.
pub fn read_clipboard_text() -> Result<Option<String>, PlatformError> {
    let fmt = u32::from(CF_UNICODETEXT);
    if unsafe { IsClipboardFormatAvailable(fmt) == 0 } {
        return Ok(None);
    }

    let _guard = ClipboardGuard::open()?;
    let handle = unsafe { GetClipboardData(fmt) };
    if handle.is_null() {
        return Ok(None);
    }

    let ptr = unsafe { GlobalLock(handle) } as *const u16;
    if ptr.is_null() {
        return Ok(None);
    }

    let text = unsafe {
        let max_units = GlobalSize(handle) / std::mem::size_of::<u16>();
        let raw_slice = std::slice::from_raw_parts(ptr, max_units);
        let len = raw_slice.iter().position(|&c| c == 0).unwrap_or(max_units);
        String::from_utf16_lossy(&raw_slice[..len])
    };
    unsafe {
        let _ = GlobalUnlock(handle);
    }

    if text.is_empty() {
        Ok(None)
    } else {
        Ok(Some(text))
    }
}

/// Writes plain UTF-8 text to the Win32 clipboard via native `CF_UNICODETEXT` (UTF-16LE).
pub fn write_clipboard_text(text: &str) -> Result<(), PlatformError> {
    let wide = wide_null(text);
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    let _guard = ClipboardGuard::open()?;
    if unsafe { EmptyClipboard() == 0 } {
        return Err(PlatformError::Failed {
            detail: "windows_empty_clipboard_failed".into(),
        });
    }

    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) };
    if hmem.is_null() {
        return Err(PlatformError::Failed {
            detail: "windows_global_alloc_failed".into(),
        });
    }

    let dst = unsafe { GlobalLock(hmem) } as *mut u16;
    if dst.is_null() {
        unsafe {
            let _ = GlobalFree(hmem);
        }
        return Err(PlatformError::Failed {
            detail: "windows_global_lock_failed".into(),
        });
    }

    unsafe {
        std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
        let _ = GlobalUnlock(hmem);
    }

    let res = unsafe { SetClipboardData(u32::from(CF_UNICODETEXT), hmem) };
    if res.is_null() {
        // Ownership only transfers to Windows when SetClipboardData succeeds.
        unsafe {
            let _ = GlobalFree(hmem);
        }
        return Err(PlatformError::Failed {
            detail: "windows_set_clipboard_data_failed".into(),
        });
    }

    Ok(())
}

// ============================================================================
// Selection Capture (`Alt+D`) & Local WinRT Screenshot OCR (`Alt+S`)
// ============================================================================

fn key_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if key_up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Reads currently selected text from the active Windows application by temporarily releasing
/// `Alt` modifiers, synthesizing `Ctrl+C` via Win32 `SendInput`, polling `GetClipboardSequenceNumber`
/// up to 250ms, reading `CF_UNICODETEXT`, and restoring the previous clipboard text.
///
/// Returns `None` gracefully when the clipboard sequence number does not change so callers can
/// fall back to the existing clipboard text.
pub fn read_selected_text_if_trusted() -> Option<String> {
    struct SelectionCaptureGuard;
    impl Drop for SelectionCaptureGuard {
        fn drop(&mut self) {
            SELECTION_CAPTURE_IN_FLIGHT.store(false, Ordering::SeqCst);
        }
    }
    SELECTION_CAPTURE_IN_FLIGHT.store(true, Ordering::SeqCst);
    let _capture_guard = SelectionCaptureGuard;

    let prev_clip = read_clipboard_text().ok().flatten();
    let before_seq = unsafe { GetClipboardSequenceNumber() };

    // Press Ctrl BEFORE releasing Alt so the active app never interprets the Alt keyup as a
    // standalone Alt-tap that steals focus into its menu bar (RegisterHotKey swallows the 'D').
    let prime_ctrl_release_alt = [
        key_input(VK_CONTROL, false),
        key_input(VK_LMENU, true),
        key_input(VK_RMENU, true),
        key_input(VK_MENU, true),
    ];
    unsafe {
        let _ = SendInput(
            prime_ctrl_release_alt.len() as u32,
            prime_ctrl_release_alt.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
    thread::sleep(Duration::from_millis(20));

    let tap_c_release_ctrl = [
        key_input(VK_C, false),
        key_input(VK_C, true),
        key_input(VK_CONTROL, true),
    ];
    let sent = unsafe {
        SendInput(
            tap_c_release_ctrl.len() as u32,
            tap_c_release_ctrl.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent == 0 {
        return None;
    }

    let mut changed = false;
    for _ in 0..25 {
        thread::sleep(Duration::from_millis(10));
        if unsafe { GetClipboardSequenceNumber() } != before_seq {
            changed = true;
            break;
        }
    }

    if !changed {
        return None;
    }

    let selected = read_clipboard_text().ok().flatten();
    if let Some(prev) = prev_clip {
        let _ = write_clipboard_text(&prev);
    }
    selected.filter(|s| !s.trim().is_empty())
}

const WINDOWS_SCREENSHOT_OCR_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class ToprailDpiHelper {
    [DllImport("user32.dll")]
    public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")]
    public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    public static void Enable() {
        try {
            if (!SetProcessDpiAwarenessContext(new IntPtr(-4))) {
                SetProcessDPIAware();
            }
        } catch {
            try { SetProcessDPIAware(); } catch { }
        }
    }
}
"@
[ToprailDpiHelper]::Enable()

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Runtime.WindowsRuntime

$vs = [System.Windows.Forms.SystemInformation]::VirtualScreen
if ($vs.Width -le 0 -or $vs.Height -le 0) { exit 0 }

$screenBmp = New-Object System.Drawing.Bitmap($vs.Width, $vs.Height, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$screenGfx = [System.Drawing.Graphics]::FromImage($screenBmp)
$cropBmp = $null
$ms = $null

try {
    $screenGfx.CopyFromScreen($vs.Left, $vs.Top, 0, 0, (New-Object System.Drawing.Size($vs.Width, $vs.Height)))

    $form = New-Object System.Windows.Forms.Form
    $form.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::None
    $form.StartPosition = [System.Windows.Forms.FormStartPosition]::Manual
    $form.Bounds = $vs
    $form.TopMost = $true
    $form.ShowInTaskbar = $false
    $form.KeyPreview = $true
    $form.Cursor = [System.Windows.Forms.Cursors]::Cross
    $prop = $form.GetType().GetProperty('DoubleBuffered', [System.Reflection.BindingFlags]'Instance,NonPublic')
    if ($null -ne $prop) { $prop.SetValue($form, $true, $null) }

    $state = [hashtable]::Synchronized(@{
        Dragging = $false
        Cancelled = $true
        StartX = 0
        StartY = 0
        CurX = 0
        CurY = 0
        Rect = [System.Drawing.Rectangle]::Empty
    })

    $dimBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(110, 0, 0, 0))
    $borderPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(240, 56, 189, 248), 2)

    $form.Add_Shown({
        $form.Activate()
        $form.BringToFront()
    })

    $form.Add_KeyDown({
        param($s, $e)
        if ($e.KeyCode -eq [System.Windows.Forms.Keys]::Escape) {
            $state.Cancelled = $true
            $form.Close()
        }
    })

    $form.Add_MouseDown({
        param($s, $e)
        if ($e.Button -eq [System.Windows.Forms.MouseButtons]::Right) {
            $state.Cancelled = $true
            $form.Close()
            return
        }
        if ($e.Button -eq [System.Windows.Forms.MouseButtons]::Left) {
            $state.Dragging = $true
            $state.StartX = $e.X
            $state.StartY = $e.Y
            $state.CurX = $e.X
            $state.CurY = $e.Y
            $form.Invalidate()
        }
    })

    $form.Add_MouseMove({
        param($s, $e)
        if ($state.Dragging) {
            $state.CurX = $e.X
            $state.CurY = $e.Y
            $form.Invalidate()
        }
    })

    $form.Add_MouseUp({
        param($s, $e)
        if ($state.Dragging -and $e.Button -eq [System.Windows.Forms.MouseButtons]::Left) {
            $state.Dragging = $false
            $x = [Math]::Min($state.StartX, $e.X)
            $y = [Math]::Min($state.StartY, $e.Y)
            $w = [Math]::Abs($e.X - $state.StartX)
            $h = [Math]::Abs($e.Y - $state.StartY)
            if ($w -ge 4 -and $h -ge 4) {
                $state.Rect = New-Object System.Drawing.Rectangle($x, $y, $w, $h)
                $state.Cancelled = $false
            }
            $form.Close()
        }
    })

    $form.Add_Paint({
        param($s, $e)
        $g = $e.Graphics
        $g.DrawImage($screenBmp, 0, 0)
        $g.FillRectangle($dimBrush, 0, 0, $vs.Width, $vs.Height)
        if ($state.Dragging) {
            $x = [Math]::Min($state.StartX, $state.CurX)
            $y = [Math]::Min($state.StartY, $state.CurY)
            $w = [Math]::Abs($state.CurX - $state.StartX)
            $h = [Math]::Abs($state.CurY - $state.StartY)
            if ($w -gt 1 -and $h -gt 1) {
                $r = New-Object System.Drawing.Rectangle($x, $y, $w, $h)
                $g.DrawImage($screenBmp, $r, $r, [System.Drawing.GraphicsUnit]::Pixel)
                $g.DrawRectangle($borderPen, $r)
            }
        }
    })

    [void]$form.ShowDialog()
    $dimBrush.Dispose()
    $borderPen.Dispose()
    $form.Dispose()

    if ($state.Cancelled -or $state.Rect.Width -lt 4 -or $state.Rect.Height -lt 4) {
        exit 0
    }

    $sel = $state.Rect
    $selX = [Math]::Max(0, [Math]::Min($sel.X, $screenBmp.Width - 1))
    $selY = [Math]::Max(0, [Math]::Min($sel.Y, $screenBmp.Height - 1))
    $selW = [Math]::Min($sel.Width, $screenBmp.Width - $selX)
    $selH = [Math]::Min($sel.Height, $screenBmp.Height - $selY)
    if ($selW -lt 4 -or $selH -lt 4) { exit 0 }

    $cropRect = New-Object System.Drawing.Rectangle($selX, $selY, $selW, $selH)
    $cropBmp = $screenBmp.Clone($cropRect, $screenBmp.PixelFormat)
    $ms = New-Object System.IO.MemoryStream
    $cropBmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $ms.Position = 0

    [void][Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics.Imaging, ContentType=WindowsRuntime]
    [void][Windows.Graphics.Imaging.SoftwareBitmap, Windows.Graphics.Imaging, ContentType=WindowsRuntime]
    [void][Windows.Media.Ocr.OcrEngine, Windows.Media.Ocr, ContentType=WindowsRuntime]
    [void][Windows.Media.Ocr.OcrResult, Windows.Media.Ocr, ContentType=WindowsRuntime]
    [void][Windows.Globalization.Language, Windows.Globalization, ContentType=WindowsRuntime]

    $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
        $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
    })[0]

    function Await-WinRt($WinRtTask, $ResultType) {
        $asTask = $asTaskGeneric.MakeGenericMethod($ResultType)
        $netTask = $asTask.Invoke($null, @($WinRtTask))
        $netTask.Wait(-1) | Out-Null
        return $netTask.Result
    }

    $ras = [System.IO.WindowsRuntimeStreamExtensions]::AsRandomAccessStream($ms)
    $decoder = Await-WinRt ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($ras)) ([Windows.Graphics.Imaging.BitmapDecoder])
    $softwareBitmap = Await-WinRt ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])

    $ocrEngine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
    if ($null -eq $ocrEngine) {
        $ocrEngine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage([Windows.Globalization.Language]::new('en-US'))
    }
    if ($null -eq $ocrEngine) { exit 0 }

    $ocrResult = Await-WinRt ($ocrEngine.RecognizeAsync($softwareBitmap)) ([Windows.Media.Ocr.OcrResult])
    if ($null -ne $ocrResult -and $ocrResult.Lines.Count -gt 0) {
        $lines = @()
        foreach ($line in $ocrResult.Lines) {
            $t = $line.Text
            if (-not [string]::IsNullOrWhiteSpace($t)) { $lines += $t.Trim() }
        }
        $joined = ($lines -join "`n").Trim()
        if ($joined.Length -gt 0) {
            [Console]::Out.Write($joined)
        }
    }
} finally {
    if ($null -ne $ms) { $ms.Dispose() }
    if ($null -ne $cropBmp) { $cropBmp.Dispose() }
    if ($null -ne $screenGfx) { $screenGfx.Dispose() }
    if ($null -ne $screenBmp) { $screenBmp.Dispose() }
}
"#;

/// Interactively selects a screen region via a DPI-aware virtual-screen crosshair overlay and
/// runs 100% local on-device WinRT OCR (`Windows.Media.Ocr.OcrEngine`).
/// Returns `Ok(None)` cleanly when cancelled with `Esc`/right-click or when no text is detected.
pub fn capture_screen_ocr_text() -> Result<Option<String>, PlatformError> {
    let out = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            WINDOWS_SCREENSHOT_OCR_SCRIPT,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(PlatformError::Io)?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(PlatformError::Failed {
            detail: if stderr.is_empty() {
                "windows_screenshot_ocr_failed".into()
            } else {
                format!("windows_screenshot_ocr_failed:{stderr}")
            },
        });
    }

    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() {
        Ok(None)
    } else {
        Ok(Some(text))
    }
}

pub fn frontmost_app_name() -> Option<String> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return None;
    }
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == 0 {
        return None;
    }
    process_exe_name(pid)
}

fn process_exe_name(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) != 0 };
    unsafe {
        CloseHandle(handle);
    }
    if !ok || len == 0 {
        return None;
    }
    let path = OsString::from_wide(&buf[..len as usize])
        .to_string_lossy()
        .into_owned();
    path.rsplit(['\\', '/']).next().map(str::to_string)
}

// ============================================================================
// Process Tree & Terminal Focusing (Windows)
// ============================================================================

pub fn walk_parent_pids_windows(start_pid: u32, max_depth: usize) -> Vec<u32> {
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap.is_null() || snap == INVALID_HANDLE_VALUE {
        return vec![start_pid];
    }

    let mut parent_map = std::collections::HashMap::new();
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

    if unsafe { Process32FirstW(snap, &mut entry) != 0 } {
        loop {
            parent_map.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            if unsafe { Process32NextW(snap, &mut entry) == 0 } {
                break;
            }
        }
    }
    unsafe {
        CloseHandle(snap);
    }

    let mut chain = Vec::new();
    let mut current = start_pid;
    for _ in 0..max_depth {
        if current == 0 {
            break;
        }
        chain.push(current);
        match parent_map.get(&current).copied() {
            Some(ppid) if ppid != 0 && ppid != current => current = ppid,
            _ => break,
        }
    }
    chain
}

struct EnumTarget {
    target_pid: u32,
    found_hwnd: HWND,
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam as *mut EnumTarget);
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == state.target_pid {
        state.found_hwnd = hwnd;
        return 0;
    }
    1
}

pub fn focus_session_terminal_windows(pid: Option<u32>) -> Result<(), PlatformError> {
    let Some(target_pid) = pid.filter(|p| *p > 0) else {
        return Err(PlatformError::InvalidArgument {
            detail: "missing_session_pid".into(),
        });
    };

    for candidate in walk_parent_pids_windows(target_pid, 16) {
        let mut ctx = EnumTarget {
            target_pid: candidate,
            found_hwnd: std::ptr::null_mut(),
        };
        unsafe {
            EnumWindows(
                Some(enum_window_proc),
                (&mut ctx as *mut EnumTarget) as LPARAM,
            );
        }
        if !ctx.found_hwnd.is_null() {
            unsafe {
                if IsIconic(ctx.found_hwnd) != 0 {
                    ShowWindow(ctx.found_hwnd, SW_RESTORE);
                }
                SetForegroundWindow(ctx.found_hwnd);
            }
            return Ok(());
        }
    }

    Err(PlatformError::Failed {
        detail: "host_terminal_window_not_found".into(),
    })
}

// ============================================================================
// Built-in Role Launcher (Windows)
// ============================================================================

/// Launches a file, `.lnk` shortcut, UWP alias (`wt.exe`), UAC-elevated app (`taskmgr.exe`),
/// directory, or URL via Win32 `ShellExecuteW` with `SW_SHOWNORMAL`.
pub fn shell_execute_open(
    target: &str,
    params: Option<&str>,
    cwd: Option<&str>,
) -> Result<(), PlatformError> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let verb_w = to_wide("open");
    let target_w = to_wide(target);
    let params_w = params.filter(|p| !p.is_empty()).map(to_wide);
    let cwd_w = cwd.filter(|c| !c.is_empty()).map(to_wide);

    // SAFETY: All wide strings are NUL-terminated and live for the duration of the call.
    let ret = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb_w.as_ptr(),
            target_w.as_ptr(),
            params_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            cwd_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    if (ret as isize) <= 32 {
        return Err(PlatformError::Io(std::io::Error::other(format!(
            "ShellExecuteW failed with code {} for target '{target}'",
            ret as isize
        ))));
    }
    Ok(())
}

pub fn resolve_builtin_role(role: BuiltinAppRole) -> Option<SpawnSpec> {
    let (program, args) = match role {
        BuiltinAppRole::Terminal => {
            if which::which("wt.exe").is_ok() {
                ("wt.exe", Vec::new())
            } else if which::which("pwsh.exe").is_ok() {
                ("pwsh.exe", Vec::new())
            } else {
                ("powershell.exe", Vec::new())
            }
        }
        BuiltinAppRole::FileManager => ("explorer.exe", Vec::new()),
        BuiltinAppRole::Browser => ("https://github.com", Vec::new()),
        BuiltinAppRole::SystemMonitor => ("taskmgr.exe", Vec::new()),
        BuiltinAppRole::Editor => {
            if which::which("cursor.cmd").is_ok() {
                ("cursor.cmd", Vec::new())
            } else if which::which("code.cmd").is_ok() {
                ("code.cmd", Vec::new())
            } else if which::which("zed.exe").is_ok() {
                ("zed.exe", Vec::new())
            } else {
                ("notepad.exe", Vec::new())
            }
        }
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
    fn abgr_encodes_non_zero_alpha_for_all_five_glass_themes() {
        let obsidian = acrylic_gradient_for_theme(GlassTheme::Obsidian);
        let frosted = acrylic_gradient_for_theme(GlassTheme::Frosted);
        let light = acrylic_gradient_for_theme(GlassTheme::Light);
        let clear = acrylic_gradient_for_theme(GlassTheme::Clear);
        let pure_black = acrylic_gradient_for_theme(GlassTheme::PureBlack);

        let all = [obsidian, frosted, light, clear, pure_black];
        for gradient in all {
            assert!(gradient >> 24 > 0, "Acrylic alpha must be non-zero");
        }
        assert_eq!(obsidian, abgr(0xB8, 12, 14, 20));
        assert_eq!(obsidian, 0xB8_14_0E_0C);
        assert_eq!(frosted, abgr(0x78, 24, 28, 40));
        assert_eq!(light, abgr(0xCC, 244, 247, 252));
        assert_eq!(clear, abgr(0x40, 8, 10, 14));
        assert_eq!(pure_black, abgr(0xF0, 4, 5, 8));
        assert_ne!(obsidian, frosted);
        assert_ne!(light, frosted);
        assert_ne!(pure_black, clear);
    }

    #[test]
    fn native_vibrancy_enabled_only_for_blurred_glass_themes() {
        assert!(theme_enables_native_vibrancy(GlassTheme::Obsidian));
        assert!(theme_enables_native_vibrancy(GlassTheme::Frosted));
        assert!(theme_enables_native_vibrancy(GlassTheme::Light));
        assert!(!theme_enables_native_vibrancy(GlassTheme::Clear));
        assert!(!theme_enables_native_vibrancy(GlassTheme::PureBlack));
    }

    #[test]
    fn envelope_hud_bounds_top_center_and_scale_with_dpi() {
        let env = HudEnvelope::default(); // total_width = 1768, total_height = 396
        let monitor = MonitorMetrics {
            id: "mon-1".into(),
            origin_x: 0.0,
            origin_y: 0.0,
            width_logical: 2048.0,
            height_logical: 1152.0,
            scale_factor: 1.25,
            has_hardware_notch: false,
            top_safe_inset: 0.0,
            notch_width_logical: 0.0,
            notch_height_logical: 0.0,
        };
        // x_logical = (2048 - 1768) / 2 = 140 -> * 1.25 = 175
        // w_px = 1768 * 1.25 = 2210, h_px = 396 * 1.25 = 495
        assert_eq!(
            compute_envelope_hud_bounds(&env, PlacementMode::FlushTop, None, &monitor),
            (175, 0, 2210, 495)
        );
        // Floating top offset = 4 logical -> 5 physical
        assert_eq!(
            compute_envelope_hud_bounds(&env, PlacementMode::FloatingTop, None, &monitor),
            (175, 5, 2210, 495)
        );
        // Floating custom offset (+80, +40) logical -> (+100, +50) physical
        assert_eq!(
            compute_envelope_hud_bounds(
                &env,
                PlacementMode::FloatingTop,
                Some((80.0, 40.0)),
                &monitor
            ),
            (275, 55, 2210, 495)
        );

        let narrow = MonitorMetrics {
            id: "mon-narrow".into(),
            origin_x: 0.0,
            origin_y: 0.0,
            width_logical: 1280.0,
            height_logical: 720.0,
            scale_factor: 1.5,
            has_hardware_notch: false,
            top_safe_inset: 0.0,
            notch_width_logical: 0.0,
            notch_height_logical: 0.0,
        };
        // Clamps to monitor width 1280 -> x = 0, w_px = 1920, h_px = 594
        assert_eq!(
            compute_envelope_hud_bounds(&env, PlacementMode::FlushTop, None, &narrow),
            (0, 0, 1920, 594)
        );

        let expanded = ActiveRect {
            x: 244.0,
            y: 0.0,
            width: 1280.0,
            height: 182.0,
            wants_keyboard: false,
            expanded: true,
            corner_radius: 24.0,
            top_ear_radius: 0.0,
            square_top_corners: false,
            vibrancy_enabled: true,
            collapsed_theme: None,
        };
        assert!(cursor_inside_active_rect(300.0, 20.0, &expanded, 0.0));
        assert!(!cursor_inside_active_rect(240.0, 20.0, &expanded, 0.0));
        assert!(cursor_inside_active_rect(240.0, 20.0, &expanded, 6.0));
        assert!(!cursor_inside_active_rect(300.0, 200.0, &expanded, 6.0));
    }
}
