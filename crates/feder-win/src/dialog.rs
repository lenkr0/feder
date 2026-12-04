//! The Windows file dialog.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};

use crate::wide::to_wide;

/// Longest path the dialog returns (in UTF-16 units).
const MAX_PATH_LEN: usize = 32 * 1024;

/// Shows the "Open" dialog and returns the chosen file, or `None` if the
/// user cancelled. `filters` are (description, pattern) pairs such as
/// `("VIA-Definition", "*.json")`. Blocks until the dialog closes, so call it
/// from a thread that does not run the window.
pub fn open_file(title: &str, filters: &[(&str, &str)]) -> Option<PathBuf> {
    // "Description\0Pattern\0...\0\0"
    let mut filter: Vec<u16> = Vec::new();
    for (description, pattern) in filters {
        filter.extend(description.encode_utf16());
        filter.push(0);
        filter.extend(pattern.encode_utf16());
        filter.push(0);
    }
    filter.push(0);
    let title = to_wide(title);
    let mut file = vec![0u16; MAX_PATH_LEN];
    // SAFETY: OPENFILENAMEW is a plain C struct; zero is valid for every field.
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
    // SAFETY: every pointer in `ofn` refers to a buffer that outlives the call.
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return None;
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(PathBuf::from(OsString::from_wide(&file[..len])))
}
