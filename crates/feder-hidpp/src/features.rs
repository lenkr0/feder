//! HID++ 2.0 feature IDs, their names and which functions only read.
//!
//! Feature IDs and function numbers are interface facts from Logitech's
//! public HID++ 2.0 documentation (see docs/research/logitech-hidpp.md).

use feder_core::guard::Access;

pub const ROOT: u16 = 0x0000;
pub const FEATURE_SET: u16 = 0x0001;
pub const DEVICE_FW_INFO: u16 = 0x0003;
pub const DEVICE_NAME: u16 = 0x0005;
pub const BATTERY_STATUS: u16 = 0x1000;
pub const BATTERY_VOLTAGE: u16 = 0x1001;
pub const UNIFIED_BATTERY: u16 = 0x1004;
pub const CHANGE_HOST: u16 = 0x1814;
pub const HOSTS_INFO: u16 = 0x1815;
pub const BACKLIGHT2: u16 = 0x1982;
pub const WIRELESS_DEVICE_STATUS: u16 = 0x1D4B;
pub const ADJUSTABLE_DPI: u16 = 0x2201;
pub const EXTENDED_ADJUSTABLE_DPI: u16 = 0x2202;
pub const FN_INVERSION_WITH_DEFAULT: u16 = 0x40A3;
pub const REPORT_RATE: u16 = 0x8060;
pub const EXTENDED_REPORT_RATE: u16 = 0x8061;
pub const ONBOARD_PROFILES: u16 = 0x8100;

/// Human-readable name of a feature, if known.
pub fn name(id: u16) -> Option<&'static str> {
    Some(match id {
        0x0000 => "Root",
        0x0001 => "Feature set",
        0x0002 => "Feature info",
        0x0003 => "Device firmware info",
        0x0004 => "Device unit ID",
        0x0005 => "Device name",
        0x0007 => "Device friendly name",
        0x0008 => "Keep alive",
        0x0020 => "Config change",
        0x0021 => "Unique random ID",
        0x00C0..=0x00C3 => "Firmware update control",
        0x00D0 => "Firmware update",
        0x1000 => "Battery status",
        0x1001 => "Battery voltage",
        0x1004 => "Unified battery",
        0x1010 => "Charging control",
        0x1300 => "LED control",
        0x1802 => "Device reset",
        0x1806 => "Configurable device properties",
        0x1814 => "Change host",
        0x1815 => "Hosts info",
        0x1981 => "Backlight",
        0x1982 => "Backlight 2",
        0x1983 => "Backlight 3",
        0x1B04 => "Reprogrammable controls v4",
        0x1D4B => "Wireless device status",
        0x1E00 => "Enable hidden features",
        0x2001 => "Swap buttons",
        0x2100 => "Vertical scrolling",
        0x2110 => "Smart shift",
        0x2111 => "Smart shift enhanced",
        0x2120 => "High-resolution scrolling",
        0x2121 => "High-resolution wheel",
        0x2150 => "Thumbwheel",
        0x2200 => "Mouse pointer",
        0x2201 => "Adjustable DPI",
        0x2202 => "Extended adjustable DPI",
        0x2205 => "Pointer motion scaling",
        0x2230 => "Angle snapping",
        0x2240 => "Surface tuning",
        0x40A0 => "Fn inversion",
        0x40A2 => "Fn inversion v2",
        0x40A3 => "Fn inversion with default state",
        0x4220 => "Lock key state",
        0x4520 => "Keyboard layout",
        0x4521 => "Disable keys",
        0x4522 => "Disable keys by usage",
        0x4530 => "Dual platform",
        0x4531 => "Multi-platform",
        0x4540 => "Keyboard international layouts",
        0x8060 => "Report rate",
        0x8061 => "Extended report rate",
        0x8070 => "Color LED effects",
        0x8071 => "RGB effects",
        0x8080 => "Per-key lighting",
        0x8081 => "Per-key lighting v2",
        0x8090 => "Mode status",
        0x8100 => "Onboard profiles",
        0x8110 => "Mouse button spy",
        0x8111 => "Latency monitoring",
        _ => return None,
    })
}

/// `true` for firmware-update features. Feder never talks to them.
pub fn is_firmware_update(id: u16) -> bool {
    matches!(id, 0x00C0..=0x00D0)
}

/// How a function of a feature affects the device. Unknown combinations are
/// [`Access::Forbidden`]: Feder only sends what it understands.
pub fn access(feature: u16, function: u8) -> Access {
    use Access::{Forbidden, Read, Sensitive, Write};
    if is_firmware_update(feature) {
        return Forbidden;
    }
    match (feature, function) {
        (ROOT, 0 | 1) => Read,
        (FEATURE_SET, 0 | 1) => Read,
        // fn 1 = firmware version; fn 0 = unit ID and fn 2 = serial number.
        (DEVICE_FW_INFO, 1) => Read,
        (DEVICE_FW_INFO, 0 | 2) => Sensitive,
        (DEVICE_NAME, 0..=2) => Read,
        (BATTERY_STATUS, 0 | 1) => Read,
        (BATTERY_VOLTAGE, 0) => Read,
        (UNIFIED_BATTERY, 0 | 1) => Read,
        (HOSTS_INFO, 0) => Read,
        // fn 1 (set current host) would move the keyboard to another computer:
        // never sent.
        (CHANGE_HOST, 0) => Read,
        (BACKLIGHT2, 0 | 2) => Read,
        (BACKLIGHT2, 1) => Write,
        (ADJUSTABLE_DPI, 0..=2) => Read,
        (ADJUSTABLE_DPI, 3) => Write,
        (EXTENDED_ADJUSTABLE_DPI, 0..=2 | 5) => Read,
        (EXTENDED_ADJUSTABLE_DPI, 6) => Write,
        (FN_INVERSION_WITH_DEFAULT, 0) => Read,
        (FN_INVERSION_WITH_DEFAULT, 1) => Write,
        (REPORT_RATE, 0 | 1) => Read,
        (REPORT_RATE, 2) => Write,
        (EXTENDED_REPORT_RATE, 0..=2) => Read,
        (EXTENDED_REPORT_RATE, 3) => Write,
        // 0 info, 2 get mode, 4 get profile, 5 read memory, 11 get DPI index.
        (ONBOARD_PROFILES, 0 | 2 | 4 | 5 | 11) => Read,
        // 3 set profile, 6-8 write memory (the policy also checks the sector).
        // Setting the mode (1) and the DPI index (12) is not used.
        (ONBOARD_PROFILES, 3 | 6..=8) => Write,
        _ => Forbidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification() {
        assert_eq!(access(ROOT, 0), Access::Read);
        assert_eq!(access(UNIFIED_BATTERY, 1), Access::Read);
        assert_eq!(access(ADJUSTABLE_DPI, 3), Access::Write);
        assert_eq!(access(DEVICE_FW_INFO, 2), Access::Sensitive);
        assert_eq!(access(0x00D0, 0), Access::Forbidden);
        assert_eq!(access(0x1802, 1), Access::Forbidden, "device reset");
        assert_eq!(access(CHANGE_HOST, 1), Access::Forbidden, "switch host");
        assert_eq!(access(HOSTS_INFO, 1), Access::Forbidden, "host names");
        assert_eq!(access(0x7777, 0), Access::Forbidden, "unknown feature");
    }
}
