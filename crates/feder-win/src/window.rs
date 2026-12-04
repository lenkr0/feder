//! Window details the GUI framework does not cover.

use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};

/// Asks Windows 11 to round the corners of a frameless window. Older
/// Windows versions ignore the request.
pub fn round_corners(hwnd: isize) {
    let preference = DWMWCP_ROUND;
    // SAFETY: the pointer refers to a local value of the size we pass; an
    // invalid window handle only makes the call fail.
    unsafe {
        DwmSetWindowAttribute(
            hwnd as _,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&preference as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}
