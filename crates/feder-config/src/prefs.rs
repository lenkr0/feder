//! The settings page: language, colour scheme and the update check switch,
//! stored in `%APPDATA%\Feder\settings.toml`.

use feder_core::{Language, Scheme, Settings, i18n};
use feder_win::coordination;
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

fn language_of(index: i32) -> Language {
    if index == 1 {
        Language::De
    } else {
        Language::En
    }
}

/// Switches the texts made from now on and the window's own texts.
fn apply_language(language: Language) {
    i18n::set(language);
    if let Err(e) = slint::select_bundled_translation(i18n::code()) {
        log::warn!("cannot select the translation {}: {e:?}", i18n::code());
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
/// and wires the settings page. `retranslate` renews the texts made in Rust
/// after the language changed.
pub fn start(app: &AppWindow, forced: Option<i32>, retranslate: impl Fn(&AppWindow) + 'static) {
    let settings = feder_win::paths::settings_file()
        .map(|p| Settings::load(&p))
        .unwrap_or_default();
    apply_language(settings.language);
    app.set_language_choice(i32::from(settings.language.is_german()));
    let weak = app.as_weak();
    app.on_language_changed(move |index| {
        let language = language_of(index);
        apply_language(language);
        store("language", language.key());
        if let Some(app) = weak.upgrade() {
            retranslate(&app);
        }
        // The tray reads the setting again.
        coordination::request_tray_refresh();
    });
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
    fn language_indices() {
        assert_eq!(language_of(0), Language::En);
        assert_eq!(language_of(1), Language::De);
        assert_eq!(i32::from(language_of(1).is_german()), 1);
    }

    #[test]
    fn scheme_indices_round_trip() {
        for scheme in [Scheme::System, Scheme::Light, Scheme::Dark] {
            assert_eq!(scheme_of(scheme_index(scheme)), scheme);
        }
    }
}
