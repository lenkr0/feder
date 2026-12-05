//! User settings, stored as `%APPDATA%\Feder\settings.toml`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// UI language. English unless German was chosen (in the setup or the
/// settings).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    De,
    /// Written by Feder 0.1 ("follow Windows"); read as English now.
    Auto,
}

impl Language {
    /// The value as written in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Language::De => "de",
            Language::En | Language::Auto => "en",
        }
    }

    /// `true` for German.
    pub fn is_german(self) -> bool {
        self == Language::De
    }
}

/// Colour scheme of the configuration window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    /// Follow the Windows setting.
    #[default]
    System,
    Light,
    Dark,
}

impl Scheme {
    /// The value as written in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Scheme::System => "system",
            Scheme::Light => "light",
            Scheme::Dark => "dark",
        }
    }
}

/// All user settings. Unknown keys are ignored so that older versions can
/// read files written by newer ones.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Warn when a battery drops to this level (percent).
    pub low_battery_percent: u8,
    pub language: Language,
    /// Device IDs that should not get a tray icon.
    pub hidden_devices: Vec<String>,
    /// Colour scheme of the configuration window.
    pub scheme: Scheme,
    /// Look for new versions once a day.
    pub update_check: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            low_battery_percent: 15,
            language: Language::En,
            hidden_devices: Vec::new(),
            scheme: Scheme::System,
            update_check: true,
        }
    }
}

impl Settings {
    /// Highest accepted warning threshold.
    pub const MAX_LOW_BATTERY_PERCENT: u8 = 50;

    /// Parses settings and clamps out-of-range values.
    pub fn from_toml(text: &str) -> Result<Self> {
        let mut settings: Settings =
            toml::from_str(text).map_err(|e| Error::InvalidData(e.to_string()))?;
        settings.low_battery_percent = settings
            .low_battery_percent
            .min(Self::MAX_LOW_BATTERY_PERCENT);
        Ok(settings)
    }

    /// Loads settings from `path`. A missing file yields the defaults; a broken
    /// file is logged and also yields the defaults, so Feder always starts.
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::from_toml(&text).unwrap_or_else(|e| {
                log::warn!("ignoring {}: {e}", path.display());
                Self::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                log::warn!("cannot read {}: {e}", path.display());
                Self::default()
            }
        }
    }

    /// Writes one setting into the file at `path`, keeping every other key
    /// (also those of newer versions). Comments are not kept.
    pub fn store(path: &Path, key: &str, value: impl Into<toml::Value>) -> Result<()> {
        let mut table = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str::<toml::Table>(&text).unwrap_or_else(|e| {
                log::warn!("replacing unreadable {}: {e}", path.display());
                toml::Table::new()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => toml::Table::new(),
            Err(e) => return Err(Error::Io(e)),
        };
        table.insert(key.to_owned(), value.into());
        let text = toml::to_string(&table).map_err(|e| Error::InvalidData(e.to_string()))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(Error::Io)?;
        }
        std::fs::write(path, text).map_err(Error::Io)
    }

    pub fn is_hidden(&self, device_id: &str) -> bool {
        self.hidden_devices.iter().any(|d| d == device_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        assert_eq!(Settings::from_toml("").unwrap(), Settings::default());
    }

    #[test]
    fn parses_and_clamps() {
        let s = Settings::from_toml(
            "low_battery_percent = 90\nlanguage = \"de\"\nhidden_devices = [\"mock:a\"]\nfuture_key = 1\n",
        )
        .unwrap();
        assert_eq!(s.low_battery_percent, Settings::MAX_LOW_BATTERY_PERCENT);
        assert_eq!(s.language, Language::De);
        assert!(s.is_hidden("mock:a"));
    }

    #[test]
    fn stores_one_key_and_keeps_the_others() {
        let dir = std::env::temp_dir().join(format!("feder-settings-{}", std::process::id()));
        let path = dir.join("settings.toml");
        let _ = std::fs::remove_dir_all(&dir);
        Settings::store(&path, "scheme", Scheme::Dark.key()).unwrap();
        std::fs::write(
            &path,
            std::fs::read_to_string(&path).unwrap()
                + "future_key = 1
",
        )
        .unwrap();
        Settings::store(&path, "update_check", false).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let s = Settings::from_toml(&text).unwrap();
        assert_eq!(s.scheme, Scheme::Dark);
        assert!(!s.update_check);
        assert!(text.contains("future_key = 1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_garbage() {
        assert!(Settings::from_toml("low_battery_percent = \"viel\"").is_err());
    }
}
