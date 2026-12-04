//! VIA keyboards for Feder.
//!
//! Clean-room implementation from protocol facts (see
//! `docs/research/via-mchose.md`); QMK and the VIA app (GPL) served only for
//! facts. No code was copied.
//!
//! Every request and reply is a 32-byte report on the vendor collection
//! 0xFF60:0x61 (sent with report ID 0). The reply repeats the command byte;
//! 0xFF means the firmware does not know the command. Multi-byte values are
//! big-endian.

pub mod config;
pub mod import;
pub mod keycode;
pub mod layout;
pub mod policy;
pub mod probe;
pub mod protocol;
mod session;

pub use policy::{ViaPolicy, ViaWritePolicy};
pub use session::{Via, ViaError};

use feder_core::db::{self, DeviceDef};
use feder_core::transport::{Collection, HidInfo};

/// Usage page of the VIA raw HID collection.
pub const USAGE_PAGE: u16 = 0xFF60;
/// Usage of the VIA raw HID collection.
pub const USAGE: u16 = 0x61;

/// `true` for the collection that carries VIA requests.
pub fn is_via_collection(c: &Collection) -> bool {
    c.usage_page == USAGE_PAGE
        && c.usage == USAGE
        && usize::from(c.output_len) == protocol::REPORT_LEN + 1
}

/// `true` for an interface with a VIA collection.
pub fn is_via(info: &HidInfo) -> bool {
    info.collections.iter().any(is_via_collection)
}

/// The database entry of a VIA interface.
pub fn device_def(info: &HidInfo) -> Option<&'static DeviceDef> {
    db::find_usb(
        info.vid,
        info.pid,
        info.interface,
        Some(USAGE_PAGE),
        info.product.as_deref(),
    )
}

/// Rows and columns of the key matrix, if the database knows them.
pub fn matrix(info: &HidInfo) -> Option<(u8, u8)> {
    device_def(info)
        .and_then(|d| d.via)
        .map(|v| (v.rows, v.cols))
}
