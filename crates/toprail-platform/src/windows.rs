//! Windows platform integration:
//! - Win32 `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED` with dynamic keyboard gating
//! - Multi-monitor top-center `y = 0` positioning with per-monitor `GetDpiForMonitor` awareness
//! - Lightweight 30Hz `GetCursorPos` hit-testing toggling `WS_EX_TRANSPARENT` + hover & monitor-change callbacks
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
    CloseHandle, GlobalFree, BOOL, HWND, INVALID_HANDLE_VALUE, LPARAM, POINT, RECT,
};
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_TRANSIENTWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, GetMonitorInfoW, MonitorFromPoint,
    MonitorFromWindow, SetWindowRgn, HMONITOR, HRGN, MONITORINFO, MONITOR_DEFAULTTONEAREST, RGN_OR,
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
    BringWindowToTop, EnumWindows, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetMenu,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    GUITHREADINFO, GUI_INMENUMODE, GUI_POPUPMENUMODE, GUI_SYSTEMMENUMODE, GWL_EXSTYLE,
    HWND_TOPMOST, SM_CMONITORS, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_RESTORE, SW_SHOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

use crate::clipboard_guard::ClipboardInspection;
use crate::windowing::{
    hit_test_top_origin, FallbackMode, HoverCallback, HudEnvelope, InteractiveRegionState,
    MonitorChangedCallback, MonitorMetrics, NativeWindowHandle, PlatformWindowOps,
};
use crate::{PlatformError, WindowingCapability};

const POLL_INTERVAL_MS: u64 = 33; // ~30 Hz
const MONITOR_CHECK_INTERVAL_TICKS: u32 = 15; // ~500 ms
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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
        GlassTheme::Frosted => abgr(0x78, 24, 28, 40),
    }
}

fn extend_dwm_frame_and_dark_mode(hwnd: HWND) {
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    let dark_mode: u32 = 1;
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark_mode as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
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
struct HudRegionKey {
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    radius: i32,
    square_top_corners: bool,
    vibrancy_active: bool,
    theme: GlassTheme,
    empty_rect: bool,
}

fn compute_hud_region_key(rect: &ActiveRect, scale: f64, theme: GlassTheme) -> HudRegionKey {
    let vibrancy_active =
        rect.vibrancy_enabled && rect.expanded && rect.width > 1.0 && rect.height > 1.0;
    if rect.width <= 1.0 || rect.height <= 1.0 {
        return HudRegionKey {
            x1: 0,
            y1: 0,
            x2: 0,
            y2: 0,
            radius: 0,
            square_top_corners: rect.square_top_corners,
            vibrancy_active: false,
            theme,
            empty_rect: true,
        };
    }

    let scale = scale.clamp(1.0, 4.0);
    let side_inset = 1_i32;
    let top_inset = if rect.square_top_corners {
        0_i32
    } else {
        1_i32
    };
    let raw_x1 = (rect.x * scale).round() as i32;
    let raw_y1 = (rect.y * scale).round() as i32;
    let raw_x2 = ((rect.x + rect.width) * scale).round() as i32;
    let raw_y2 = ((rect.y + rect.height) * scale).round() as i32;

    let x1 = (raw_x1 + side_inset).max(0);
    let y1 = (raw_y1 + top_inset).max(0);
    let x2 = (raw_x2 - side_inset).max(x1 + 1);
    let y2 = (raw_y2 - side_inset).max(y1 + 1);
    let w = (x2 - x1).max(1);
    let h = (y2 - y1).max(1);
    let raw_r = (rect.corner_radius.max(0.0) * scale).round() as i32;
    let radius = (raw_r - 1).max(0).min(w / 2).min(h / 2);

    HudRegionKey {
        x1,
        y1,
        x2,
        y2,
        radius,
        square_top_corners: rect.square_top_corners,
        vibrancy_active,
        theme,
        empty_rect: false,
    }
}

#[derive(Default)]
struct WindowsWindowInner {
    hwnd: Option<isize>,
    overlay_hwnd: Option<isize>,
    envelope: HudEnvelope,
    placement: PlacementMode,
    glass_theme: GlassTheme,
    region: InteractiveRegionState,
    last_hud_region_key: Option<HudRegionKey>,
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

    fn apply_position_for_metrics(
        hwnd: HWND,
        envelope: HudEnvelope,
        placement: PlacementMode,
        metrics: &MonitorMetrics,
    ) {
        let scale = metrics.scale_factor;
        let (x_logical, y_logical) = envelope.compute_top_origin_position(metrics, placement);
        let w_logical = envelope.total_width().min(metrics.width_logical);
        let h_logical = envelope.total_height();

        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                (x_logical * scale).round() as i32,
                (y_logical * scale).round() as i32,
                (w_logical * scale).round() as i32,
                (h_logical * scale).round() as i32,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS,
            );
        }
    }

    fn apply_position(
        hwnd: HWND,
        envelope: HudEnvelope,
        placement: PlacementMode,
    ) -> MonitorMetrics {
        let metrics = Self::active_monitor_metrics();
        Self::apply_position_for_metrics(hwnd, envelope, placement, &metrics);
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

    /// Safely toggles click-through (`WS_EX_TRANSPARENT`) while ensuring `WS_EX_LAYERED` is
    /// present whenever click-through is enabled. Uses `SWP_ASYNCWINDOWPOS` so the background
    /// hit-test thread can never deadlock the UI thread.
    fn set_click_through(hwnd: HWND, click_through: bool) {
        if Self::is_menu_active(hwnd) {
            return;
        }
        unsafe {
            let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next = if click_through {
                cur | ((WS_EX_LAYERED | WS_EX_TRANSPARENT) as isize)
            } else {
                cur & !(WS_EX_TRANSPARENT as isize)
            };
            if next != cur {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
                SetWindowPos(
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
    }

    fn poll_once(inner_arc: &Arc<Mutex<WindowsWindowInner>>) {
        let (hwnd_raw, rect, prev_inside, hover_cb) = {
            let Ok(guard) = inner_arc.lock() else {
                return;
            };
            let Some(hwnd) = guard.hwnd else {
                return;
            };
            (
                hwnd,
                guard.region.rect,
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

        let scale = Self::dpi_scale_for_hwnd(hwnd);
        let inside = hit_test_top_origin(
            f64::from(cursor.x) / scale,
            f64::from(cursor.y) / scale,
            f64::from(win_rect.left) / scale,
            f64::from(win_rect.top) / scale,
            &rect,
        );

        Self::set_click_through(hwnd, !inside);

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
        extend_dwm_frame_and_dark_mode(hwnd);
        let preference: i32 = DWMWCP_ROUND;
        let backdrop: i32 = DWMSBT_TRANSIENTWINDOW;
        unsafe {
            // Applies crisp rounded corners on Windows 11; gracefully ignored on Windows 10.
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&preference as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            // Windows 11 22H2+ native Acrylic transient backdrop (zero drag lag).
            let hr = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&backdrop as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            if hr != 0 {
                // Windows 10 / pre-22H2 fallback via SetWindowCompositionAttribute Acrylic.
                set_window_composition_acrylic(hwnd, true, theme);
            }
        }
    }

    fn apply_hud_region_and_vibrancy(
        hwnd: HWND,
        rect: &ActiveRect,
        scale: f64,
        theme: GlassTheme,
        cache_slot: &mut Option<HudRegionKey>,
        force: bool,
    ) {
        let key = compute_hud_region_key(rect, scale, theme);
        if !force && *cache_slot == Some(key) {
            return;
        }

        // Toggle behind-window Acrylic only for the expanded HUD glass; keep collapsed pill pure obsidian.
        set_window_composition_acrylic(hwnd, key.vibrancy_active, theme);

        unsafe {
            if key.empty_rect {
                let _ = SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
            } else {
                let hrgn: HRGN = if key.radius <= 0 {
                    CreateRectRgn(key.x1, key.y1, key.x2 + 1, key.y2 + 1)
                } else if key.square_top_corners {
                    let h = (key.y2 - key.y1).max(2);
                    let top_rgn = CreateRectRgn(key.x1, key.y1, key.x2 + 1, key.y1 + h / 2);
                    let round_rgn = CreateRoundRectRgn(
                        key.x1,
                        key.y1,
                        key.x2 + 1,
                        key.y2 + 1,
                        2 * key.radius,
                        2 * key.radius,
                    );
                    if !top_rgn.is_null() && !round_rgn.is_null() {
                        let _ = CombineRgn(round_rgn, round_rgn, top_rgn, RGN_OR);
                        let _ = DeleteObject(top_rgn);
                        round_rgn
                    } else {
                        if !top_rgn.is_null() {
                            let _ = DeleteObject(top_rgn);
                        }
                        if !round_rgn.is_null() {
                            let _ = DeleteObject(round_rgn);
                        }
                        std::ptr::null_mut()
                    }
                } else {
                    CreateRoundRectRgn(
                        key.x1,
                        key.y1,
                        key.x2 + 1,
                        key.y2 + 1,
                        2 * key.radius,
                        2 * key.radius,
                    )
                };

                if !hrgn.is_null() {
                    // SetWindowRgn takes ownership of hrgn on success; only delete on failure.
                    if SetWindowRgn(hwnd, hrgn, 1) == 0 {
                        let _ = DeleteObject(hrgn);
                    }
                }
            }
        }

        *cache_slot = Some(key);
    }

    fn check_monitor_changes(inner_arc: &Arc<Mutex<WindowsWindowInner>>) {
        let (hwnd_raw, envelope, placement, rect, glass_theme, prev_monitor, prev_count, cb) = {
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
                guard.region.rect,
                guard.glass_theme,
                guard.last_monitor.clone(),
                guard.last_monitor_count,
                guard.monitor_changed_cb.clone(),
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
            Self::apply_position_for_metrics(hwnd, envelope, placement, &current_metrics);
            let mut rgn_cache = None;
            Self::apply_hud_region_and_vibrancy(
                hwnd,
                &rect,
                current_metrics.scale_factor,
                glass_theme,
                &mut rgn_cache,
                true,
            );
            if let Ok(mut guard) = inner_arc.lock() {
                guard.last_monitor = Some(current_metrics.clone());
                guard.last_monitor_count = current_count;
                guard.last_hud_region_key = rgn_cache;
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
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, cur | (base_flags as isize));
        }
        extend_dwm_frame_and_dark_mode(hwnd);
        let metrics = Self::apply_position(hwnd, envelope, placement);
        let mon_count = unsafe { GetSystemMetrics(SM_CMONITORS) };

        let (initial_rect, glass_theme) = self
            .inner
            .lock()
            .ok()
            .map(|g| (g.region.rect, g.glass_theme))
            .unwrap_or((InteractiveRegionState::default().rect, GlassTheme::Obsidian));
        let mut rgn_cache = None;
        Self::apply_hud_region_and_vibrancy(
            hwnd,
            &initial_rect,
            metrics.scale_factor,
            glass_theme,
            &mut rgn_cache,
            true,
        );

        if let Ok(mut guard) = self.inner.lock() {
            guard.hwnd = Some(hwnd_raw);
            guard.envelope = envelope;
            guard.placement = placement;
            guard.last_monitor = Some(metrics.clone());
            guard.last_monitor_count = mon_count;
            guard.last_hud_region_key = rgn_cache;
        }
        Ok(metrics)
    }

    fn set_glass_theme(&self, theme: GlassTheme) -> Result<(), PlatformError> {
        let (hud_hwnd_raw, overlay_hwnd_raw, rect) = {
            let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            guard.glass_theme = theme;
            guard.last_hud_region_key = None;
            (guard.hwnd, guard.overlay_hwnd, guard.region.rect)
        };

        if let Some(h) = hud_hwnd_raw {
            let hwnd = h as HWND;
            let scale = Self::dpi_scale_for_hwnd(hwnd);
            let mut rgn_cache = None;
            Self::apply_hud_region_and_vibrancy(hwnd, &rect, scale, theme, &mut rgn_cache, true);
            if let Ok(mut guard) = self.inner.lock() {
                guard.last_hud_region_key = rgn_cache;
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
        let (hwnd_raw, glass_theme, mut rgn_cache) = {
            if let Ok(mut guard) = self.inner.lock() {
                guard.region.rect = rect;
                (guard.hwnd, guard.glass_theme, guard.last_hud_region_key)
            } else {
                (None, GlassTheme::Obsidian, None)
            }
        };
        if let Some(h) = hwnd_raw {
            let hwnd = h as HWND;
            let scale = Self::dpi_scale_for_hwnd(hwnd);
            Self::apply_hud_region_and_vibrancy(
                hwnd,
                &rect,
                scale,
                glass_theme,
                &mut rgn_cache,
                false,
            );
            if let Ok(mut guard) = self.inner.lock() {
                guard.last_hud_region_key = rgn_cache;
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
        let (hwnd_raw, envelope) = {
            let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            guard.placement = placement;
            (guard.hwnd, guard.envelope)
        };
        if let Some(h) = hwnd_raw {
            let metrics = Self::apply_position(h as HWND, envelope, placement);
            let mon_count = unsafe { GetSystemMetrics(SM_CMONITORS) };
            if let Ok(mut guard) = self.inner.lock() {
                guard.last_monitor = Some(metrics);
                guard.last_monitor_count = mon_count;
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
        let (hwnd_raw, envelope, placement, rect, glass_theme, cb) = {
            let guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            (
                guard.hwnd,
                guard.envelope,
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
        let metrics = Self::apply_position(hwnd, envelope, placement);
        let mon_count = unsafe { GetSystemMetrics(SM_CMONITORS) };
        let mut rgn_cache = None;
        Self::apply_hud_region_and_vibrancy(
            hwnd,
            &rect,
            metrics.scale_factor,
            glass_theme,
            &mut rgn_cache,
            true,
        );
        if let Ok(mut guard) = self.inner.lock() {
            guard.last_monitor = Some(metrics.clone());
            guard.last_monitor_count = mon_count;
            guard.last_hud_region_key = rgn_cache;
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
    fn hud_region_key_scales_dpi_and_tracks_square_top_and_vibrancy() {
        let expanded = ActiveRect {
            x: 100.0,
            y: 0.0,
            width: 800.0,
            height: 182.0,
            wants_keyboard: false,
            expanded: true,
            corner_radius: 24.0,
            top_ear_radius: 0.0,
            square_top_corners: false,
            vibrancy_enabled: true,
        };
        let key_1x = compute_hud_region_key(&expanded, 1.0, GlassTheme::Obsidian);
        let key_15x = compute_hud_region_key(&expanded, 1.5, GlassTheme::Obsidian);
        assert!(key_1x.vibrancy_active);
        assert!(!key_1x.empty_rect);
        assert_eq!(
            (key_1x.x1, key_1x.y1, key_1x.x2, key_1x.y2),
            (101, 1, 899, 181)
        );
        assert_eq!(key_1x.radius, 23);
        assert_eq!(
            (key_15x.x1, key_15x.y1, key_15x.x2, key_15x.y2),
            (151, 1, 1349, 272)
        );
        assert_ne!(key_1x, key_15x);

        let collapsed_flush = ActiveRect {
            x: 605.0,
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
        let flush_key = compute_hud_region_key(&collapsed_flush, 2.0, GlassTheme::Obsidian);
        assert!(!flush_key.vibrancy_active);
        assert!(flush_key.square_top_corners);
        assert_eq!(flush_key.y1, 0, "flush-top square corners keep y1 = 0");

        let empty = ActiveRect {
            width: 0.0,
            height: 0.0,
            ..collapsed_flush
        };
        let empty_key = compute_hud_region_key(&empty, 1.0, GlassTheme::Frosted);
        assert!(empty_key.empty_rect);
        assert!(!empty_key.vibrancy_active);
    }
}
