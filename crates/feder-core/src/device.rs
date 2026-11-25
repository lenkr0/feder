use std::fmt;
use std::time::{Duration, Instant};

use crate::{Battery, Capability, Result};

/// Stable identifier of a device within one Feder session.
///
/// It is built from the protocol family, VID/PID and connection details.
/// It must never contain serial numbers or other unique hardware IDs,
/// because IDs end up in logs, settings and bug reports.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceId(String);

impl DeviceId {
    pub fn new(id: impl Into<String>) -> Self {
        DeviceId(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What kind of peripheral a device is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeviceKind {
    Mouse,
    Keyboard,
    Headset,
    Other,
}

/// The protocol family that drives a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// Logitech HID++ 2.0.
    HidPp,
    /// Razer HID feature reports.
    Razer,
    /// VIA raw HID keyboards.
    Via,
    /// Bluetooth headphones.
    Bluetooth,
    /// Simulated devices for demos and tests.
    Mock,
}

/// How a device is connected right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Connection {
    /// USB cable.
    Usb,
    /// Wireless through a USB receiver (Lightspeed, Bolt, HyperSpeed …).
    Receiver,
    /// Bluetooth (Classic or LE).
    Bluetooth,
    /// Not a real connection (mock devices).
    Virtual,
}

/// Static description of a connected device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: DeviceId,
    /// Full product name, e.g. "PRO X SUPERLIGHT 2".
    pub name: String,
    /// Short name for the tray tooltip, e.g. "Superlight 2".
    pub short_name: String,
    pub kind: DeviceKind,
    pub family: Family,
    pub connection: Connection,
    /// ID of the matching device database entry, if any.
    pub db_id: Option<&'static str>,
}

/// A connected device, driven by one protocol family.
pub trait Device: Send + fmt::Debug {
    /// Static description.
    fn info(&self) -> &DeviceInfo;

    /// What the device can do.
    fn capabilities(&self) -> &[Capability];

    /// Reads the battery from the device. Devices without a battery return `Ok(None)`.
    fn read_battery(&mut self) -> Result<Option<Battery>>;

    /// How often the registry should call [`Device::read_battery`].
    /// `None` means the device reports changes on its own (event-driven).
    fn poll_interval(&self) -> Option<Duration> {
        None
    }
}

/// Something a backend reports to the registry.
#[derive(Debug)]
pub enum BackendEvent {
    /// A device appeared.
    Added(Box<dyn Device>),
    /// A device disappeared.
    Removed(DeviceId),
}

/// Finds devices of one protocol family.
pub trait DeviceBackend: Send + fmt::Debug {
    /// The family this backend handles.
    fn family(&self) -> Family;

    /// Full scan. Called at startup and whenever Windows reports that devices
    /// were plugged in or removed.
    fn rescan(&mut self) -> Result<Vec<BackendEvent>>;

    /// Periodic work, called when [`DeviceBackend::tick_interval`] elapsed.
    fn tick(&mut self, _now: Instant) -> Vec<BackendEvent> {
        Vec::new()
    }

    /// How often [`DeviceBackend::tick`] should run. `None` = never.
    fn tick_interval(&self) -> Option<Duration> {
        None
    }
}
