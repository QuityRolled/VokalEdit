//! Rounded outer corners for the standalone main window.
//!
//! Windows 11: DWM rounds the window (and drops the rounding when maximized or
//! fullscreen, so the window fills the screen without corner gaps).
//! Older Windows: fall back to a rounded window region clipped by GDI.
//! Linux/macOS keep their native frame and let the window manager/compositor
//! round the corners.

use eframe::egui;

/// Corner radius in logical points. Matches the in-app panels (12 px).
#[allow(dead_code)]
const CORNER_RADIUS: f32 = 12.0;

#[allow(dead_code)]
pub(crate) fn corner_radius(pixels_per_point: f32) -> i32 {
    (CORNER_RADIUS * pixels_per_point).round().clamp(1.0, 64.0) as i32
}

pub fn apply(ctx: &egui::Context, frame: &eframe::Frame) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let Ok(handle) = frame.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = win32.hwnd.get() as *mut std::ffi::c_void;
        let square = ctx.input(|input| {
            let viewport = input.viewport();
            viewport.maximized.unwrap_or(false) || viewport.fullscreen.unwrap_or(false)
        });
        let radius = corner_radius(ctx.pixels_per_point());
        win32_api::apply(hwnd, square, radius);
    }
    #[cfg(not(windows))]
    {
        let _ = (ctx, frame);
    }
}

#[cfg(windows)]
mod win32_api {
    use std::{
        ffi::c_void,
        sync::{Mutex, OnceLock},
    };

    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_DONOTROUND: i32 = 1;
    const DWMWCP_ROUND: i32 = 2;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        csd: [u16; 128],
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            attribute: u32,
            value: *const c_void,
            size: u32,
        ) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn SetWindowRgn(hwnd: *mut c_void, region: *mut c_void, redraw: i32) -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateRoundRectRgn(
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
            width: i32,
            height: i32,
        ) -> *mut c_void;
        fn DeleteObject(object: *mut c_void) -> i32;
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Applied {
        hwnd: usize,
        width: i32,
        height: i32,
        square: bool,
        radius: i32,
    }

    fn windows_11() -> bool {
        static VERSION: OnceLock<bool> = OnceLock::new();
        *VERSION.get_or_init(|| {
            let mut info = OsVersionInfoW {
                size: std::mem::size_of::<OsVersionInfoW>() as u32,
                major: 0,
                minor: 0,
                build: 0,
                platform: 0,
                csd: [0; 128],
            };
            unsafe { RtlGetVersion(&mut info) == 0 && info.build >= 22000 }
        })
    }

    fn set_dwm_corners(hwnd: *mut c_void, rounded: bool) -> bool {
        let preference = if rounded { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &preference as *const i32 as *const c_void,
                std::mem::size_of::<i32>() as u32,
            ) >= 0
        }
    }

    pub(super) fn apply(hwnd: *mut c_void, square: bool, radius: i32) {
        let mut rect = Rect::default();
        if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
            return;
        }
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);
        let key = Applied {
            hwnd: hwnd as usize,
            width,
            height,
            square,
            radius,
        };
        static APPLIED: OnceLock<Mutex<Option<Applied>>> = OnceLock::new();
        let mut applied = APPLIED
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if *applied == Some(key) {
            return;
        }
        if windows_11() && set_dwm_corners(hwnd, !square) {
            *applied = Some(key);
            return;
        }
        // Pre-Windows 11 (or an unexpected DWM failure): clip the window to a
        // rounded region ourselves. Square (maximized/fullscreen) removes it.
        let region = if square {
            std::ptr::null_mut()
        } else {
            unsafe {
                CreateRoundRectRgn(0, 0, width + 1, height + 1, radius * 2, radius * 2)
            }
        };
        let result = unsafe { SetWindowRgn(hwnd, region, 1) };
        if !region.is_null() && result == 0 {
            unsafe {
                DeleteObject(region);
            }
            return;
        }
        *applied = Some(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corner_radius_scales_with_dpi_and_stays_bounded() {
        assert_eq!(corner_radius(1.0), 12);
        assert_eq!(corner_radius(1.5), 18);
        assert_eq!(corner_radius(0.25), 3);
        assert_eq!(corner_radius(0.0), 1);
        assert_eq!(corner_radius(100.0), 64);
    }
}
