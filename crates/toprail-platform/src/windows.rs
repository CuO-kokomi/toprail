//! Windows platform integration:
//! - Win32 `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE` with dynamic keyboard gating
//! - Multi-monitor top-center `y = 0` positioning with per-monitor DPI awareness
//! - Lightweight 30Hz `GetCursorPos` hit-testing toggling `WS_EX_TRANSPARENT` + hover callback
//! - Win32 `ExcludeClipboardContentFromMonitorProcessing` / `CanIncludeInClipboardHistory` check
//! - ToolHelp32 PPID walker + `EnumWindows` / `SetForegroundWindow` terminal focus

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use toprail_core::{ActiveRect, BuiltinAppRole, PlacementMode, SpawnSpec};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
    OpenClipboard, RegisterClipboardFormatW,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT,
};

use crate::clipboard_guard::ClipboardInspection;
use crate::windowing::{
    hit_test_top_origin, FallbackMode, HoverCallback, HudEnvelope, InteractiveRegionState,
    MonitorMetrics, NativeWindowHandle, PlatformWindowOps,
};
use crate::{PlatformError, WindowingCapability};

const POLL_INTERVAL_MS: u64 = 33; // ~30 Hz

#[derive(Default)]
struct WindowsWindowInner {
    hwnd: Option<isize>,
    envelope: HudEnvelope,
    placement: PlacementMode,
    region: InteractiveRegionState,
    last_monitor: Option<MonitorMetrics>,
    hover_cb: Option<HoverCallback>,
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

    fn dpi_scale_for_hwnd(hwnd: HWND) -> f64 {
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            1.0
        } else {
            f64::from(dpi) / 96.0
        }
    }

    fn active_monitor_metrics(hwnd: HWND) -> MonitorMetrics {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let ok = unsafe { GetMonitorInfoW(hmon, &mut info) != 0 };
        let scale = Self::dpi_scale_for_hwnd(hwnd);

        if ok {
            let r = info.rcMonitor;
            MonitorMetrics {
                id: format!("win32-monitor-{:?}", hmon as usize),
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

    fn apply_position(
        hwnd: HWND,
        envelope: HudEnvelope,
        placement: PlacementMode,
    ) -> MonitorMetrics {
        let metrics = Self::active_monitor_metrics(hwnd);
        let scale = metrics.scale_factor;
        let (x_logical, y_logical) = envelope.compute_top_origin_position(&metrics, placement);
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
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        metrics
    }

    fn set_ex_style_flag(hwnd: HWND, flag: u32, enable: bool) {
        unsafe {
            let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next = if enable {
                cur | (flag as isize)
            } else {
                cur & !(flag as isize)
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
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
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

        Self::set_ex_style_flag(hwnd, WS_EX_TRANSPARENT, !inside);

        if inside != prev_inside {
            if let Ok(mut guard) = inner_arc.lock() {
                guard.region.cursor_inside = inside;
            }
            if let Some(cb) = hover_cb {
                cb(inside);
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

        let base_flags = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        unsafe {
            let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, cur | (base_flags as isize));
        }
        let metrics = Self::apply_position(hwnd, envelope, placement);

        if let Ok(mut guard) = self.inner.lock() {
            guard.hwnd = Some(hwnd_raw);
            guard.envelope = envelope;
            guard.placement = placement;
            guard.last_monitor = Some(metrics.clone());
        }
        Ok(metrics)
    }

    fn update_active_rect(&self, rect: ActiveRect) -> Result<(), PlatformError> {
        let wants_keyboard = rect.wants_keyboard;
        if let Ok(mut guard) = self.inner.lock() {
            guard.region.rect = rect;
        }
        Self::poll_once(&self.inner);
        self.set_keyboard_focus(wants_keyboard)
    }

    fn set_keyboard_focus(&self, wants_keyboard: bool) -> Result<(), PlatformError> {
        let hwnd_raw = self.inner.lock().ok().and_then(|g| g.hwnd);
        if let Some(h) = hwnd_raw {
            let hwnd = h as HWND;
            Self::set_ex_style_flag(hwnd, WS_EX_NOACTIVATE, !wants_keyboard);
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
            if let Ok(mut guard) = self.inner.lock() {
                guard.last_monitor = Some(metrics);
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
                while running.load(Ordering::Relaxed) {
                    Self::poll_once(&inner);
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

    fn current_monitor_metrics(&self) -> Option<MonitorMetrics> {
        self.inner.lock().ok().and_then(|g| g.last_monitor.clone())
    }
}

// ============================================================================
// Clipboard Concealment & Frontmost App Inspection (Windows)
// ============================================================================

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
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
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                let handle = GetClipboardData(history_fmt);
                if !handle.is_null() {
                    let val = *(handle as *const u32);
                    if val == 0 {
                        is_concealed = true;
                        matched_marker = Some("CanIncludeInClipboardHistory=0".into());
                    }
                }
                CloseClipboard();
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

pub fn read_clipboard_text() -> Result<Option<String>, PlatformError> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-Clipboard -Raw",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(PlatformError::Io)?;
    if !out.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&out.stdout)
        .trim_end_matches(&['\r', '\n'][..])
        .to_string();
    if text.is_empty() {
        Ok(None)
    } else {
        Ok(Some(text))
    }
}

pub fn write_clipboard_text(text: &str) -> Result<(), PlatformError> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = std::process::Command::new("clip.exe")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(PlatformError::Io)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(PlatformError::Io)?;
    }
    let status = child.wait().map_err(PlatformError::Io)?;
    if status.success() {
        Ok(())
    } else {
        Err(PlatformError::Failed {
            detail: "windows_clip_write_failed".into(),
        })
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
        windows_sys::Win32::Foundation::CloseHandle(handle);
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
    if snap.is_null() || snap as isize == -1 {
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
        windows_sys::Win32::Foundation::CloseHandle(snap);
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
            "cmd.exe",
            vec![
                "/C".into(),
                "start".into(),
                "".into(),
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
