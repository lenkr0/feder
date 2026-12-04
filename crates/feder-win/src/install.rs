//! The installed copy of Feder (Feder Setup): its entry under "Installed
//! apps" in `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Feder`.

use std::path::{Path, PathBuf};

use crate::registry;

/// Uninstall entry written by Feder Setup.
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Feder";

/// Argument of the Start menu shortcut: the configuration window also
/// starts the tray if it is not running.
pub const START_TRAY: &str = "--start-tray";

/// The folder Feder Setup installed to, if there is an installation.
pub fn installed_dir() -> Option<PathBuf> {
    registry::read_string(UNINSTALL_KEY, "InstallLocation").map(PathBuf::from)
}

/// `true` if `dir` is the installed copy.
pub fn is_installed_dir(dir: &Path) -> bool {
    let canonical = |p: &Path| std::fs::canonicalize(p).ok();
    installed_dir().is_some_and(|i| canonical(&i).is_some() && canonical(&i) == canonical(dir))
}

/// After an update of the installed copy: the version shown in "Installed
/// apps". Does nothing for a portable copy.
pub fn update_version(dir: &Path, version: &str) {
    if is_installed_dir(dir)
        && let Err(e) = registry::write_string(UNINSTALL_KEY, "DisplayVersion", version)
    {
        log::warn!("cannot update the installed version: {e}");
    }
}
