//! Transport traits. Protocol crates talk to devices only through these, so
//! the same protocol code runs against real hardware (`feder-win`), recorded
//! captures ([`crate::capture::Replay`]) and the read-only guard
//! ([`crate::guard::ReadOnly`]).

use std::fmt;
use std::time::Duration;

use crate::Result;

/// One HID top-level collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Collection {
    pub usage_page: u16,
    pub usage: u16,
    /// Report lengths including the report ID byte, as reported by `HidP_GetCaps`.
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
}

/// Static facts about one USB interface (or Bluetooth device) and its HID
/// collections. Contains nothing that identifies an individual unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HidInfo {
    pub vid: u16,
    pub pid: u16,
    /// Release number from the device descriptor.
    pub version: u16,
    /// USB interface number (`MI_xx`), if the device is composite.
    pub interface: Option<u8>,
    /// Product string, if the device provides one.
    pub product: Option<String>,
    pub collections: Vec<Collection>,
}

impl HidInfo {
    /// `true` if one of the collections has this usage page and usage.
    pub fn has_usage(&self, usage_page: u16, usage: u16) -> bool {
        self.collections
            .iter()
            .any(|c| c.usage_page == usage_page && c.usage == usage)
    }

    /// Compact description, e.g. `046D:C547 mi_02 FF00:0001 7/7/0, FF00:0002 20/20/0`.
    pub fn describe(&self) -> String {
        let mut s = format!("{:04X}:{:04X}", self.vid, self.pid);
        if let Some(i) = self.interface {
            s.push_str(&format!(" mi_{i:02}"));
        }
        let cols: Vec<String> = self
            .collections
            .iter()
            .map(|c| {
                format!(
                    "{:04X}:{:04X} {}/{}/{}",
                    c.usage_page, c.usage, c.input_len, c.output_len, c.feature_len
                )
            })
            .collect();
        if !cols.is_empty() {
            s.push(' ');
            s.push_str(&cols.join(", "));
        }
        s
    }
}

/// The HID collections of one USB interface (or Bluetooth device).
///
/// Output reports go to the collection whose output report length equals the
/// report length; input reports arrive from all collections.
pub trait HidTransport: Send + fmt::Debug {
    fn info(&self) -> &HidInfo;

    /// Sends an output report. `report[0]` is the report ID (0 if unused).
    fn write_output(&mut self, report: &[u8]) -> Result<()>;

    /// Waits up to `timeout` for the next input report from any collection.
    /// Returns `Ok(None)` on timeout.
    fn read_input(&mut self, buf: &mut [u8], timeout: Duration) -> Result<Option<usize>>;

    /// Sends a feature report. `report[0]` is the report ID (0 if unused).
    fn set_feature(&mut self, report: &[u8]) -> Result<()>;

    /// Reads a feature report. `buf[0]` must hold the report ID on entry.
    fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize>;
}

impl<T: HidTransport + ?Sized> HidTransport for &mut T {
    fn info(&self) -> &HidInfo {
        (**self).info()
    }
    fn write_output(&mut self, report: &[u8]) -> Result<()> {
        (**self).write_output(report)
    }
    fn read_input(&mut self, buf: &mut [u8], timeout: Duration) -> Result<Option<usize>> {
        (**self).read_input(buf, timeout)
    }
    fn set_feature(&mut self, report: &[u8]) -> Result<()> {
        (**self).set_feature(report)
    }
    fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize> {
        (**self).get_feature(buf)
    }
}

impl<T: HidTransport + ?Sized> HidTransport for Box<T> {
    fn info(&self) -> &HidInfo {
        (**self).info()
    }
    fn write_output(&mut self, report: &[u8]) -> Result<()> {
        (**self).write_output(report)
    }
    fn read_input(&mut self, buf: &mut [u8], timeout: Duration) -> Result<Option<usize>> {
        (**self).read_input(buf, timeout)
    }
    fn set_feature(&mut self, report: &[u8]) -> Result<()> {
        (**self).set_feature(report)
    }
    fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize> {
        (**self).get_feature(buf)
    }
}

/// How to open the collections of a HID interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenMode {
    /// Read and write input/output reports (vendor collections).
    ReadWrite,
    /// Feature reports only. Works on mouse and keyboard collections that
    /// Windows opens exclusively.
    FeatureOnly,
}

/// A HID interface found on the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HidCandidate {
    /// Anonymous, stable key of the interface (no serial number).
    pub key: String,
    pub info: HidInfo,
}

/// Lists and opens HID interfaces: Windows in production, fakes in tests.
pub trait HidProvider: Send + Sync + fmt::Debug {
    fn list(&self) -> Result<Vec<HidCandidate>>;

    /// Opens the collections of interface `key` that pass `filter`.
    fn open(
        &self,
        key: &str,
        mode: OpenMode,
        filter: &dyn Fn(&Collection) -> bool,
    ) -> Result<Box<dyn HidTransport>>;
}

/// A bidirectional byte stream (Bluetooth RFCOMM).
pub trait ByteStream: Send + fmt::Debug {
    fn write_all(&mut self, data: &[u8]) -> Result<()>;

    /// Waits up to `timeout` for data. Returns `Ok(None)` on timeout.
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<Option<usize>>;
}
