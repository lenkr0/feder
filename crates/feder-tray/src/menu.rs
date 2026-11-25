//! The tray context menu.

use std::ptr;

use feder_win::to_wide;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetSystemMetrics, MF_CHECKED, MF_GRAYED,
    MF_SEPARATOR, MF_STRING, PostMessageW, SM_MENUDROPALIGNMENT, SetForegroundWindow,
    SetMenuDefaultItem, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_NULL,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A clickable entry. `id` must not be 0.
    Action {
        id: u32,
        label: String,
        checked: bool,
        default: bool,
    },
    /// A grayed-out line of information.
    Info(String),
    Separator,
}

/// Shows the menu at screen position (x, y) and returns the chosen ID
/// (0 if the menu was dismissed). Blocks until the menu closes.
pub fn show(hwnd: HWND, items: &[Item], x: i32, y: i32) -> u32 {
    // SAFETY: creating an empty popup menu has no preconditions.
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return 0;
    }
    for item in items {
        // SAFETY: `menu` is valid; AppendMenuW copies the string.
        unsafe {
            match item {
                Item::Action {
                    id,
                    label,
                    checked,
                    default,
                } => {
                    let flags = MF_STRING | if *checked { MF_CHECKED } else { 0 };
                    AppendMenuW(menu, flags, *id as usize, to_wide(label).as_ptr());
                    if *default {
                        SetMenuDefaultItem(menu, *id, 0);
                    }
                }
                Item::Info(text) => {
                    AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, to_wide(text).as_ptr());
                }
                Item::Separator => {
                    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
                }
            }
        }
    }
    // SAFETY: standard tray menu sequence: the window must be in the foreground
    // so the menu closes when the user clicks elsewhere, and WM_NULL afterwards
    // works around a known Windows quirk.
    unsafe {
        let align = if GetSystemMetrics(SM_MENUDROPALIGNMENT) != 0 {
            TPM_RIGHTALIGN
        } else {
            TPM_LEFTALIGN
        };
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenuEx(
            menu,
            align | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            x,
            y,
            hwnd,
            ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        u32::try_from(chosen).unwrap_or(0)
    }
}
