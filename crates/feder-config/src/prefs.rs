//! The settings page: colour scheme and the update check switch, stored in
//! `%APPDATA%\Feder\settings.toml`.

use feder_core::{Scheme, Settings};
use slint::ComponentHandle;

use crate::ui::AppWindow;

fn scheme_index(scheme: Scheme) -> i32 {
    match scheme {
        Scheme::System => 0,
        Scheme::Light => 1,
        Scheme::Dark => 2,
    }
}

fn scheme_of(index: i32) -> Scheme {
    match index {
        1 => Scheme::Light,
        2 => Scheme::Dark,
        _ => Scheme::System,
    }
}

fn store(key: &str, value: impl Into<toml::Value>) {
    let Some(path) = feder_win::paths::settings_file() else {
        return;
    };
    if let Err(e) = Settings::store(&path, key, value) {
        log::warn!("cannot save {key}: {e}");
    }
}

/// Applies the stored settings (`forced` scheme from the command line wins)
/// and wires the settings page.
pub fn start(app: &AppWindow, forced: Option<i32>) {
    let settings = feder_win::paths::settings_file()
        .map(|p| Settings::load(&p))
        .unwrap_or_default();
    let scheme = forced.unwrap_or_else(|| scheme_index(settings.scheme));
    app.invoke_set_scheme(scheme);
    app.set_scheme_choice(scheme);
    app.set_update_check(settings.update_check);

    let weak = app.as_weak();
    app.on_scheme_changed(move |index| {
        if let Some(app) = weak.upgrade() {
            app.invoke_set_scheme(index);
        }
        store("scheme", scheme_of(index).key());
    });
    app.on_update_check_toggled(|on| store("update_check", on));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_indices_round_trip() {
        for scheme in [Scheme::System, Scheme::Light, Scheme::Dark] {
            assert_eq!(scheme_of(scheme_index(scheme)), scheme);
        }
    }
}
