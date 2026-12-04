//! Coordination between the tray and the configuration window, without an
//! IPC library:
//!
//! - While the configuration window runs it holds the mutex
//!   [`CONFIG_MUTEX`]. The tray pauses its Razer battery polls meanwhile,
//!   because feature reports of two processes would get mixed up.
//! - After writing, and when it closes, the window posts the registered
//!   message [`REFRESH_MESSAGE`] to the tray window, which then reads all
//!   devices again.
//! - Before an update replaces the exes, the window posts [`QUIT_MESSAGE`];
//!   the tray ends and releases [`TRAY_MUTEX`].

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
/// Held by the tray while it runs.
pub const TRAY_MUTEX: &str = "Local\\Feder.Tray";
/// Registered message: "quit now" (an update replaces the exes).
pub const QUIT_MESSAGE: &str = "Feder.Quit";
/// Window class of the tray's hidden window.
pub const TRAY_WINDOW_CLASS: &str = "FederTrayWindow";
/// Registered message: "read all devices again".
pub const REFRESH_MESSAGE: &str = "Feder.Refresh";

/// Whether the configuration window is running.
pub fn config_window_open() -> bool {
    mutex_exists(CONFIG_MUTEX)
}

/// Whether the tray is running.
pub fn tray_running() -> bool {
    mutex_exists(TRAY_MUTEX)
}

fn mutex_exists(name: &str) -> bool {
    let name = to_wide(name);
    // SAFETY: `name` is NUL-terminated; only SYNCHRONIZE access is requested.
    let handle = unsafe { OpenMutexW(SYNCHRONIZE, 0, name.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    // SAFETY: `handle` was just opened by us and is closed exactly once.
    unsafe { CloseHandle(handle) };
    true
}

fn register(name: &str) -> u32 {
    let name = to_wide(name);
    // SAFETY: `name` is NUL-terminated.
    unsafe { RegisterWindowMessageW(name.as_ptr()) }
}

/// The registered refresh message (0 if registration failed).
pub fn refresh_message() -> u32 {
    register(REFRESH_MESSAGE)
}

/// The registered quit message (0 if registration failed).
pub fn quit_message() -> u32 {
    register(QUIT_MESSAGE)
}

/// Posts `message` to the tray window; `false` if there is none.
fn post_to_tray(message: u32) -> bool {
    let class = to_wide(TRAY_WINDOW_CLASS);
    // SAFETY: `class` is NUL-terminated; no window title filter.
    let hwnd = unsafe { FindWindowW(class.as_ptr(), ptr::null()) };
    if hwnd.is_null() || message == 0 {
        return false;
    }
    // SAFETY: posting a registered message without pointers is always safe.
    unsafe { PostMessageW(hwnd, message, 0, 0) != 0 }
}

/// Asks a running tray to read all devices again. Does nothing if the tray
/// is not running.
pub fn request_tray_refresh() {
    post_to_tray(refresh_message());
}

/// Asks a running tray to end. Returns `false` if no tray window was found.
pub fn request_tray_quit() -> bool {
    post_to_tray(quit_message())
}
