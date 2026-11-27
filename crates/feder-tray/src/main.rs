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

use std::time::Instant;

use feder_bt::BtBackend;
use feder_core::logging::FileLogger;
use feder_core::mock::MockBackend;
use feder_core::{Registry, Settings};
use feder_win::paths;
use feder_win::single_instance::SingleInstance;

fn main() {
    let demo = std::env::args().skip(1).any(|a| a == "--demo");

    if let Some(dir) = paths::log_dir() {
        let _ = FileLogger::install(dir.join("feder-tray.log"), log::LevelFilter::Info);
    }

    let Some(_instance) = SingleInstance::acquire("Local\\Feder.Tray") else {
        log::info!("another instance is already running");
        return;
    };

    window::enable_per_monitor_dpi();

    let settings = paths::settings_file()
        .map(|p| Settings::load(&p))
        .unwrap_or_default();

    let mut registry = Registry::new();
    let now = Instant::now();
    if demo {
        registry.add_backend(Box::new(MockBackend::demo()), now);
    } else {
        registry.add_backend(Box::new(BtBackend::windows()), now);
    }

    log::info!(
        "feder-tray {} started{}",
        env!("CARGO_PKG_VERSION"),
        if demo { " in demo mode" } else { "" }
    );
    let code = app::run(registry, settings, demo);
    log::info!("feder-tray stopped");
    std::process::exit(code);
}
