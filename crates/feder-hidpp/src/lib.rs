//! Logitech HID++ for Feder.
//!
//! Clean-room implementation from public documentation and own captures; see
//! `docs/research/logitech-hidpp.md` for sources. No code was taken from
//! GPL projects.
//!
//! - [`Session`] sends requests and matches replies (HID++ 2.0 feature calls
//!   and HID++ 1.0 receiver registers).
//! - [`HidppPolicy`] tells the read-only guard which requests only read.
//! - [`probe`] runs the standard read-only inspection used by `feder-probe`.

pub mod backend;
pub mod battery;
pub mod config;
mod error;
pub mod features;
pub mod keyboard;
pub mod onboard;
mod policy;
pub mod probe;
pub mod receiver;
mod session;
pub mod settings;

pub use error::HidppError;
pub use policy::{HidppPolicy, redact_capture};
pub use session::{FeatureEntry, Ping, Session};

/// Report ID of short HID++ reports (7 bytes including the ID).
pub const SHORT: u8 = 0x10;
/// Report ID of long HID++ reports (20 bytes including the ID).
pub const LONG: u8 = 0x11;
/// Report ID of very long HID++ reports (up to 64 bytes).
pub const VERY_LONG: u8 = 0x12;
pub const SHORT_LEN: usize = 7;
pub const LONG_LEN: usize = 20;

/// Software ID used by the tray daemon. Other known IDs: 0x1 (Linux kernel,
/// hidpp crates), 0x7 (OpenRGB), 0x8 (libratbag), 0xA (LGSTrayBattery),
/// 0xB (Solaar), 0xD (G HUB). 0x0 is reserved for device notifications.
pub const SWID_DAEMON: u8 = 0x0E;
/// Software ID used by the configuration window, so its replies never mix
/// with the daemon's.
pub const SWID_CONFIG: u8 = 0x0C;
/// Software ID used by `feder-probe`.
pub const SWID_PROBE: u8 = 0x09;

/// Device index of the receiver itself, or of a directly connected device.
pub const INDEX_SELF: u8 = 0xFF;

/// `true` if a HID interface carries HID++ (Logitech vendor collections).
pub fn is_hidpp(info: &feder_core::transport::HidInfo) -> bool {
    info.vid == 0x046D
        && (info.has_usage(0xFF00, 0x0001)
            || info.has_usage(0xFF00, 0x0002)
            || info.has_usage(0xFF43, 0x0202))
}

/// `true` if the collection is one of the HID++ vendor collections.
pub fn is_hidpp_collection(c: &feder_core::transport::Collection) -> bool {
    matches!(
        (c.usage_page, c.usage),
        (0xFF00, 0x0001) | (0xFF00, 0x0002) | (0xFF43, 0x0202)
    )
}
