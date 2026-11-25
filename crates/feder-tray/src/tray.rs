//! Thin wrappers around `Shell_NotifyIconW`.
//!
//! Icons are identified by `hWnd` + `uID`, not by GUID: a GUID registration
//! is bound to the exe path and breaks when the portable exe is moved.

use feder_win::fill_wide;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_RESPECT_QUIET_TIME, NIIF_WARNING,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{HICON, WM_APP};

/// Callback message for all tray icons.
pub const WM_TRAY: u32 = WM_APP + 1;

fn base(hwnd: HWND, uid: u32) -> NOTIFYICONDATAW {
    // SAFETY: NOTIFYICONDATAW is a plain C struct; all-zero is a valid empty value.
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = uid;
    data
}

/// Adds an icon and switches it to the modern (version 4) callback format.
pub fn add(hwnd: HWND, uid: u32, icon: HICON, tip: &str) -> bool {
    let mut data = base(hwnd, uid);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = icon;
    fill_wide(&mut data.szTip, tip);
    // SAFETY: `data` is fully initialized and lives for the call.
    let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) } != 0;
    if added {
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: as above.
        unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) };
    } else {
        log::warn!("Shell_NotifyIcon(NIM_ADD) failed for icon {uid}");
    }
    added
}

/// Updates the tooltip and, if given, the image of an icon.
pub fn update(hwnd: HWND, uid: u32, icon: Option<HICON>, tip: &str) -> bool {
    let mut data = base(hwnd, uid);
    data.uFlags = NIF_TIP | NIF_SHOWTIP;
    if let Some(icon) = icon {
        data.uFlags |= NIF_ICON;
        data.hIcon = icon;
    }
    fill_wide(&mut data.szTip, tip);
    // SAFETY: `data` is fully initialized and lives for the call.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 }
}

/// Removes an icon.
pub fn remove(hwnd: HWND, uid: u32) {
    let data = base(hwnd, uid);
    // SAFETY: `data` identifies the icon; failure (already gone) is harmless.
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
}

/// Shows a warning notification attached to an icon. Windows suppresses it
/// during quiet hours and full-screen apps.
pub fn notify(hwnd: HWND, uid: u32, title: &str, text: &str) {
    let mut data = base(hwnd, uid);
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_WARNING | NIIF_RESPECT_QUIET_TIME;
    fill_wide(&mut data.szInfoTitle, title);
    fill_wide(&mut data.szInfo, text);
    // SAFETY: `data` is fully initialized and lives for the call.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}
