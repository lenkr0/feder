//! Updates in the configuration window: status, "search now" and
//! "install". The tray checks once a day and leaves its result in
//! `%LOCALAPPDATA%\Feder\update.toml`; installing always starts here.
//!
//! Installing loads the release's setup and verifies it against the signed
//! manifest (see `feder_win::update`), starts it in update mode and closes
//! this window. The setup ends the tray, replaces the files and starts the
//! new tray and a new window (`--updated`).

use std::path::PathBuf;

use feder_core::update::{UpdateState, Version, unix_now};
use feder_core::{tr, trf};
use feder_win::update::{self, UpdateError};
use slint::ComponentHandle;

use crate::ui::AppWindow;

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

/// "3 hours ago" and the like.
fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => tr!("just now", "gerade eben").into(),
        60..120 => tr!("a minute ago", "vor einer Minute").into(),
        120..3600 => trf!("{} minutes ago", "vor {} Minuten", seconds / 60),
        3600..7200 => tr!("an hour ago", "vor einer Stunde").into(),
        7200..86_400 => trf!("{} hours ago", "vor {} Stunden", seconds / 3600),
        86_400..172_800 => tr!("yesterday", "gestern").into(),
        _ => trf!("{} days ago", "vor {} Tagen", seconds / 86_400),
    }
}

/// The status line for a state without a running search or download.
fn idle_text(state: &UpdateState) -> String {
    let current = Version::current();
    if let Some(version) = state.newer() {
        return trf!(
            "Feder {version} is available. You have {current}.",
            "Feder {version} ist verfügbar. Du hast {current}."
        );
    }
    match state.checked {
        Some(t) => {
            let when = ago(unix_now().saturating_sub(t));
            trf!(
                "Feder {current} is up to date. Last checked {when}.",
                "Feder {current} ist aktuell. Zuletzt gesucht {when}."
            )
        }
        None => trf!(
            "Feder {current} – not checked for updates yet.",
            "Feder {current} – noch nicht nach Updates gesucht."
        ),
    }
}

fn error_text(e: &UpdateError) -> String {
    match e {
        UpdateError::NotPublished => tr!(
            "There's no published version with update files yet. Updates will work as soon as Feder's releases are public on GitHub.",
            "Es gibt noch keine veröffentlichte Version mit Update-Dateien. Updates funktionieren, sobald die Releases von Feder auf GitHub öffentlich sind."
        )
        .into(),
        UpdateError::Http(e) => trf!(
            "Can't connect to GitHub ({e}).",
            "Keine Verbindung zu GitHub ({e})."
        ),
        UpdateError::BadSignature => tr!(
            "The update's signature doesn't match; Feder won't install it.",
            "Die Signatur des Updates stimmt nicht; Feder installiert es nicht."
        )
        .into(),
        UpdateError::BadManifest(e) => trf!(
            "The update description is invalid ({e}); Feder won't install anything.",
            "Die Update-Beschreibung ist ungültig ({e}); Feder installiert nichts."
        ),
        UpdateError::BadFile(name) => trf!(
            "{name} doesn't match the signed description; Feder won't install anything.",
            "{name} passt nicht zur signierten Beschreibung; Feder installiert nichts."
        ),
        UpdateError::Io(e) => trf!(
            "Couldn't save or start the update ({e}).",
            "Das Update ließ sich nicht speichern oder starten ({e})."
        ),
    }
}

/// After a language switch: the status line in the new language (unless a
/// search or download is running and will write its own).
pub fn retranslate(app: &AppWindow) {
    if app.get_demo() {
        show_demo(app);
    } else if !app.get_update_busy() && app.get_update_possible() {
        show_idle(app);
    }
}

fn show_demo(app: &AppWindow) {
    app.set_update_status(
        tr!(
            "There are no updates in the design preview.",
            "In der Designprobe gibt es keine Updates."
        )
        .into(),
    );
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
        show_demo(app);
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
        let current = Version::current();
        app.set_update_status(
            trf!(
                "Feder has been updated to {current}.",
                "Feder wurde auf {current} aktualisiert."
            )
            .into(),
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
    app.set_update_status(tr!("Checking for updates…", "Suche nach Updates …").into());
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

/// Loads and verifies the newest setup, starts it and closes this window.
fn install(app: &AppWindow) {
    if app.get_update_busy() {
        return;
    }
    if app.get_busy() || app.get_dirty() {
        app.set_update_status(
            tr!(
                "Please apply or discard your open changes first, then install.",
                "Bitte erst die offenen Änderungen übernehmen oder verwerfen, dann installieren."
            )
            .into(),
        );
        return;
    }
    let (Some(target), Some(downloads)) = (update::install_dir(), download_dir()) else {
        return;
    };
    app.set_update_busy(true);
    app.set_update_status(tr!("Looking for the update…", "Update wird gesucht …").into());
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
            let setup = update::download(&base, &manifest, &downloads, &mut |done, total| {
                let percent = done * 100 / total.max(1);
                if percent != shown {
                    shown = percent;
                    let weak = progress_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = weak.upgrade() {
                            app.set_update_status(
                                trf!(
                                    "Downloading Feder {version}… {percent}%",
                                    "Feder {version} wird geladen … {percent} %"
                                )
                                .into(),
                            );
                        }
                    });
                }
            })?;
            log::info!("update {version} downloaded and verified; starting the setup");
            update::start_setup(&setup, &target)?;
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
                    // The setup waits for this window to close.
                    app.set_update_status(
                        trf!(
                            "Installing Feder {version}…",
                            "Feder {version} wird installiert …"
                        )
                        .into(),
                    );
                    let _ = slint::quit_event_loop();
                }
                Ok(_) => {
                    let current = Version::current();
                    app.set_update_status(
                        trf!(
                            "Feder {current} is up to date.",
                            "Feder {current} ist aktuell."
                        )
                        .into(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_read_naturally() {
        assert_eq!(ago(5), "just now");
        assert_eq!(ago(90), "a minute ago");
        assert_eq!(ago(5 * 60), "5 minutes ago");
        assert_eq!(ago(90 * 60), "an hour ago");
        assert_eq!(ago(5 * 3600), "5 hours ago");
        assert_eq!(ago(30 * 3600), "yesterday");
        assert_eq!(ago(3 * 86_400), "3 days ago");
    }

    #[test]
    fn status_lines() {
        let newer = UpdateState {
            available: Some("99.0.0".into()),
            ..UpdateState::default()
        };
        assert!(idle_text(&newer).starts_with("Feder 99.0.0 is available."));
        let never = UpdateState::default();
        assert!(idle_text(&never).contains("not checked for updates yet"));
        let checked = UpdateState {
            checked: Some(unix_now()),
            ..UpdateState::default()
        };
        assert!(idle_text(&checked).contains("is up to date. Last checked just now."));
    }
}
