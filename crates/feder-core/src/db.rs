//! The device database.
//!
//! Device definitions live as TOML in `crates/feder-core/devices/`. The build
//! script validates them and turns them into the static tables below, so
//! there is no TOML parsing at runtime. A new device of a known family needs
//! only a new `[[device]]` entry.

use crate::{CapabilityKind, DeviceKind, Family};

/// How well an entry is backed by tests on real hardware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Tested on the real device.
    Verified,
    /// Taken from documentation or other projects, not yet tested.
    Research,
}

/// One way a device can show up on the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    /// USB (cable or vendor dongle). `None` fields match anything.
    Usb {
        vid: u16,
        pid: u16,
        interface: Option<u8>,
        usage_page: Option<u16>,
        /// Substring the product string must contain (case-insensitive).
        product: Option<&'static str>,
    },
    /// Paired to a Logitech receiver, identified by its wireless PID.
    Wireless { wpid: u16 },
    /// Bluetooth device with a known VID/PID.
    Bluetooth { vid: u16, pid: u16 },
    /// Bluetooth device whose name starts with this prefix (case-insensitive).
    BluetoothName { prefix: &'static str },
}

/// A device definition.
#[derive(Debug)]
pub struct DeviceDef {
    pub id: &'static str,
    pub name: &'static str,
    /// Short name for the tray tooltip.
    pub short_name: &'static str,
    pub vendor: &'static str,
    pub kind: DeviceKind,
    pub family: Family,
    pub status: Status,
    pub matches: &'static [Match],
    /// Capabilities the device is known to have. For families with runtime
    /// discovery (HID++, VIA) this is an expectation used by tests and docs.
    pub expect: &'static [CapabilityKind],
    pub quirks: &'static [&'static str],
    /// Protocol parameters of Razer devices.
    pub razer: Option<RazerParams>,
    /// Parameters of VIA keyboards.
    pub via: Option<ViaParams>,
}

/// Parameters of one VIA keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViaParams {
    /// Rows of the key matrix. The protocol does not report the matrix size.
    pub rows: u8,
    /// Columns of the key matrix.
    pub cols: u8,
}

/// Razer protocol parameters of one device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RazerParams {
    /// Transaction ID the device answers to.
    pub txid: u8,
    /// Wait between sending a request and reading the reply (receivers need longer).
    pub delay_ms: u8,
    /// Highest DPI of the sensor.
    pub max_dpi: u32,
    /// Lighting zones.
    pub leds: &'static [Led],
}

/// One lighting zone of a Razer device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Led {
    /// LED ID in lighting commands.
    pub id: u8,
    /// Zone name ("scroll wheel", "logo", ...).
    pub name: &'static str,
    /// `false` for single-colour LEDs.
    pub rgb: bool,
}

impl DeviceDef {
    pub fn has_quirk(&self, quirk: &str) -> bool {
        self.quirks.contains(&quirk)
    }

    pub fn has(&self, capability: CapabilityKind) -> bool {
        self.expect.contains(&capability)
    }
}

/// Kinds of Logitech receivers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiverKind {
    Lightspeed,
    Bolt,
    Unifying,
}

/// A wireless receiver that hosts paired devices.
#[derive(Debug)]
pub struct ReceiverDef {
    pub vid: u16,
    pub pid: u16,
    pub name: &'static str,
    pub kind: ReceiverKind,
    pub slots: u8,
    pub status: Status,
}

mod generated {
    use super::*;
    include!(concat!(env!("OUT_DIR"), "/devices.rs"));
}

pub use generated::{DEVICES, RECEIVERS};

/// Looks up a device by its database ID.
pub fn by_id(id: &str) -> Option<&'static DeviceDef> {
    DEVICES.iter().find(|d| d.id == id)
}

/// Finds a USB device. Entries that leave `interface`, `usage_page` or
/// `product` open match any value.
pub fn find_usb(
    vid: u16,
    pid: u16,
    interface: Option<u8>,
    usage_page: Option<u16>,
    product: Option<&str>,
) -> Option<&'static DeviceDef> {
    find(|m| match *m {
        Match::Usb {
            vid: v,
            pid: p,
            interface: i,
            usage_page: u,
            product: name,
        } => {
            v == vid
                && p == pid
                && i.is_none_or(|i| Some(i) == interface)
                && u.is_none_or(|u| Some(u) == usage_page)
                && name.is_none_or(|n| product.is_some_and(|p| contains_ignore_case(p, n)))
        }
        _ => false,
    })
}

/// Finds a device paired to a Logitech receiver by its wireless PID.
pub fn find_wireless(wpid: u16) -> Option<&'static DeviceDef> {
    find(|m| matches!(*m, Match::Wireless { wpid: w } if w == wpid))
}

/// Finds a Bluetooth device by VID/PID.
pub fn find_bluetooth(vid: u16, pid: u16) -> Option<&'static DeviceDef> {
    find(|m| matches!(*m, Match::Bluetooth { vid: v, pid: p } if v == vid && p == pid))
}

/// Finds a Bluetooth device by its advertised name.
pub fn find_bluetooth_name(name: &str) -> Option<&'static DeviceDef> {
    let name = name.to_lowercase();
    find(
        |m| matches!(*m, Match::BluetoothName { prefix } if name.starts_with(&prefix.to_lowercase())),
    )
}

/// Looks up a receiver by VID/PID.
pub fn receiver(vid: u16, pid: u16) -> Option<&'static ReceiverDef> {
    RECEIVERS.iter().find(|r| r.vid == vid && r.pid == pid)
}

fn find(pred: impl Fn(&Match) -> bool) -> Option<&'static DeviceDef> {
    DEVICES.iter().find(|d| d.matches.iter().any(&pred))
}

fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups_find_known_devices() {
        assert_eq!(
            find_wireless(0x4093).unwrap().id,
            "logitech-pro-x-superlight"
        );
        assert_eq!(
            find_usb(0x046D, 0xC09B, Some(0), None, None).unwrap().id,
            "logitech-pro-x-superlight-2"
        );
        assert_eq!(
            find_usb(0x1532, 0x00B4, Some(0), None, None).unwrap().id,
            "razer-naga-v2-hyperspeed"
        );
        assert!(find_usb(0x1532, 0x00B4, Some(2), None, None).is_none());
        assert_eq!(
            find_bluetooth_name("MOMENTUM 4").unwrap().id,
            "sennheiser-momentum-4"
        );
        assert_eq!(
            find_bluetooth_name("earfun free pro 3").unwrap().id,
            "earfun-free-pro-3"
        );
        assert_eq!(receiver(0x046D, 0xC547).unwrap().slots, 2);
    }

    #[test]
    fn product_filter_is_required_when_set() {
        assert!(find_usb(0xFFFE, 0x006F, None, Some(0xFF60), Some("Other Board")).is_none());
        assert!(find_usb(0xFFFE, 0x006F, None, Some(0xFF60), Some("MCHOSE GX87")).is_some());
    }

    #[test]
    fn every_device_has_a_match_and_a_short_name() {
        for d in DEVICES {
            assert!(!d.matches.is_empty(), "{}", d.id);
            assert!(!d.short_name.is_empty(), "{}", d.id);
            assert!(by_id(d.id).is_some());
        }
    }
}
