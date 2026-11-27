//! Coordination between the tray and the configuration window, without an
//! IPC library:
//!
//! - While the configuration window runs it holds the mutex
//!   [`CONFIG_MUTEX`]. The tray pauses its Razer battery polls meanwhile,
//!   because feature reports of two processes would get mixed up.
//! - After writing, and when it closes, the window posts the registered
//!   message [`REFRESH_MESSAGE`] to the tray window, which then reads all
//!   devices again.

use std::ptr;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;
use windows_sys::Win32::System::Threading::OpenMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, PostMessageW, RegisterWindowMessageW,
};

use crate::to_wide;

/// Held by the configuration window while it runs.
pub const CONFIG_MUTEX: &str = "Local\\Feder.Config";
/// Window class of the tray's hidden window.
pub const TRAY_WINDOW_CLASS: &str = "FederTrayWindow";
/// Registered message: "read all devices again".
pub const REFRESH_MESSAGE: &str = "Feder.Refresh";

/// Whether the configuration window is running.
pub fn config_window_open() -> bool {
    let name = to_wide(CONFIG_MUTEX);
    // SAFETY: `name` is NUL-terminated; only SYNCHRONIZE access is requested.
    let handle = unsafe { OpenMutexW(SYNCHRONIZE, 0, name.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    // SAFETY: `handle` was just opened by us and is closed exactly once.
    unsafe { CloseHandle(handle) };
    true
}

/// The registered refresh message (0 if registration failed).
pub fn refresh_message() -> u32 {
    let name = to_wide(REFRESH_MESSAGE);
    // SAFETY: `name` is NUL-terminated.
    unsafe { RegisterWindowMessageW(name.as_ptr()) }
}

/// Asks a running tray to read all devices again. Does nothing if the tray
/// is not running.
pub fn request_tray_refresh() {
    let class = to_wide(TRAY_WINDOW_CLASS);
    // SAFETY: `class` is NUL-terminated; no window title filter.
    let hwnd = unsafe { FindWindowW(class.as_ptr(), ptr::null()) };
    let message = refresh_message();
    if hwnd.is_null() || message == 0 {
        return;
    }
    // SAFETY: posting a registered message without pointers is always safe;
    // a failure only means the tray does not refresh.
    unsafe { PostMessageW(hwnd, message, 0, 0) };
}
