//! How Razer requests are classified for the read-only guard and the write gate.

use feder_core::guard::{Access, Policy, RequestKind};

/// Classifies Razer requests for the guards. Only commands Feder understands
/// get a class other than [`Access::Forbidden`]: known reads are
/// [`Access::Read`], known setting writes [`Access::Write`]. Everything else,
/// including the device mode and unknown commands, is never sent.
#[derive(Debug, Default)]
pub struct RazerPolicy;

/// Access class of a command.
pub fn access(class: u8, id: u8) -> Access {
    match (class, id) {
        // Serial number.
        (0x00, 0x82) => Access::Sensitive,
        // Firmware, device mode, polling rate, firmware (long), paired devices.
        (0x00, 0x81 | 0x84 | 0x85 | 0x87 | 0xBF)
        // DPI, DPI stages.
        | (0x04, 0x85 | 0x86)
        // Battery level, low-battery threshold, idle time, charging.
        | (0x07, 0x80 | 0x81 | 0x83 | 0x84)
        // LED effect (experimental read), LED brightness.
        | (0x0F, 0x82 | 0x84)
        // Button list, button assignment.
        | (0x02, 0x84 | 0x8C) => Access::Read,
        // DPI, DPI stages, polling rate, LED effect and brightness.
        (0x04, 0x05 | 0x06) | (0x00, 0x05) | (0x0F, 0x02 | 0x04) => Access::Write,
        _ => Access::Forbidden,
    }
}

impl Policy for RazerPolicy {
    fn classify(&mut self, kind: RequestKind, r: &[u8]) -> Access {
        // r[0] is the report ID; class and command ID sit at 7 and 8.
        if kind != RequestKind::Feature || r.len() < 9 {
            return Access::Forbidden;
        }
        access(r[7], r[8])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::request;

    #[test]
    fn reads_pass_writes_and_unknown_reads_do_not() {
        let mut p = RazerPolicy;
        let battery = request(0x1F, 0x07, 0x80, 2, &[]);
        assert_eq!(p.classify(RequestKind::Feature, &battery), Access::Read);
        let set_dpi = request(0x1F, 0x04, 0x05, 7, &[1, 3, 0x20, 3, 0x20]);
        assert_eq!(p.classify(RequestKind::Feature, &set_dpi), Access::Write);
        let set_polling = request(0x1F, 0x00, 0x05, 1, &[1]);
        assert_eq!(
            p.classify(RequestKind::Feature, &set_polling),
            Access::Write
        );
        // Never: device mode, serial number, unknown writes.
        let set_mode = request(0x1F, 0x00, 0x04, 2, &[3, 0]);
        assert_eq!(
            p.classify(RequestKind::Feature, &set_mode),
            Access::Forbidden
        );
        let set_threshold = request(0x1F, 0x07, 0x01, 1, &[0x26]);
        assert_eq!(
            p.classify(RequestKind::Feature, &set_threshold),
            Access::Forbidden
        );
        let serial = request(0x1F, 0x00, 0x82, 0x16, &[]);
        assert_eq!(p.classify(RequestKind::Feature, &serial), Access::Sensitive);
        let unknown = request(0x1F, 0x0D, 0x81, 1, &[]);
        assert_eq!(
            p.classify(RequestKind::Feature, &unknown),
            Access::Forbidden
        );
        assert_eq!(p.classify(RequestKind::Output, &battery), Access::Forbidden);
    }
}
