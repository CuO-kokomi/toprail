//! Cross-platform OS abstraction layer for Toprail.
//!
//! Isolates macOS (`NSPanel` / AppKit), Windows (Win32 `WS_EX_NOACTIVATE` / `GetCursorPos`),
//! and Linux (Wayland `gtk-layer-shell` + X11 EWMH / XShape) details behind clean Rust APIs.

pub mod clipboard_guard;
pub mod keyring;
pub mod launcher;
pub mod terminal;
pub mod windowing;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "windows")]
mod windows_backdrop;

#[cfg(any(target_os = "windows", test))]
mod windows_region;

#[cfg(target_os = "linux")]
pub mod linux;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("unsupported on this operating system or desktop environment")]
    Unsupported,

    #[error("invalid argument: {detail}")]
    InvalidArgument { detail: String },

    #[error("main thread required for native window operation")]
    MainThreadRequired,

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("keyring error: {0}")]
    Keyring(String),

    #[error("platform call failed: {detail}")]
    Failed { detail: String },
}

/// Identifies the active display-server / windowing capability tier at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowingCapability {
    MacOsNsPanel,
    WindowsWin32Topmost,
    LinuxWaylandLayerShell,
    LinuxX11Overlay,
    /// Fallback when running under Wayland compositors without `wlr-layer-shell-v1` (e.g. GNOME Mutter).
    TrayPopoverFallback,
}

pub fn detect_windowing_capability() -> WindowingCapability {
    #[cfg(target_os = "macos")]
    {
        WindowingCapability::MacOsNsPanel
    }
    #[cfg(target_os = "windows")]
    {
        WindowingCapability::WindowsWin32Topmost
    }
    #[cfg(target_os = "linux")]
    {
        linux::detect_capability()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        WindowingCapability::TrayPopoverFallback
    }
}

/// Interactively captures a screen region and runs 100% local on-device OCR.
///
/// - On macOS: launches `/usr/sbin/screencapture -i -x <temp_png>` (always deleted via RAII)
///   and extracts text via local Apple Vision (`VNRecognizeTextRequest`). Returns `Ok(None)`
///   when the user cancels with `Esc` or no text is detected.
/// - On Windows: launches a hidden PowerShell helper with a DPI-aware virtual-screen crosshair
///   overlay and extracts text via local WinRT `Windows.Media.Ocr.OcrEngine`.
/// - On Linux: graceful fallback returning `Ok(None)`.
pub fn capture_screen_ocr_text() -> Result<Option<String>, PlatformError> {
    #[cfg(target_os = "macos")]
    {
        macos::capture_screen_ocr_text()
    }
    #[cfg(target_os = "windows")]
    {
        windows::capture_screen_ocr_text()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Ok(None)
    }
}
