//! User settings, stored as `%APPDATA%\Feder\settings.toml`.

use std::path::Path;

use serde::Deserialize;

use crate::{Error, Result};

/// UI language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Follow the Windows display language.
    #[default]
    Auto,
    De,
    En,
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
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            low_battery_percent: 15,
            language: Language::Auto,
            hidden_devices: Vec::new(),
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
    fn rejects_garbage() {
        assert!(Settings::from_toml("low_battery_percent = \"viel\"").is_err());
    }
}
