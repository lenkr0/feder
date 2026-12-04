//! Where Feder keeps its files. Nothing is written next to the exe, so the
//! portable exe can live anywhere, even in a read-only folder.

use std::env;
use std::path::PathBuf;

/// `%APPDATA%\Feder`: settings and backups (roams with the user profile).
pub fn config_dir() -> Option<PathBuf> {
    env::var_os("APPDATA").map(|p| PathBuf::from(p).join("Feder"))
}

/// `%LOCALAPPDATA%\Feder`: logs and other machine-local data.
pub fn data_dir() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Feder"))
}

/// `%APPDATA%\Feder\settings.toml`.
pub fn settings_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("settings.toml"))
}

/// `%APPDATA%\Feder\backups`: device state saved before every write.
pub fn backup_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("backups"))
}

/// `%APPDATA%\Feder\layouts`: VIA definition files the user imported.
pub fn layout_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("layouts"))
}

/// `%LOCALAPPDATA%\Feder\logs`.
pub fn log_dir() -> Option<PathBuf> {
    data_dir().map(|d| d.join("logs"))
}
