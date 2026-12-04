//! Updates in the configuration window: status, "search now" and
//! "install". The tray checks once a day and leaves its result in
//! `%LOCALAPPDATA%\Feder\update.toml`; installing always starts here.
//!
//! Installing loads and verifies the files (see `feder_win::update`), ends
//! the tray, replaces the exes, starts the new tray and a new window
//! (`--updated`) and closes this one.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use feder_core::update::{UpdateState, Version, unix_now};
use feder_win::coordination;
use feder_win::update::{self, UpdateError};
use slint::ComponentHandle;

use crate::ui::AppWindow;

/// How long the tray gets to end before the exes are replaced.
const TRAY_QUIT_WAIT: Duration = Duration::from_secs(10);

fn state_file() -> Option<PathBuf> {
    feder_win::paths::data_dir().map(|d| d.join("update.toml"))
}

fn download_dir() -> Option<PathBuf> {
    feder_win::paths::data_dir().map(|d| d.join("updates"))
}

fn load_state() -> UpdateState {
    state_file()
        .map(|p| UpdateState::load(&p))
        .unwrap_or_default()
}

fn save_state(state: &UpdateState) {
    if let Some(path) = state_file()
        && let Err(e) = state.save(&path)
    {
        log::warn!("cannot save the update state: {e}");
    }
}

/// "vor 3 Stunden" and the like.
fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "gerade eben".into(),
        60..3600 => format!("vor {} Minuten", seconds / 60),
        3600..7200 => "vor einer Stunde".into(),
        7200..86_400 => format!("vor {} Stunden", seconds / 3600),
        86_400..172_800 => "gestern".into(),
        _ => format!("vor {} Tagen", seconds / 86_400),
    }
}

/// The status line for a state without a running search or download.
fn idle_text(state: &UpdateState) -> String {
    if let Some(version) = state.newer() {
        return format!(
            "Feder {version} ist verfügbar. Du hast {}.",
            Version::current()
        );
    }
    match state.checked {
        Some(t) => format!(
            "Feder {} ist aktuell. Zuletzt gesucht {}.",
            Version::current(),
            ago(unix_now().saturating_sub(t))
        ),
        None => format!(
            "Feder {} – noch nicht nach Updates gesucht.",
            Version::current()
        ),
    }
}

fn error_text(e: &UpdateError) -> String {
    match e {
        UpdateError::NotPublished => "Es gibt noch keine veröffentlichte Version mit Update-Dateien. Updates funktionieren, sobald die Releases von Feder auf GitHub öffentlich sind.".into(),
        UpdateError::Http(e) => format!("Keine Verbindung zu GitHub ({e})."),
        UpdateError::BadSignature => "Die Signatur des Updates stimmt nicht; Feder installiert es nicht.".into(),
        UpdateError::BadManifest(e) => format!("Die Update-Beschreibung ist ungültig ({e}); Feder installiert nichts."),
        UpdateError::BadFile(name) => format!("{name} passt nicht zur signierten Beschreibung; Feder installiert nichts."),
        UpdateError::Io(e) => format!("Die Dateien ließen sich nicht ersetzen ({e}). Liegt Feder in einem schreibgeschützten Ordner?"),
    }
}

fn show_idle(app: &AppWindow) {
    let state = load_state();
    app.set_update_version(
        state
            .newer()
            .map(|v| v.to_string())
            .unwrap_or_default()
            .into(),
    );
    app.set_update_status(idle_text(&state).into());
}

/// Wires the update controls. `args` are the command line arguments.
pub fn start(app: &AppWindow, demo: bool, args: &[String]) {
    if demo {
        app.set_update_possible(false);
        app.set_update_status("In der Designprobe gibt es keine Updates.".into());
        return;
    }
    if let Some(dir) = update::install_dir() {
        update::cleanup(&dir, download_dir().as_deref());
    }
    app.set_update_possible(true);
    show_idle(app);

    let weak = app.as_weak();
    app.on_update_search(move || {
        if let Some(app) = weak.upgrade() {
            search(&app);
        }
    });
    let weak = app.as_weak();
    app.on_update_install(move || {
        if let Some(app) = weak.upgrade() {
            install(&app);
        }
    });

    if args.iter().any(|a| a == "--updated") {
        app.set_settings_open(true);
        app.set_update_status(
            format!("Feder wurde auf {} aktualisiert.", Version::current()).into(),
        );
    } else if args.iter().any(|a| a == "--update") {
        app.set_settings_open(true);
        install(app);
    }
}

/// Looks for a newer version now.
fn search(app: &AppWindow) {
    if app.get_update_busy() {
        return;
    }
    app.set_update_busy(true);
    app.set_update_status("Suche nach Updates …".into());
    let weak = app.as_weak();
    std::thread::spawn(move || {
        let result = update::check(&update::base_url());
        let _ = slint::invoke_from_event_loop(move || {
            let Some(app) = weak.upgrade() else { return };
            app.set_update_busy(false);
            match result {
                Ok(manifest) => {
                    let mut state = load_state();
                    state.checked = Some(unix_now());
                    state.available = (manifest.version > Version::current())
                        .then(|| manifest.version.to_string());
                    save_state(&state);
                    show_idle(&app);
                }
                Err(e) => {
                    log::info!("update search failed: {e}");
                    app.set_update_status(error_text(&e).into());
                }
            }
        });
    });
}

/// Loads, verifies and installs the newest version, then restarts Feder.
fn install(app: &AppWindow) {
    if app.get_update_busy() {
        return;
    }
    if app.get_busy() || app.get_dirty() {
        app.set_update_status(
            "Bitte erst die offenen Änderungen übernehmen oder verwerfen, dann installieren."
                .into(),
        );
        return;
    }
    let (Some(target), Some(downloads)) = (update::install_dir(), download_dir()) else {
        return;
    };
    app.set_update_busy(true);
    app.set_update_status("Update wird gesucht …".into());
    let weak = app.as_weak();
    let progress_weak = weak.clone();
    std::thread::spawn(move || {
        let result = (|| -> Result<Version, UpdateError> {
            let base = update::base_url();
            let manifest = update::check(&base)?;
            if manifest.version <= Version::current() {
                return Ok(manifest.version);
            }
            let version = manifest.version;
            let mut shown = u64::MAX;
            let stage = update::download(&base, &manifest, &downloads, &mut |done, total| {
                let percent = done * 100 / total.max(1);
                if percent != shown {
                    shown = percent;
                    let weak = progress_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = weak.upgrade() {
                            app.set_update_status(
                                format!("Feder {version} wird geladen … {percent} %").into(),
                            );
                        }
                    });
                }
            })?;
            log::info!("update {version} downloaded and verified; replacing the exes");
            let tray_was_running = coordination::tray_running();
            if tray_was_running {
                coordination::request_tray_quit();
                let deadline = Instant::now() + TRAY_QUIT_WAIT;
                while coordination::tray_running() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            let installed = update::install(&stage, &manifest, &target);
            // The tray from the folder: the new one, or the old one again.
            if tray_was_running {
                let _ = std::process::Command::new(target.join("feder-tray.exe")).spawn();
            }
            installed?;
            log::info!("update {version} installed");
            Ok(version)
        })();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(app) = weak.upgrade() else { return };
            app.set_update_busy(false);
            match result {
                Ok(version) if version > Version::current() => {
                    let mut state = load_state();
                    state.checked = Some(unix_now());
                    state.available = None;
                    save_state(&state);
                    restart(&target);
                }
                Ok(_) => {
                    app.set_update_status(
                        format!("Feder {} ist aktuell.", Version::current()).into(),
                    );
                }
                Err(e) => {
                    log::warn!("update failed: {e}");
                    app.set_update_status(error_text(&e).into());
                }
            }
        });
    });
}

/// Starts the new window and closes this one.
fn restart(target: &std::path::Path) {
    match std::process::Command::new(target.join("feder-config.exe"))
        .arg("--updated")
        .spawn()
    {
        Ok(_) => {
            let _ = slint::quit_event_loop();
        }
        Err(e) => log::warn!("cannot start the new window: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_read_naturally() {
        assert_eq!(ago(5), "gerade eben");
        assert_eq!(ago(5 * 60), "vor 5 Minuten");
        assert_eq!(ago(90 * 60), "vor einer Stunde");
        assert_eq!(ago(5 * 3600), "vor 5 Stunden");
        assert_eq!(ago(30 * 3600), "gestern");
        assert_eq!(ago(3 * 86_400), "vor 3 Tagen");
    }

    #[test]
    fn status_lines() {
        let newer = UpdateState {
            available: Some("99.0.0".into()),
            ..UpdateState::default()
        };
        assert!(idle_text(&newer).starts_with("Feder 99.0.0 ist verfügbar."));
        let never = UpdateState::default();
        assert!(idle_text(&never).contains("noch nicht nach Updates gesucht"));
        let checked = UpdateState {
            checked: Some(unix_now()),
            ..UpdateState::default()
        };
        assert!(idle_text(&checked).contains("ist aktuell. Zuletzt gesucht gerade eben."));
    }
}
