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
        // Button assignments: checked with their arguments in `classify`.
        (0x02, 0x0C) => Access::Write,
        _ => Access::Forbidden,
    }
}

/// Control ID of the left mouse button. Feder never changes it, so a wrong
/// assignment can never leave the mouse without a working click.
pub const LEFT_BUTTON: u8 = 0x01;

/// A button write (02:0C) is allowed only to the stored profile (bank 1),
/// never to the left button, and never with the latching HyperShift
/// function (`0C 01 02`), which stays on after release.
fn button_write_allowed(args: &[u8]) -> bool {
    let (bank, id, layer, function) = (args[0], args[1], args[2], &args[3..10]);
    bank == 1 && id != LEFT_BUTTON && layer <= 1 && !(function[0] == 0x0C && function[2] != 0x01)
}

impl Policy for RazerPolicy {
    fn classify(&mut self, kind: RequestKind, r: &[u8]) -> Access {
        // r[0] is the report ID; class and command ID sit at 7 and 8.
        if kind != RequestKind::Feature || r.len() < 9 {
            return Access::Forbidden;
        }
        let access = access(r[7], r[8]);
        if (r[7], r[8]) == (0x02, 0x0C) && (r.len() < 19 || !button_write_allowed(&r[9..19])) {
            return Access::Forbidden;
        }
        access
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
        // Buttons: bank 1 only, never the left button, never latching HyperShift.
        let key_1 = request(
            0x1F,
            0x02,
            0x0C,
            0x0A,
            &[1, 0x40, 0, 2, 2, 0, 0x1E, 0, 0, 0],
        );
        assert_eq!(p.classify(RequestKind::Feature, &key_1), Access::Write);
        let shift = request(
            0x1F,
            0x02,
            0x0C,
            0x0A,
            &[1, 0x45, 0, 0x0C, 1, 1, 0, 0, 0, 0],
        );
        assert_eq!(p.classify(RequestKind::Feature, &shift), Access::Write);
        for args in [
            [0u8, 0x40, 0, 2, 2, 0, 0x1E, 0, 0, 0], // bank 0
            [1, 0x01, 0, 1, 1, 1, 0, 0, 0, 0],      // left button
            [1, 0x45, 0, 0x0C, 1, 2, 0, 0, 0, 0],   // latching HyperShift
        ] {
            let r = request(0x1F, 0x02, 0x0C, 0x0A, &args);
            assert_eq!(
                p.classify(RequestKind::Feature, &r),
                Access::Forbidden,
                "{args:02X?}"
            );
        }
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
