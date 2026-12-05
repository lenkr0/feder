//! Installing, updating and removing Feder for the current user only
//! (HKCU, `%LOCALAPPDATA%\Programs`), without admin rights.
//!
//! Adapted from Hora (https://github.com/lenkr0/hora, crates/setup/src/
//! install.rs), MIT License, by the same author.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use feder_core::{tr, trf};
use feder_win::install::{START_TRAY, UNINSTALL_KEY};
use feder_win::{autostart, coordination, registry};

use crate::payload::Payload;
use crate::win;

pub const TRAY: &str = "feder-tray.exe";
pub const CONFIG: &str = "feder-config.exe";
pub const ICON: &str = "feder.ico";
pub const UNINSTALLER: &str = "uninstall.exe";
/// Name of the autostart entry; the same as the tray's own switch.
const AUTOSTART_NAME: &str = "Feder";
const LINK: &str = "Feder.lnk";
/// Comment of the shortcuts (shown as their tooltip).
fn description() -> &'static str {
    tr!(
        "Battery levels and settings for mice, keyboards and headphones",
        "Akkustand und Einstellungen für Mäuse, Tastaturen und Kopfhörer"
    )
}
/// Files of an installation besides the payload's exes.
const OTHER_FILES: &[&str] = &[
    "feder-probe.exe",
    ICON,
    "LICENSE",
    "THIRD_PARTY.md",
    "feder-tray.exe.old",
    "feder-config.exe.old",
    "feder-probe.exe.old",
];

/// An existing installation.
#[derive(Clone, Debug)]
pub struct Installed {
    pub dir: PathBuf,
    pub version: String,
}

pub fn installed() -> Option<Installed> {
    let dir = feder_win::install::installed_dir()?;
    dir.join(TRAY).is_file().then(|| Installed {
        version: registry::read_string(UNINSTALL_KEY, "DisplayVersion").unwrap_or_default(),
        dir,
    })
}

/// `%LOCALAPPDATA%\Programs\Feder`.
pub fn default_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Programs")
        .join("Feder")
}

/// A chosen general folder (e.g. `D:\Apps`) gets "Feder" appended, as with
/// other installers.
pub fn with_app_folder(chosen: &Path) -> PathBuf {
    let named = chosen
        .file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("feder"));
    if named || chosen.join(TRAY).is_file() {
        chosen.to_path_buf()
    } else {
        chosen.join("Feder")
    }
}

fn start_menu_link() -> Option<PathBuf> {
    win::start_menu_programs().map(|d| d.join(LINK))
}

fn desktop_link() -> Option<PathBuf> {
    win::desktop().map(|d| d.join(LINK))
}

/// Autostart and desktop shortcut of the installation in `dir` as they are
/// now (an update keeps them).
pub fn current_choices(dir: &Path) -> (bool, bool) {
    (
        autostart::is_enabled(AUTOSTART_NAME, &dir.join(TRAY)),
        desktop_link().is_some_and(|link| link.exists()),
    )
}

#[derive(Clone, Debug)]
pub struct Options {
    pub dir: PathBuf,
    pub autostart: bool,
    pub desktop: bool,
}

/// Progress (0 to 1) and what happens.
pub type Report<'a> = &'a dyn Fn(f32, String);

/// Ends the tray and waits until the exes in `dir` can be replaced.
fn quit_running(dir: &Path) -> Result<(), String> {
    if coordination::tray_running() {
        coordination::request_tray_quit();
        let started = Instant::now();
        while coordination::tray_running() && started.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    for exe in [TRAY, CONFIG] {
        wait_writable(&dir.join(exe), Duration::from_secs(8))?;
    }
    Ok(())
}

/// A running exe cannot be opened for writing.
fn wait_writable(file: &Path, timeout: Duration) -> Result<(), String> {
    let started = Instant::now();
    loop {
        match std::fs::OpenOptions::new().write(true).open(file) {
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(_) => {
                return Err(tr!(
                    "Feder is still running. Please close the Feder window and try again.",
                    "Feder läuft noch. Bitte das Feder-Fenster schließen und es noch einmal versuchen."
                )
                .into());
            }
        }
    }
}

fn write_retrying(path: &Path, data: &[u8]) -> Result<(), String> {
    let started = Instant::now();
    loop {
        match std::fs::write(path, data) {
            Ok(()) => return Ok(()),
            Err(_) if started.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) => {
                return Err(trf!(
                    "Cannot write {}: {e}",
                    "{} lässt sich nicht schreiben: {e}",
                    path.display()
                ));
            }
        }
    }
}

fn folder_size_kb(dir: &Path) -> u32 {
    let bytes: u64 = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum();
    u32::try_from(bytes / 1024).unwrap_or(u32::MAX)
}

/// Feder's own updater starts the setup and then closes its window; this
/// waits until it is gone (at most 20 seconds).
pub fn wait_for_window_closed(report: Report) {
    if !coordination::config_window_open() {
        return;
    }
    report(
        0.01,
        tr!(
            "Waiting for the Feder window to close …",
            "Warten, bis sich das Feder-Fenster schließt …"
        )
        .into(),
    );
    let started = Instant::now();
    while coordination::config_window_open() && started.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Updates the portable copy in `dir`: replaces its program files and
/// registers nothing (no shortcuts, no uninstaller, autostart untouched).
pub fn update_portable(payload: &Payload, dir: &Path, report: Report) -> Result<(), String> {
    report(0.02, tr!("Closing Feder …", "Feder wird beendet …").into());
    quit_running(dir)?;
    // The icon is only for the shortcuts of an installation.
    let files: Vec<_> = payload.files.iter().filter(|f| f.path != ICON).collect();
    let total = files
        .iter()
        .map(|f| f.data.len() as u64)
        .sum::<u64>()
        .max(1) as f32;
    let mut done = 0u64;
    for file in files {
        report(
            0.05 + 0.9 * done as f32 / total,
            trf!("Replacing {} …", "{} wird ersetzt …", file.path),
        );
        write_retrying(&dir.join(&file.path), &file.data)?;
        done += file.data.len() as u64;
    }
    report(1.0, tr!("Done", "Fertig").into());
    Ok(())
}

/// Copies the program files, the uninstaller and the shortcuts and
/// registers Feder under "Installed apps".
pub fn install(
    payload: &Payload,
    stub: &[u8],
    opts: &Options,
    version: &str,
    report: Report,
) -> Result<(), String> {
    let dir = &opts.dir;
    report(0.02, tr!("Closing Feder …", "Feder wird beendet …").into());
    quit_running(dir)?;

    std::fs::create_dir_all(dir).map_err(|e| {
        trf!(
            "Cannot create the folder {}: {e}",
            "Der Ordner {} lässt sich nicht anlegen: {e}",
            dir.display()
        )
    })?;
    let total = payload.total_size().max(1) as f32;
    let mut done = 0u64;
    for file in &payload.files {
        report(
            0.05 + 0.75 * done as f32 / total,
            trf!("Copying {} …", "{} wird kopiert …", file.path),
        );
        write_retrying(&dir.join(&file.path), &file.data)?;
        done += file.data.len() as u64;
    }

    report(
        0.84,
        tr!(
            "Setting up the uninstaller …",
            "Deinstallation wird eingerichtet …"
        )
        .into(),
    );
    write_retrying(&dir.join(UNINSTALLER), stub)?;

    report(
        0.9,
        tr!(
            "Adding Feder to the Start menu …",
            "Feder kommt ins Startmenü …"
        )
        .into(),
    );
    let (config, icon) = (dir.join(CONFIG), dir.join(ICON));
    if let Some(link) = start_menu_link() {
        win::create_shortcut(&link, &config, START_TRAY, &icon, description()).map_err(|e| {
            trf!(
                "Cannot create the Start menu entry: {e}",
                "Der Startmenü-Eintrag ließ sich nicht anlegen: {e}"
            )
        })?;
    }
    if let Some(link) = desktop_link() {
        if opts.desktop {
            win::create_shortcut(&link, &config, START_TRAY, &icon, description()).map_err(
                |e| {
                    trf!(
                        "Cannot create the desktop shortcut: {e}",
                        "Die Desktop-Verknüpfung ließ sich nicht anlegen: {e}"
                    )
                },
            )?;
        } else {
            let _ = std::fs::remove_file(&link);
        }
    }

    report(
        0.95,
        tr!("Registering Feder …", "Feder wird eingetragen …").into(),
    );
    let uninstaller = dir.join(UNINSTALLER);
    let strings = [
        ("DisplayName", "Feder".to_owned()),
        ("DisplayVersion", version.to_owned()),
        ("Publisher", "lenkr0".to_owned()),
        ("DisplayIcon", icon.display().to_string()),
        ("InstallLocation", dir.display().to_string()),
        ("URLInfoAbout", "https://github.com/lenkr0/feder".to_owned()),
        ("UninstallString", format!("\"{}\"", uninstaller.display())),
        (
            "QuietUninstallString",
            format!("\"{}\" /S", uninstaller.display()),
        ),
    ];
    for (name, value) in strings {
        registry::write_string(UNINSTALL_KEY, name, &value).map_err(|e| e.to_string())?;
    }
    for (name, value) in [
        ("NoModify", 1),
        ("NoRepair", 1),
        ("EstimatedSize", folder_size_kb(dir)),
    ] {
        registry::write_dword(UNINSTALL_KEY, name, value).map_err(|e| e.to_string())?;
    }
    let tray = dir.join(TRAY);
    if opts.autostart {
        autostart::enable(AUTOSTART_NAME, &tray).map_err(|e| e.to_string())?;
    } else if autostart::is_enabled(AUTOSTART_NAME, &tray) {
        autostart::disable(AUTOSTART_NAME).map_err(|e| e.to_string())?;
    }
    report(1.0, tr!("Done", "Fertig").into());
    Ok(())
}

/// Removes Feder from `dir`. `keep_self`: the running uninstaller lives in
/// `dir` and cannot delete itself ([`schedule_cleanup`] does that later).
pub fn uninstall(
    dir: &Path,
    delete_data: bool,
    keep_self: bool,
    report: Report,
) -> Result<(), String> {
    report(0.05, tr!("Closing Feder …", "Feder wird beendet …").into());
    quit_running(dir)?;

    report(0.3, "Dateien werden entfernt …".into());
    for name in [TRAY, CONFIG] {
        let file = dir.join(name);
        if file.exists() {
            std::fs::remove_file(&file).map_err(|e| {
                trf!(
                    "Cannot delete {}: {e}",
                    "{} lässt sich nicht löschen: {e}",
                    file.display()
                )
            })?;
        }
    }
    for name in OTHER_FILES {
        let _ = std::fs::remove_file(dir.join(name));
    }
    if !keep_self {
        let _ = std::fs::remove_file(dir.join(UNINSTALLER));
    }

    report(
        0.6,
        tr!(
            "Removing shortcuts and entries …",
            "Verknüpfungen und Einträge werden entfernt …"
        )
        .into(),
    );
    for link in [start_menu_link(), desktop_link()].into_iter().flatten() {
        let _ = std::fs::remove_file(link);
    }
    if autostart::is_enabled(AUTOSTART_NAME, &dir.join(TRAY)) {
        let _ = autostart::disable(AUTOSTART_NAME);
    }
    let _ = registry::delete_tree(UNINSTALL_KEY);

    if delete_data {
        report(
            0.8,
            tr!(
                "Deleting settings and backups …",
                "Einstellungen und Sicherungen werden gelöscht …"
            )
            .into(),
        );
        for data in [feder_win::paths::config_dir(), feder_win::paths::data_dir()]
            .into_iter()
            .flatten()
        {
            let _ = std::fs::remove_dir_all(data);
        }
    }
    // Remove the folder if it is empty; foreign files stay.
    let _ = std::fs::remove_dir(dir);
    report(1.0, tr!("Done", "Fertig").into());
    Ok(())
}

/// After exiting: deletes the uninstaller itself and the then empty folder.
pub fn schedule_cleanup(dir: &Path) {
    let me = dir.join(UNINSTALLER);
    let script = format!(
        "ping 127.0.0.1 -n 3 > nul & del /f /q \"{}\" & rmdir \"{}\"",
        me.display(),
        dir.display()
    );
    let _ = win::run_cmd_hidden(&script);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_folder_gets_feder_appended() {
        assert_eq!(
            with_app_folder(Path::new(r"D:\Apps")),
            PathBuf::from(r"D:\Apps\Feder")
        );
        assert_eq!(
            with_app_folder(Path::new(r"D:\Apps\Feder")),
            PathBuf::from(r"D:\Apps\Feder")
        );
        assert_eq!(
            with_app_folder(Path::new(r"D:\Apps\feder")),
            PathBuf::from(r"D:\Apps\feder")
        );
    }

    #[test]
    fn the_default_folder_is_per_user() {
        assert!(default_dir().ends_with(r"Programs\Feder"));
    }
}
