//! Transport traits. Protocol crates talk to devices only through these, so
//! the same protocol code runs against real hardware (`feder-win`), recorded
//! captures (replay) and the read-only guard.

use std::fmt;
use std::time::Duration;

use crate::Result;

/// Static facts about an open HID top-level collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HidInfo {
    pub vid: u16,
    pub pid: u16,
    /// USB interface number (`MI_xx`), if the device is composite.
    pub interface: Option<u8>,
    pub usage_page: u16,
    pub usage: u16,
    /// Lengths including the report ID byte, as reported by `HidP_GetCaps`.
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
    /// Product string, if the device provides one.
    pub product: Option<String>,
}

/// One HID top-level collection.
pub trait HidTransport: Send + fmt::Debug {
    fn info(&self) -> &HidInfo;

    /// Sends an output report. `report[0]` is the report ID (0 if unused).
    fn write_output(&mut self, report: &[u8]) -> Result<()>;

    /// Waits up to `timeout` for the next input report.
    /// Returns `Ok(None)` on timeout.
    fn read_input(&mut self, buf: &mut [u8], timeout: Duration) -> Result<Option<usize>>;

    /// Sends a feature report. `report[0]` is the report ID (0 if unused).
    fn set_feature(&mut self, report: &[u8]) -> Result<()>;

    /// Reads a feature report. `buf[0]` must hold the report ID on entry.
    fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize>;
}

/// A bidirectional byte stream (Bluetooth RFCOMM).
pub trait ByteStream: Send + fmt::Debug {
    fn write_all(&mut self, data: &[u8]) -> Result<()>;

    /// Waits up to `timeout` for data. Returns `Ok(None)` on timeout.
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<Option<usize>>;
}
