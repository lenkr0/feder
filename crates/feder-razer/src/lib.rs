//! Razer mice for Feder.
//!
//! Clean-room implementation from protocol facts (see
//! `docs/research/razer.md`); the permissively licensed projects OpenNaga
//! (MIT) and secbird (MIT/Apache-2.0) served as references, OpenRazer (GPL)
//! only for facts. No code was copied.
//!
//! Every request is a 90-byte feature report (sent with report ID 0); the
//! reply is read back with a feature-report read.

pub mod backend;
pub mod config;
pub mod policy;
pub mod probe;
pub mod report;
mod session;

pub use policy::{LEFT_BUTTON, RazerPolicy};
pub use session::{Razer, RazerError, battery_percent};

use feder_core::transport::{Collection, HidInfo};

/// `true` for a collection that carries the Razer control report.
pub fn is_control_collection(c: &Collection) -> bool {
    usize::from(c.feature_len) == report::BUFFER_LEN
}

/// `true` for a Razer interface with a control collection.
pub fn is_razer(info: &HidInfo) -> bool {
    info.vid == 0x1532 && info.collections.iter().any(is_control_collection)
}
