//! Windows parts of the setup: shortcuts and the folder dialog (COM), the
//! Start menu and desktop folders, starting programs on their own.
//!
//! Adapted from Hora (https://github.com/lenkr0/hora, crates/setup/src/
//! win.rs), MIT License, by the same author.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    IShellItem, IShellLinkW, KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHGetKnownFolderPath,
    SIGDN_FILESYSPATH, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

fn com() {
    // SAFETY: initialising COM again on the same thread is allowed.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    com();
    // SAFETY: the returned buffer is freed with CoTaskMemFree.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let result = path.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(path.0 as *const _));
        result
    }
}

/// `...\Start Menu\Programs` of the current user.
pub fn start_menu_programs() -> Option<PathBuf> {
    known_folder(&FOLDERID_Programs)
}

/// The current user's desktop (also when OneDrive moved it).
pub fn desktop() -> Option<PathBuf> {
    known_folder(&FOLDERID_Desktop)
}

/// Creates or replaces the shortcut `link` to `target args` with `icon`.
pub fn create_shortcut(
    link: &Path,
    target: &Path,
    args: &str,
    icon: &Path,
    description: &str,
) -> Result<(), String> {
    com();
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let dir = target.parent().unwrap_or(target);
    // SAFETY: COM calls with valid strings; windows-rs releases the
    // interfaces.
    unsafe {
        let shell: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        shell
            .SetPath(&HSTRING::from(target.as_os_str()))
            .and_then(|_| shell.SetArguments(&HSTRING::from(args)))
            .and_then(|_| shell.SetWorkingDirectory(&HSTRING::from(dir.as_os_str())))
            .and_then(|_| shell.SetDescription(&HSTRING::from(description)))
            .and_then(|_| shell.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0))
            .map_err(|e| e.to_string())?;
        let file: IPersistFile = shell.cast().map_err(|e| e.to_string())?;
        file.Save(&HSTRING::from(link.as_os_str()), true)
            .map_err(|e| e.to_string())
    }
}

/// Lets the user pick a folder; `None` if cancelled. `owner`: the setup
/// window, which stays blocked while the dialog is open.
pub fn pick_folder(owner: Option<isize>, start: &Path, title: &str) -> Option<PathBuf> {
    com();
    // SAFETY: COM calls; the path buffer is freed with CoTaskMemFree.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_PICKFOLDERS).ok()?;
        let _ = dialog.SetTitle(&HSTRING::from(title));
        let mut folder = Some(start);
        while let Some(f) = folder {
            if f.is_dir() {
                if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                    &HSTRING::from(f.as_os_str()),
                    None,
                ) {
                    let _ = dialog.SetFolder(&item);
                }
                break;
            }
            folder = f.parent();
        }
        dialog.Show(owner.map(|h| HWND(h as *mut _))).ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path.map(PathBuf::from)
    }
}

/// Starts a program independently of the setup.
pub fn launch(exe: &Path, args: &[&str]) -> Result<(), String> {
    std::process::Command::new(exe)
        .args(args)
        .current_dir(exe.parent().unwrap_or(exe))
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Runs a cmd.exe line without a window (cleaning up after uninstalling).
/// Passed unchanged: cmd.exe does not understand Rust's quoting (\").
pub fn run_cmd_hidden(line: &str) -> Result<(), String> {
    std::process::Command::new("cmd.exe")
        .raw_arg(format!("/d /c {line}"))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
