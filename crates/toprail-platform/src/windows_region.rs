//! Bound both Win32 windows, not just the WebView's CSS pointer targets.
//! WS_EX_TRANSPARENT alone can leave a full-width HWND above other applications.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct WindowRegion(i32, i32, i32, i32);

impl WindowRegion {
    // Coordinates relative to the HWND, in physical pixels. Round outwards so
    // fractional DPI never clips the last row/column of antialiased content.
    pub(crate) fn pixels(x: f64, y: f64, width: f64, height: f64) -> Self {
        let right = x + width;
        let bottom = y + height;
        if width <= 0.0 || height <= 0.0 || !right.is_finite() || !bottom.is_finite() {
            return Self::default();
        }
        Self(
            x.floor() as i32,
            y.floor() as i32,
            right.ceil() as i32,
            bottom.ceil() as i32,
        )
    }

    pub(crate) fn hud(rect: &toprail_core::ActiveRect, scale: f64) -> Self {
        let s = scale.clamp(1.0, 4.0);
        Self::pixels(rect.x * s, rect.y * s, rect.width * s, rect.height * s)
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn apply(self, hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
        use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn};
        unsafe {
            // An empty HRGN clips everything. A NULL HRGN would *remove* the clip.
            let region = CreateRectRgn(self.0, self.1, self.2, self.3);
            if region.is_null() {
                return false;
            }
            if SetWindowRgn(hwnd, region, 1) == 0 {
                DeleteObject(region);
                return false;
            }
            // On success Windows takes ownership of the region.
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windowing::InteractiveRegionState;

    #[test]
    fn hud_and_backdrop_exclude_the_transparent_envelope_at_fractional_dpi() {
        let mut rect = InteractiveRegionState::default().rect;
        rect.y = 3.0;
        assert_eq!(
            WindowRegion::hud(&rect, 1.25),
            WindowRegion(756, 3, 1082, 47)
        );
        rect.x = 325.0;
        rect.width = 820.0;
        rect.height = 344.0;
        assert_eq!(
            WindowRegion::hud(&rect, 1.5),
            WindowRegion(487, 4, 1718, 521)
        );
        assert_eq!(
            WindowRegion::hud(&rect, 1.5),
            WindowRegion::pixels(487.5, 4.5, 1230.0, 516.0)
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn win32_replaces_the_envelope_with_the_active_region() {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::Graphics::Gdi::{GetWindowRgnBox, NULLREGION, SIMPLEREGION};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_LAYERED, WS_POPUP,
        };

        // Use a hidden system-class window so this runs on headless Windows CI.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                1470,
                396,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!hwnd.is_null());
            let mut bounds: RECT = std::mem::zeroed();
            for region in [
                WindowRegion(325, 0, 1145, 344),
                WindowRegion(605, 0, 865, 34),
            ] {
                assert!(region.apply(hwnd));
                assert_eq!(GetWindowRgnBox(hwnd, &mut bounds), SIMPLEREGION);
                assert_eq!(
                    WindowRegion(bounds.left, bounds.top, bounds.right, bounds.bottom),
                    region
                );
            }
            assert!(WindowRegion::default().apply(hwnd));
            assert_eq!(GetWindowRgnBox(hwnd, &mut bounds), NULLREGION);
            DestroyWindow(hwnd);
        }
    }

    #[test]
    fn zero_size_or_invalid_rect_is_empty_not_a_full_window() {
        for width in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                WindowRegion::pixels(0.5, 0.5, width, 40.0),
                WindowRegion::default()
            );
        }
    }
}
