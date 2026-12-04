//! UI texts in German and English.

use feder_core::Language;
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Debug)]
pub struct Strings {
    pub app: &'static str,
    pub open_config: &'static str,
    pub autostart: &'static str,
    pub quit: &'static str,
    pub charging: &'static str,
    pub full: &'static str,
    pub asleep: &'static str,
    pub no_battery: &'static str,
    pub no_devices: &'static str,
    pub low_title: &'static str,
    pub demo: &'static str,
    pub config_missing: &'static str,
    /// "{app} läuft – bitte beenden" (menu line).
    pub conflict_running: &'static str,
    pub conflict_title: &'static str,
    /// Balloon text; `{app}` is replaced.
    pub conflict_body: &'static str,
    /// Separator between number and percent sign ("87 %" in German, "87%" in English).
    pub percent_sep: &'static str,
    /// Menu entry; `{version}` is replaced.
    pub update_install: &'static str,
    pub update_title: &'static str,
    /// Balloon text; `{version}` is replaced.
    pub update_body: &'static str,
}

pub static DE: Strings = Strings {
    app: "Feder",
    open_config: "Konfiguration öffnen",
    autostart: "Mit Windows starten",
    quit: "Beenden",
    charging: "lädt",
    full: "voll",
    asleep: "schläft",
    no_battery: "kein Akku",
    no_devices: "Keine Geräte mit Akku verbunden",
    low_title: "Akku schwach",
    demo: "Demo-Modus",
    config_missing: "feder-config.exe wurde nicht gefunden. Sie muss im selben Ordner liegen wie feder-tray.exe.",
    conflict_running: "⚠ {app} läuft – bitte beenden",
    conflict_title: "Hersteller-Software läuft",
    conflict_body: "{app} spricht mit denselben Geräten und kann Einstellungen überschreiben. Bitte beenden, solange du Feder nutzt.",
    percent_sep: " ",
    update_install: "Update auf {version} installieren …",
    update_title: "Update verfügbar",
    update_body: "Feder {version} ist da. Installieren über das Menü im Infobereich oder in den Einstellungen.",
};

pub static EN: Strings = Strings {
    app: "Feder",
    open_config: "Open configuration",
    autostart: "Start with Windows",
    quit: "Quit",
    charging: "charging",
    full: "full",
    asleep: "asleep",
    no_battery: "no battery",
    no_devices: "No battery-powered devices connected",
    low_title: "Battery low",
    demo: "Demo mode",
    config_missing: "feder-config.exe was not found. It must be in the same folder as feder-tray.exe.",
    conflict_running: "⚠ {app} is running – please quit it",
    conflict_title: "Vendor software is running",
    conflict_body: "{app} talks to the same devices and may overwrite settings. Please quit it while you use Feder.",
    percent_sep: "",
    update_install: "Install update {version} …",
    update_title: "Update available",
    update_body: "Feder {version} is out. Install it from the tray menu or in the settings.",
};

/// Picks the texts for the configured language.
pub fn for_language(language: Language) -> &'static Strings {
    match language {
        Language::De => &DE,
        Language::En => &EN,
        Language::Auto if system_is_german() => &DE,
        Language::Auto => &EN,
    }
}

fn system_is_german() -> bool {
    const LANG_GERMAN: u16 = 0x07;
    // SAFETY: no arguments, no side effects.
    let lang = unsafe { GetUserDefaultUILanguage() };
    lang & 0x3FF == LANG_GERMAN
}
