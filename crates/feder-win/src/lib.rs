//! Win32 layer of Feder.
//!
//! Device access (HID, PnP notifications, Bluetooth) and small system
//! services (registry, autostart, single instance, paths). Everything that
//! needs `unsafe` Win32 calls for devices lives here, so protocol crates stay
//! platform-independent and testable with recorded captures.

pub mod autostart;
pub mod bt;
pub mod coordination;
pub mod crypto;
pub mod dialog;
pub mod hid;
pub mod http;
pub mod install;
pub mod keys;
pub mod paths;
pub mod process;
pub mod registry;
pub mod single_instance;
pub mod update;
pub mod watch;
mod wide;
pub mod window;

pub use wide::{fill_wide, to_wide};
