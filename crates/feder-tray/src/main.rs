//! `feder-tray`: the always-running background process.
//!
//! It shows one tray icon per battery-powered device, with the level drawn
//! into the icon, a tooltip listing all devices, a low-battery warning and a
//! small menu. It uses only Win32 (no GUI framework, no async runtime) and
//! sleeps until Windows or a device has something to say.
//!
//! `--demo` shows simulated devices instead of real ones.

#![windows_subsystem = "windows"]

mod app;
mod icon;
mod menu;
mod strings;
mod theme;
mod tooltip;
mod tray;
mod window;

use feder_core::Settings;
use feder_core::logging::FileLogger;
use feder_win::coordination::TRAY_MUTEX;
use feder_win::paths;
use feder_win::single_instance::SingleInstance;

fn main() {
    let demo = std::env::args().skip(1).any(|a| a == "--demo");

    if let Some(dir) = paths::log_dir() {
        let _ = FileLogger::install(dir.join("feder-tray.log"), log::LevelFilter::Info);
    }

    let Some(_instance) = SingleInstance::acquire(TRAY_MUTEX) else {
        log::info!("another instance is already running");
        return;
    };

    window::enable_per_monitor_dpi();

    let settings = paths::settings_file()
        .map(|p| Settings::load(&p))
        .unwrap_or_default();

    log::info!(
        "feder-tray {} started{}",
        env!("CARGO_PKG_VERSION"),
        if demo { " in demo mode" } else { "" }
    );
    let code = app::run(settings, demo);
    log::info!("feder-tray stopped");
    std::process::exit(code);
}
