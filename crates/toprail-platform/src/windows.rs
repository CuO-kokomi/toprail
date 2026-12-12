//! Windows platform integration:
//! - Win32 `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED` with dynamic keyboard gating
//! - Tightly-sized HUD HWND matching the active Dynamic Island bounds (zero giant Acrylic blur envelope)
//! - Multi-monitor top-center `y = 0` positioning with per-monitor `GetDpiForMonitor` awareness
//! - Lightweight 30Hz `GetCursorPos` vs `GetWindowRect` hover & monitor-change callbacks
//! - Win32 `DwmSetWindowAttribute(DWMWA_WINDOW_CORNER_PREFERENCE)` rounded overlay corners & `AttachThreadInput` focus
//! - Safe Win32 `GlobalLock`/`GlobalUnlock` `CF_UNICODETEXT` clipboard I/O & concealment guard (zero subprocesses)
//! - Native Windows 10/11 local offline OCR (`Windows.Media.Ocr.OcrEngine`) & `SendInput` Ctrl+C selection capture
//! - ToolHelp32 PPID walker + `EnumWindows` / `SetForegroundWindow` terminal focus

use std::ffi::{c_void, OsString};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use toprail_core::{ActiveRect, BuiltinAppRole, GlassTheme, PlacementMode, SpawnSpec};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, GlobalFree, BOOL, HWND, INVALID_HANDLE_VALUE, LPARAM, POINT, RECT,
};
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, GetMonitorInfoW, MonitorFromPoint,
    MonitorFromWindow, SetWindowRgn, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, RGN_OR,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, SetFocus, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_C, VK_CONTROL, VK_LMENU, VK_MENU, VK_RMENU,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, GetCursorPos,
    GetForegroundWindow, GetGUIThreadInfo, GetMenu, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, RegisterClassExW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, GUITHREADINFO,
    GUI_INMENUMODE, GUI_POPUPMENUMODE, GUI_SYSTEMMENUMODE, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST,
    SM_CMONITORS, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, WNDCLASSEXW, WS_CAPTION, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_SYSMENU,
};

use crate::clipboard_guard::ClipboardInspection;
use crate::windowing::{
    FallbackMode, HoverCallback, HudEnvelope, InteractiveRegionState, MonitorChangedCallback,
    MonitorMetrics, NativeWindowHandle, PlatformWindowOps,
};
use crate::{PlatformError, WindowingCapability};

const POLL_INTERVAL_MS: u64 = 33; // ~30 Hz
const MONITOR_CHECK_INTERVAL_TICKS: u32 = 15; // ~500 ms
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FLOATING_TOP_GAP_LOGICAL: f64 = 10.0;
const EXPANDED_HOVER_HYSTERESIS_LOGICAL: f64 = 4.0;
const MIN_HUD_WIDTH_LOGICAL: f64 = 120.0;
const MIN_HUD_HEIGHT_LOGICAL: f64 = 30.0;

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
const ACCENT_FLAG_ENABLE_GRADIENT: u32 = 2;

const GLASS_LAYER_CLASS: &str = "ToprailGlassLayer";
const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;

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
        GlassTheme::Frosted => abgr(0x78, 24, 28, 40),
        // Clear never enables native Acrylic; this tint is only a defensive fallback.
        GlassTheme::Clear => abgr(0x40, 8, 10, 14),
    }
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

/// Shapes the separate Acrylic layer to the island's silhouette. DWM's own corner preference
/// only rounds by a fixed ~8px and cannot follow the island's 17/24pt CSS radius, so the layer is
/// clipped with a GDI region instead; it never clips the HUD's WebView2, so CSS corners and their
/// spring animation stay pixel-identical to macOS. The region is in physical layer pixels and
/// tracks every resize.
fn apply_glass_window_region(hwnd: HWND, rect: &ActiveRect, w_px: i32, h_px: i32, scale: f64) {
    if w_px < 2 || h_px < 2 {
        return;
    }
    let radius_px = (rect.corner_radius.max(0.0) * scale.clamp(1.0, 4.0)).round() as i32;
    let radius_px = radius_px.clamp(0, w_px.min(h_px) / 2);
    if radius_px <= 0 {
        unsafe {
            let _ = SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
        }
        return;
    }

    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, w_px + 1, h_px + 1, radius_px * 2, radius_px * 2);
        if rgn.is_null() {
            return;
        }
        if rect.square_top_corners {
            // Keep the flush-top edge squared: OR a full-width strip over the top rounding.
            let top = CreateRectRgn(0, 0, w_px + 1, radius_px + 1);
            if !top.is_null() {
                let _ = CombineRgn(rgn, rgn, top, RGN_OR);
                let _ = DeleteObject(top);
            }
        }
        if SetWindowRgn(hwnd, rgn, 1) == 0 {
            // Ownership only transfers to the window when SetWindowRgn succeeds.
            let _ = DeleteObject(rgn);
        }
    }
}

/// Registers the brush-less window class used for the Acrylic layer. A plain `STATIC` control
/// paints its white background as soon as the app's message loop dispatches `WM_PAINT`, which
/// hides the accent-policy blur; this class has no background brush and defers to
/// `DefWindowProcW`, leaving the Acrylic surface visible.
fn register_glass_layer_class() -> bool {
    static STATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    match STATE.load(Ordering::Acquire) {
        1 => true,
        2 => false,
        _ => {
            let class_name = wide_null(GLASS_LAYER_CLASS);
            let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
            let mut wc: WNDCLASSEXW = unsafe { std::mem::zeroed() };
            wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
            wc.lpfnWndProc = Some(DefWindowProcW);
            wc.hInstance = instance;
            wc.lpszClassName = class_name.as_ptr();
            let atom = unsafe { RegisterClassExW(&wc) };
            let ok = atom != 0 || unsafe { GetLastError() } == ERROR_CLASS_ALREADY_EXISTS;
            STATE.store(if ok { 1 } else { 2 }, Ordering::Release);
            ok
        }
    }
}

/// Creates the window-level Acrylic layer that sits directly behind the HUD, the Windows analogue
/// of macOS's `NSVisualEffectView`. The HUD window itself stays unclipped and blur-free so the
/// WebView2 renders the island's CSS silhouette (and its spring-animated radii) verbatim.
fn create_glass_layer(
    rect: &ActiveRect,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    scale: f64,
) -> HWND {
    if !register_glass_layer_class() {
        return std::ptr::null_mut();
    }
    let class = wide_null(GLASS_LAYER_CLASS);
    let title = wide_null("");
    // No WS_EX_LAYERED: the accent policy supplies the composition, and a plain click-through
    // popup cannot intercept hover or clicks meant for the HUD above it.
    let ex_style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
    unsafe {
        let hwnd = CreateWindowExW(
            ex_style,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            x_px,
            y_px,
            w_px,
            h_px,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return hwnd;
        }
        apply_glass_window_region(hwnd, rect, w_px, h_px, scale);
        hwnd
    }
}

/// Mirrors the HUD's bounds onto the Acrylic layer and pins it directly below the HUD in the
/// topmost band, so it is only ever visible through the HUD's transparent pixels.
fn sync_glass_layer(
    hud: HWND,
    glass: HWND,
    rect: &ActiveRect,
    target: (i32, i32, i32, i32),
    scale: f64,
) {
    let (x_px, y_px, w_px, h_px) = target;
    unsafe {
        SetWindowPos(glass, hud, x_px, y_px, w_px, h_px, SWP_NOACTIVATE);
    }
    apply_glass_window_region(glass, rect, w_px, h_px, scale);
}

/// Shows the Acrylic layer only while the frontend asks for native vibrancy (expanded, non-Clear
/// theme), matching how macOS hides its `NSVisualEffectView` on collapse.
fn set_glass_layer_visible(hud: HWND, glass: HWND, visible: bool, theme: GlassTheme) {
    unsafe {
        if visible {
            set_window_composition_acrylic(glass, true, theme);
            ShowWindow(glass, SW_SHOWNOACTIVATE);
            // Showing can raise the window within the topmost band; re-pin it behind the HUD.
            SetWindowPos(
                glass,
                hud,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        } else {
            ShowWindow(glass, SW_HIDE);
            set_window_composition_acrylic(glass, false, theme);
        }
    }
}

/// Removes `WS_CAPTION`/`WS_SYSMENU` from the frameless HUD. Without this, Windows 11 renders
/// the standard non-client caption over the extended frame/backdrop — which is exactly the stray
/// close `X` that appears at the island's top-right edge.
fn strip_native_caption(hwnd: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let stripped = style & !((WS_CAPTION | WS_SYSMENU) as isize);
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
    let mut policy = if enabled {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HudVisualKey {
    expanded: bool,
    vibrancy_active: bool,
    square_top_corners: bool,
    theme: GlassTheme,
}

fn compute_hud_visual_key(rect: &ActiveRect, theme: GlassTheme) -> HudVisualKey {
    HudVisualKey {
        expanded: rect.expanded,
        vibrancy_active: rect.expanded && rect.vibrancy_enabled && theme != GlassTheme::Clear,
        square_top_corners: rect.square_top_corners,
        theme,
    }
}

/// Computes physical-pixel `(x, y, width, height)` for the tightly-fitted Windows HUD HWND,
/// top-centered on `metrics` at `y = origin_y` (flush) or `origin_y + 10` (floating).
fn compute_tight_hud_bounds(
    rect: &ActiveRect,
    placement: PlacementMode,
    metrics: &MonitorMetrics,
) -> (i32, i32, i32, i32) {
    let scale = metrics.scale_factor.clamp(1.0, 4.0);
    let max_w = metrics.width_logical.max(MIN_HUD_WIDTH_LOGICAL);
    let max_h = metrics.height_logical.max(MIN_HUD_HEIGHT_LOGICAL);
    let w_logical = rect.width.max(MIN_HUD_WIDTH_LOGICAL).min(max_w);
    let h_logical = rect.height.max(MIN_HUD_HEIGHT_LOGICAL).min(max_h);
    let x_logical = metrics.origin_x + (metrics.width_logical - w_logical) / 2.0;
    let top_gap = match placement {
        PlacementMode::FlushTop => HudEnvelope::FLUSH_TOP_GAP,
        PlacementMode::FloatingTop => FLOATING_TOP_GAP_LOGICAL,
    };
    let y_logical = metrics.origin_y + top_gap;

    let x_px = (x_logical * scale).round() as i32;
    let y_px = (y_logical * scale).round() as i32;
    let w_px = (w_logical * scale).round().max(1.0) as i32;
    let h_px = (h_logical * scale).round().max(1.0) as i32;
    (x_px, y_px, w_px, h_px)
}

fn cursor_inside_window_rect(
    cursor_x: i32,
    cursor_y: i32,
    win_rect: &RECT,
    buffer_px: i32,
) -> bool {
    cursor_x >= win_rect.left - buffer_px
        && cursor_x < win_rect.right + buffer_px
        && cursor_y >= win_rect.top - buffer_px
        && cursor_y < win_rect.bottom + buffer_px
}

#[derive(Default)]
struct WindowsWindowInner {
    hwnd: Option<isize>,
    /// Separate Acrylic layer pinned directly behind the HUD (macOS `NSVisualEffectView` analogue).
    glass_hwnd: Option<isize>,
    overlay_hwnd: Option<isize>,
    envelope: HudEnvelope,
    placement: PlacementMode,
    glass_theme: GlassTheme,
    region: InteractiveRegionState,
    last_hud_bounds: Option<(i32, i32, i32, i32)>,
    last_hud_visual_key: Option<HudVisualKey>,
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
            MonitorMetrics {
                id: format!("win32-monitor-{}", hmon as usize),
                origin_x: f64::from(r.left) / scale,
                origin_y: f64::from(r.top) / scale,
                width_logical: f64::from(r.right - r.left) / scale,
                height_logical: f64::from(r.bottom - r.top) / scale,
                scale_factor: scale,
                has_hardware_notch: false,
                top_safe_inset: 0.0,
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

    fn apply_tight_bounds_for_metrics(
        hwnd: HWND,
        glass: Option<HWND>,
        rect: &ActiveRect,
        placement: PlacementMode,
        metrics: &MonitorMetrics,
        bounds_cache: &mut Option<(i32, i32, i32, i32)>,
        force: bool,
    ) {
        let target = compute_tight_hud_bounds(rect, placement, metrics);
        if !force && *bounds_cache == Some(target) {
            return;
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
        if let Some(glass) = glass {
            sync_glass_layer(hwnd, glass, rect, target, metrics.scale_factor);
        }
        *bounds_cache = Some(target);
    }

    fn apply_tight_bounds(
        hwnd: HWND,
        rect: &ActiveRect,
        placement: PlacementMode,
        bounds_cache: &mut Option<(i32, i32, i32, i32)>,
        force: bool,
    ) -> MonitorMetrics {
        let metrics = Self::active_monitor_metrics();
        Self::apply_tight_bounds_for_metrics(
            hwnd,
            None,
            rect,
            placement,
            &metrics,
            bounds_cache,
            force,
        );
        metrics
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

    fn poll_once(inner_arc: &Arc<Mutex<WindowsWindowInner>>) {
        let (hwnd_raw, expanded, prev_inside, hover_cb) = {
            let Ok(guard) = inner_arc.lock() else {
                return;
            };
            let Some(hwnd) = guard.hwnd else {
                return;
            };
            (
                hwnd,
                guard.region.rect.expanded,
                guard.region.cursor_inside,
                guard.hover_cb.clone(),
            )
        };

        let hwnd = hwnd_raw as HWND;
        let mut cursor = POINT { x: 0, y: 0 };
        let mut win_rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            if GetCursorPos(&mut cursor) == 0 || GetWindowRect(hwnd, &mut win_rect) == 0 {
                return;
            }
        }

        let buffer_px = if expanded {
            let scale = Self::dpi_scale_for_hwnd(hwnd).clamp(1.0, 4.0);
            (EXPANDED_HOVER_HYSTERESIS_LOGICAL * scale).round() as i32
        } else {
            0
        };
        let inside = cursor_inside_window_rect(cursor.x, cursor.y, &win_rect, buffer_px);

        if inside != prev_inside {
            if let Ok(mut guard) = inner_arc.lock() {
                guard.region.cursor_inside = inside;
            }
            if let Some(cb) = hover_cb {
                cb(inside);
            }
        }
    }

    fn apply_overlay_vibrancy(hwnd: HWND, theme: GlassTheme) {
        set_dwm_dark_mode(hwnd);
        set_dwm_border_none(hwnd);
        let preference: i32 = DWMWCP_ROUND;
        unsafe {
            // Applies crisp rounded corners on Windows 11; gracefully ignored on Windows 10.
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&preference as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
        }
        if theme == GlassTheme::Clear {
            // Original transparent look: no native backdrop, no extended frame.
            set_dwm_frame_extended(hwnd, false);
            let none_backdrop: i32 = DWMSBT_NONE;
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE as u32,
                    (&none_backdrop as *const i32).cast(),
                    std::mem::size_of::<i32>() as u32,
                );
            }
            set_window_composition_acrylic(hwnd, false, theme);
            return;
        }

        set_dwm_frame_extended(hwnd, true);
        let backdrop: i32 = DWMSBT_TRANSIENTWINDOW;
        unsafe {
            // Windows 11 22H2+ native Acrylic transient backdrop (zero drag lag).
            let hr = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&backdrop as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            if hr != 0 {
                // Windows 10 / pre-22H2 fallback via SetWindowCompositionAttribute Acrylic.
                // The extended frame is not needed there and would leave a 1px border.
                set_dwm_frame_extended(hwnd, false);
                set_window_composition_acrylic(hwnd, true, theme);
            }
        }
    }

    fn apply_hud_backdrop_and_corners(
        hwnd: HWND,
        glass: Option<HWND>,
        rect: &ActiveRect,
        theme: GlassTheme,
        cache_slot: &mut Option<HudVisualKey>,
        force: bool,
    ) {
        let key = compute_hud_visual_key(rect, theme);
        if !force && *cache_slot == Some(key) {
            return;
        }

        strip_native_caption(hwnd);
        set_dwm_dark_mode(hwnd);
        set_dwm_border_none(hwnd);

        if key.vibrancy_active {
            // The frost lives on the separate glass HWND behind this one (the macOS
            // `NSVisualEffectView` analogue). `DWMWA_SYSTEMBACKDROP_TYPE` reports success on the
            // layered WebView2 HUD but never paints; the accent-policy Acrylic on the glass layer
            // does composite, and keeping it off the HUD means CSS corners/spring radii are never
            // clipped by a window region. DWM's own ~8px rounding is disabled too: the CSS
            // silhouette is authoritative and its radius is smaller than 8px early in the spring.
            set_dwm_frame_extended(hwnd, false);
            let preference: i32 = DWMWCP_DONOTROUND;
            let backdrop: i32 = DWMSBT_NONE;
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&preference as *const i32).cast(),
                    std::mem::size_of::<i32>() as u32,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE as u32,
                    (&backdrop as *const i32).cast(),
                    std::mem::size_of::<i32>() as u32,
                );
            }
            set_window_composition_acrylic(hwnd, false, theme);
            if let Some(glass) = glass {
                set_glass_layer_visible(hwnd, glass, true, theme);
            }
        } else {
            set_dwm_frame_extended(hwnd, false);
            let backdrop: i32 = DWMSBT_NONE;
            let preference: i32 = DWMWCP_DONOTROUND;
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE as u32,
                    (&backdrop as *const i32).cast(),
                    std::mem::size_of::<i32>() as u32,
                );
                set_window_composition_acrylic(hwnd, false, theme);
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&preference as *const i32).cast(),
                    std::mem::size_of::<i32>() as u32,
                );
            }
            if let Some(glass) = glass {
                set_glass_layer_visible(hwnd, glass, false, theme);
            }
        }

        *cache_slot = Some(key);
    }

    fn check_monitor_changes(inner_arc: &Arc<Mutex<WindowsWindowInner>>) {
        let (hwnd_raw, glass_hwnd, placement, rect, glass_theme, prev_monitor, prev_count, cb) = {
            let Ok(guard) = inner_arc.lock() else {
                return;
            };
            let Some(hwnd) = guard.hwnd else {
                return;
            };
            (
                hwnd,
                guard.glass_hwnd,
                guard.placement,
                guard.region.rect,
                guard.glass_theme,
                guard.last_monitor.clone(),
                guard.last_monitor_count,
                guard.monitor_changed_cb.clone(),
            )
        };

        let hwnd = hwnd_raw as HWND;
        let glass = glass_hwnd.map(|g| g as HWND);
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
            Self::apply_tight_bounds_for_metrics(
                hwnd,
                glass,
                &rect,
                placement,
                &current_metrics,
                &mut bounds_cache,
                true,
            );
            let mut visual_cache = None;
            Self::apply_hud_backdrop_and_corners(
                hwnd,
                glass,
                &rect,
                glass_theme,
                &mut visual_cache,
                true,
            );
            if let Ok(mut guard) = inner_arc.lock() {
                guard.last_monitor = Some(current_metrics.clone());
                guard.last_monitor_count = current_count;
                guard.last_hud_bounds = bounds_cache;
                guard.last_hud_visual_key = visual_cache;
            }
            if let Some(callback) = cb {
                callback(current_metrics);
            }
        }
    }
}

impl Drop for WindowsWindowController {
    fn drop(&mut self) {
        self.stop_hover_tracking();
        if let Ok(guard) = self.inner.lock() {
            if let Some(glass) = guard.glass_hwnd {
                unsafe {
                    // Only succeeds on the owning thread; process exit reclaims it otherwise.
                    let _ = DestroyWindow(glass as HWND);
                }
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

        let base_flags = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED;
        unsafe {
            let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next = (cur | (base_flags as isize)) & !(WS_EX_TRANSPARENT as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            // Clear any legacy Win32 window region so DWM renders full tight-HUD geometry cleanly.
            let _ = SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
        }
        strip_native_caption(hwnd);
        set_dwm_dark_mode(hwnd);
        set_dwm_border_none(hwnd);

        let (mut initial_rect, glass_theme) = self
            .inner
            .lock()
            .ok()
            .map(|g| (g.region.rect, g.glass_theme))
            .unwrap_or((InteractiveRegionState::default().rect, GlassTheme::Obsidian));
        initial_rect.x = 0.0;
        initial_rect.y = 0.0;
        initial_rect.square_top_corners =
            !initial_rect.expanded && matches!(placement, PlacementMode::FlushTop);

        let mut bounds_cache = None;
        let metrics =
            Self::apply_tight_bounds(hwnd, &initial_rect, placement, &mut bounds_cache, true);
        let mon_count = unsafe { GetSystemMetrics(SM_CMONITORS) };

        if let Ok(guard) = self.inner.lock() {
            if let Some(prev) = guard.glass_hwnd {
                // A previous configure pass may have created one already (e.g. dev reload).
                unsafe {
                    let _ = DestroyWindow(prev as HWND);
                }
            }
        }
        let glass = bounds_cache.and_then(|(x, y, w, h)| {
            let layer = create_glass_layer(&initial_rect, x, y, w, h, metrics.scale_factor);
            if layer.is_null() {
                tracing::warn!("failed to create the Windows Acrylic glass layer; HUD stays clear");
                None
            } else {
                Some(layer)
            }
        });

        let mut visual_cache = None;
        Self::apply_hud_backdrop_and_corners(
            hwnd,
            glass,
            &initial_rect,
            glass_theme,
            &mut visual_cache,
            true,
        );

        if let Ok(mut guard) = self.inner.lock() {
            guard.hwnd = Some(hwnd_raw);
            guard.glass_hwnd = glass.map(|g| g as isize);
            guard.envelope = envelope;
            guard.placement = placement;
            guard.region.rect = initial_rect;
            guard.last_monitor = Some(metrics.clone());
            guard.last_monitor_count = mon_count;
            guard.last_hud_bounds = bounds_cache;
            guard.last_hud_visual_key = visual_cache;
        }
        Ok(metrics)
    }

    fn set_glass_theme(&self, theme: GlassTheme) -> Result<(), PlatformError> {
        let (hud_hwnd_raw, glass_hwnd_raw, overlay_hwnd_raw, rect) = {
            let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            guard.glass_theme = theme;
            guard.last_hud_visual_key = None;
            (
                guard.hwnd,
                guard.glass_hwnd,
                guard.overlay_hwnd,
                guard.region.rect,
            )
        };

        if let Some(h) = hud_hwnd_raw {
            let hwnd = h as HWND;
            let mut visual_cache = None;
            Self::apply_hud_backdrop_and_corners(
                hwnd,
                glass_hwnd_raw.map(|g| g as HWND),
                &rect,
                theme,
                &mut visual_cache,
                true,
            );
            if let Ok(mut guard) = self.inner.lock() {
                guard.last_hud_visual_key = visual_cache;
            }
        }
        if let Some(h) = overlay_hwnd_raw {
            Self::apply_overlay_vibrancy(h as HWND, theme);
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
        Self::apply_overlay_vibrancy(hwnd, theme);
        if let Ok(mut guard) = self.inner.lock() {
            guard.overlay_hwnd = Some(hwnd_raw);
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

        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }

            let fg_hwnd = GetForegroundWindow();
            let fg_tid = if !fg_hwnd.is_null() {
                GetWindowThreadProcessId(fg_hwnd, std::ptr::null_mut())
            } else {
                0
            };
            let cur_tid = GetCurrentThreadId();
            let target_tid = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());

            let attached_fg =
                fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
            let attached_target = target_tid != 0
                && target_tid != cur_tid
                && target_tid != fg_tid
                && AttachThreadInput(cur_tid, target_tid, 1) != 0;

            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);

            if attached_target {
                let _ = AttachThreadInput(cur_tid, target_tid, 0);
            }
            if attached_fg {
                let _ = AttachThreadInput(cur_tid, fg_tid, 0);
            }
        }
        Ok(())
    }

    fn update_active_rect(&self, rect: ActiveRect) -> Result<(), PlatformError> {
        let wants_keyboard = rect.wants_keyboard;
        let (
            hwnd_raw,
            glass_hwnd,
            placement,
            glass_theme,
            cached_monitor,
            mut bounds_cache,
            mut visual_cache,
        ) = {
            if let Ok(mut guard) = self.inner.lock() {
                guard.region.rect = rect;
                (
                    guard.hwnd,
                    guard.glass_hwnd,
                    guard.placement,
                    guard.glass_theme,
                    guard.last_monitor.clone(),
                    guard.last_hud_bounds,
                    guard.last_hud_visual_key,
                )
            } else {
                (
                    None,
                    None,
                    PlacementMode::FlushTop,
                    GlassTheme::Obsidian,
                    None,
                    None,
                    None,
                )
            }
        };
        if let Some(h) = hwnd_raw {
            let hwnd = h as HWND;
            let glass = glass_hwnd.map(|g| g as HWND);
            let metrics = cached_monitor.unwrap_or_else(|| Self::window_monitor_metrics(hwnd));
            Self::apply_tight_bounds_for_metrics(
                hwnd,
                glass,
                &rect,
                placement,
                &metrics,
                &mut bounds_cache,
                false,
            );
            Self::apply_hud_backdrop_and_corners(
                hwnd,
                glass,
                &rect,
                glass_theme,
                &mut visual_cache,
                false,
            );
            if let Ok(mut guard) = self.inner.lock() {
                guard.last_hud_bounds = bounds_cache;
                guard.last_hud_visual_key = visual_cache;
            }
        }
        Self::poll_once(&self.inner);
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
        let (hwnd_raw, glass_hwnd, rect, glass_theme) = {
            let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            guard.placement = placement;
            guard.last_hud_bounds = None;
            (
                guard.hwnd,
                guard.glass_hwnd,
                guard.region.rect,
                guard.glass_theme,
            )
        };
        if let Some(h) = hwnd_raw {
            let hwnd = h as HWND;
            let glass = glass_hwnd.map(|g| g as HWND);
            let mut bounds_cache = None;
            // Keep the HUD anchored to the monitor it already occupies: the cursor may be on a
            // different screen (mixed-DPI), and placement/theme changes must not teleport it.
            let metrics = Self::window_monitor_metrics(hwnd);
            Self::apply_tight_bounds_for_metrics(
                hwnd,
                glass,
                &rect,
                placement,
                &metrics,
                &mut bounds_cache,
                true,
            );
            let mut visual_cache = None;
            Self::apply_hud_backdrop_and_corners(
                hwnd,
                glass,
                &rect,
                glass_theme,
                &mut visual_cache,
                true,
            );
            let mon_count = unsafe { GetSystemMetrics(SM_CMONITORS) };
            if let Ok(mut guard) = self.inner.lock() {
                guard.last_monitor = Some(metrics);
                guard.last_monitor_count = mon_count;
                guard.last_hud_bounds = bounds_cache;
                guard.last_hud_visual_key = visual_cache;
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
                    Self::poll_once(&inner);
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
        let (hwnd_raw, glass_hwnd, placement, rect, glass_theme, cb) = {
            let guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            (
                guard.hwnd,
                guard.glass_hwnd,
                guard.placement,
                guard.region.rect,
                guard.glass_theme,
                guard.monitor_changed_cb.clone(),
            )
        };
        let Some(h) = hwnd_raw else {
            return Ok(self.current_monitor_metrics());
        };
        let hwnd = h as HWND;
        let glass = glass_hwnd.map(|g| g as HWND);
        let mut bounds_cache = None;
        // Reposition relative to the monitor the HUD is already on, not wherever the pointer
        // happens to be (the pointer may sit on a mixed-DPI second monitor).
        let metrics = Self::window_monitor_metrics(hwnd);
        Self::apply_tight_bounds_for_metrics(
            hwnd,
            glass,
            &rect,
            placement,
            &metrics,
            &mut bounds_cache,
            true,
        );
        let mon_count = unsafe { GetSystemMetrics(SM_CMONITORS) };
        let mut visual_cache = None;
        Self::apply_hud_backdrop_and_corners(
            hwnd,
            glass,
            &rect,
            glass_theme,
            &mut visual_cache,
            true,
        );
        if let Ok(mut guard) = self.inner.lock() {
            guard.last_monitor = Some(metrics.clone());
            guard.last_monitor_count = mon_count;
            guard.last_hud_bounds = bounds_cache;
            guard.last_hud_visual_key = visual_cache;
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
        is_transient: false,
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
    let prev_clip = read_clipboard_text().ok().flatten();
    let before_seq = unsafe { GetClipboardSequenceNumber() };

    // Release Alt keys first so an active `Alt+D` hotkey never collides with `Ctrl+C`.
    let release_alt = [
        key_input(VK_LMENU, true),
        key_input(VK_RMENU, true),
        key_input(VK_MENU, true),
    ];
    unsafe {
        let _ = SendInput(
            release_alt.len() as u32,
            release_alt.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
    thread::sleep(Duration::from_millis(12));

    let ctrl_c = [
        key_input(VK_CONTROL, false),
        key_input(VK_C, false),
        key_input(VK_C, true),
        key_input(VK_CONTROL, true),
    ];
    let sent = unsafe {
        SendInput(
            ctrl_c.len() as u32,
            ctrl_c.as_ptr(),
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
        BuiltinAppRole::Browser => (
            "rundll32.exe",
            vec![
                "url.dll,FileProtocolHandler".into(),
                "https://toprail.dev".into(),
            ],
        ),
        BuiltinAppRole::SystemMonitor => ("taskmgr.exe", Vec::new()),
        BuiltinAppRole::Editor => ("code.cmd", Vec::new()),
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
    fn abgr_encodes_non_zero_alpha_for_both_glass_themes() {
        let obsidian = acrylic_gradient_for_theme(GlassTheme::Obsidian);
        let frosted = acrylic_gradient_for_theme(GlassTheme::Frosted);
        assert_ne!(obsidian, frosted);
        assert!(obsidian >> 24 > 0, "Acrylic alpha must be non-zero");
        assert!(frosted >> 24 > 0, "Acrylic alpha must be non-zero");
        assert_eq!(abgr(0xB8, 12, 14, 20), 0xB8_14_0E_0C);
    }

    #[test]
    fn tight_hud_bounds_top_center_and_scale_with_dpi() {
        let monitor = MonitorMetrics {
            id: "mon-1".into(),
            origin_x: 0.0,
            origin_y: 0.0,
            width_logical: 1920.0,
            height_logical: 1080.0,
            scale_factor: 1.5,
            has_hardware_notch: false,
            top_safe_inset: 0.0,
        };
        let collapsed = ActiveRect {
            x: 0.0,
            y: 0.0,
            width: 260.0,
            height: 34.0,
            wants_keyboard: false,
            expanded: false,
            corner_radius: 17.0,
            top_ear_radius: 0.0,
            square_top_corners: true,
            vibrancy_enabled: false,
        };
        // x_logical = (1920 - 260) / 2 = 830 -> * 1.5 = 1245; w = 390, h = 51
        assert_eq!(
            compute_tight_hud_bounds(&collapsed, PlacementMode::FlushTop, &monitor),
            (1245, 0, 390, 51)
        );
        // Floating top offset = 10 logical -> 15 physical
        assert_eq!(
            compute_tight_hud_bounds(&collapsed, PlacementMode::FloatingTop, &monitor),
            (1245, 15, 390, 51)
        );

        let expanded = ActiveRect {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 182.0,
            wants_keyboard: false,
            expanded: true,
            corner_radius: 24.0,
            top_ear_radius: 0.0,
            square_top_corners: false,
            vibrancy_enabled: true,
        };
        // x_logical = (1920 - 1280) / 2 = 320 -> * 1.5 = 480; w = 1920, h = 273
        assert_eq!(
            compute_tight_hud_bounds(&expanded, PlacementMode::FlushTop, &monitor),
            (480, 0, 1920, 273)
        );

        let visual_expanded = compute_hud_visual_key(&expanded, GlassTheme::Obsidian);
        assert!(visual_expanded.vibrancy_active);
        assert!(!visual_expanded.square_top_corners);

        let visual_collapsed = compute_hud_visual_key(&collapsed, GlassTheme::Obsidian);
        assert!(!visual_collapsed.vibrancy_active);
        assert!(visual_collapsed.square_top_corners);

        let win_rect = RECT {
            left: 480,
            top: 0,
            right: 2400,
            bottom: 273,
        };
        assert!(cursor_inside_window_rect(500, 10, &win_rect, 0));
        assert!(!cursor_inside_window_rect(476, 10, &win_rect, 0));
        assert!(cursor_inside_window_rect(476, 10, &win_rect, 6));
    }
}
