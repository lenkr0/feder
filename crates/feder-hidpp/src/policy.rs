//! Read-only policy and capture redaction for HID++.

use std::collections::HashMap;

use feder_core::capture::{Capture, Op};
use feder_core::guard::{Access, Policy, RequestKind};

use crate::features::{
    self, BACKLIGHT2, DEVICE_FW_INFO, FEATURE_SET, FN_INVERSION_WITH_DEFAULT, ONBOARD_PROFILES,
    ROOT,
};
use crate::keyboard::{backlight_write_allowed, fn_write_allowed};
use crate::onboard::{DIRECTORY, ROM_FIRST};
use crate::{LONG, SHORT, VERY_LONG};

/// Tells the read-only guard which HID++ requests only read.
///
/// HID++ 2.0 addresses features by an index that differs per device, so the
/// policy learns the index → feature mapping from the replies it sees
/// (root "get feature" and feature-set "get feature ID"). Requests to
/// indices it has not learned yet are refused.
#[derive(Debug)]
pub struct HidppPolicy {
    swid: u8,
    features: HashMap<(u8, u8), u16>,
}

impl HidppPolicy {
    pub fn new(swid: u8) -> Self {
        HidppPolicy {
            swid: swid & 0x0F,
            features: HashMap::new(),
        }
    }

    fn feature_at(&self, dev: u8, index: u8) -> Option<u16> {
        if index == 0 {
            Some(ROOT)
        } else {
            self.features.get(&(dev, index)).copied()
        }
    }

    /// Learns feature indices from a request and its reply.
    fn learn(&mut self, req: &[u8], reply: &[u8]) {
        if req.len() < 5 || reply.len() < 6 || reply[2] != req[2] {
            return;
        }
        let (dev, index, function) = (req[1], req[2], req[3] >> 4);
        if index == 0 && function == 0 {
            let id = u16::from_be_bytes([req[4], req[5]]);
            if reply[4] != 0 {
                self.features.insert((dev, reply[4]), id);
            }
        } else if self.feature_at(dev, index) == Some(FEATURE_SET) && function == 1 {
            let id = u16::from_be_bytes([reply[4], reply[5]]);
            self.features.insert((dev, req[4]), id);
        }
    }
}

impl Policy for HidppPolicy {
    fn classify(&mut self, kind: RequestKind, r: &[u8]) -> Access {
        if kind != RequestKind::Output || r.len() < 5 || !matches!(r[0], SHORT | LONG) {
            return Access::Forbidden;
        }
        let (dev, b2, b3) = (r[1], r[2], r[3]);
        match b2 {
            0x81 | 0x83 => register_access(b3, r[4]),
            0x80 | 0x82 => Access::Write,
            index if index < 0x80 => {
                if b3 & 0x0F != self.swid {
                    return Access::Forbidden;
                }
                let Some(feature) = self.feature_at(dev, index) else {
                    return Access::Forbidden;
                };
                let function = b3 >> 4;
                if feature == ONBOARD_PROFILES && matches!(function, 3 | 6) {
                    // Only user profile sectors: never the directory, never ROM.
                    let sector = u16::from_be_bytes([r[4], r.get(5).copied().unwrap_or(0)]);
                    if sector == DIRECTORY || sector >= ROM_FIRST {
                        return Access::Forbidden;
                    }
                    if function == 6 && r.get(6..8) != Some(&[0, 0][..]) {
                        // Partial writes (offset != 0) are never sent.
                        return Access::Forbidden;
                    }
                }
                // Keyboard writes only with the values Feder itself sends.
                if function == 1
                    && ((feature == BACKLIGHT2 && !backlight_write_allowed(&r[4..]))
                        || (feature == FN_INVERSION_WITH_DEFAULT && !fn_write_allowed(&r[4..])))
                {
                    return Access::Forbidden;
                }
                features::access(feature, function)
            }
            _ => Access::Forbidden,
        }
    }

    fn accept(&mut self, last: Option<&[u8]>, r: &[u8]) -> bool {
        if r.len() < 5 || !matches!(r[0], SHORT | LONG | VERY_LONG) {
            return false;
        }
        if let Some(req) = last
            && is_reply(req, r)
        {
            self.learn(req, r);
            return true;
        }
        is_notification(r)
    }
}

/// Access class of a HID++ 1.0 register read.
fn register_access(register: u8, sub: u8) -> Access {
    match register {
        // Notification flags, connection state.
        0x00 | 0x02 => Access::Read,
        0xB5 => match sub {
            // Pairing info (WPID, kind), device names, Bolt pairing (unit ID redacted).
            0x20..=0x2F | 0x40..=0x4F | 0x50..=0x5F | 0x60..=0x6F => Access::Read,
            // Receiver serial, device serials.
            0x03 | 0x30..=0x3F => Access::Sensitive,
            _ => Access::Forbidden,
        },
        // Bolt receiver unique ID.
        0xFB => Access::Sensitive,
        _ => Access::Forbidden,
    }
}

/// `true` if `r` answers request `req` (reply or error reply).
fn is_reply(req: &[u8], r: &[u8]) -> bool {
    if req.len() < 5 || r.len() < 5 || r[1] != req[1] {
        return false;
    }
    let error = matches!(r[2], 0x8F | 0xFF) && r[3] == req[2] && r[4] == req[3];
    let same = r[2] == req[2] && r[3] == req[3];
    let register_read = matches!(req[2], 0x81 | 0x83);
    error || (same && (!register_read || req[4] == 0 || r[4] == req[4]))
}

/// Unsolicited device notifications: HID++ 1.0 connection events and
/// HID++ 2.0 feature events (software ID 0).
fn is_notification(r: &[u8]) -> bool {
    matches!(r[2], 0x40..=0x4F) || (r[2] < 0x80 && r[3] & 0x0F == 0 && r[2] != 0)
}

/// Removes unique identifiers from a recorded HID++ capture: receiver and
/// device serials, Bolt unit IDs and the unit-specific bytes of firmware
/// info replies. Run this before a capture is saved or shared.
pub fn redact_capture(capture: &mut Capture) {
    let mut policy = HidppPolicy::new(0);
    let mut last: Option<Vec<u8>> = None;
    for event in &mut capture.events {
        match event.op {
            Op::Write => {
                last = Some(event.data.iter().map(|b| b.unwrap_or(0)).collect());
            }
            Op::Read => {
                let Some(req) = last.as_deref() else {
                    continue;
                };
                let reply: Vec<u8> = event.data.iter().map(|b| b.unwrap_or(0)).collect();
                if !is_reply(req, &reply) {
                    continue;
                }
                let feature = policy.feature_at(req[1], req[2]);
                policy.learn(req, &reply);
                if let Some((range, reason)) = sensitive_range(req, &reply, feature) {
                    for b in event.data.iter_mut().take(range.end).skip(range.start) {
                        *b = None;
                    }
                    event.note = Some(format!("redacted: {reason}"));
                }
            }
            _ => {}
        }
    }
}

fn sensitive_range(
    req: &[u8],
    reply: &[u8],
    feature: Option<u16>,
) -> Option<(std::ops::Range<usize>, &'static str)> {
    let len = reply.len();
    if reply[2] == 0x83 && reply[3] == 0xB5 {
        return match reply[4] {
            // Pairing info: only echo, interval, WPID and kind are understood;
            // the trailing bytes are unknown and could be unit-specific.
            0x20..=0x2F => Some((12.min(len)..len, "unknown pairing bytes")),
            0x03 => Some((5..9.min(len), "receiver serial")),
            0x30..=0x3F => Some((5..9.min(len), "device serial")),
            // Bolt pairing: kind and WPID stay; unit ID and unknown bytes go.
            0x50..=0x5F => Some((8.min(len)..len, "unit ID")),
            _ => None,
        };
    }
    if reply[2] == 0x83 && reply[3] == 0xFB {
        return Some((4..len, "receiver ID"));
    }
    if feature == Some(DEVICE_FW_INFO) && reply[2] == req[2] {
        return match req[3] >> 4 {
            0 => Some((5..9.min(len), "unit ID")),
            1 => Some((15.min(len)..19.min(len), "firmware extra bytes")),
            2 => Some((4..len, "serial number")),
            _ => None,
        };
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(bytes: &[u8]) -> Vec<u8> {
        let mut r = bytes.to_vec();
        r.resize(20, 0);
        r
    }

    #[test]
    fn learns_indices_and_classifies() {
        let mut p = HidppPolicy::new(0x0E);
        // Unknown index → refused.
        assert_eq!(
            p.classify(RequestKind::Output, &[0x10, 1, 0x04, 0x1E, 0, 0, 0]),
            Access::Forbidden
        );
        // Root getFeature(0x1004) is a read; reply says index 4.
        let req = [0x10, 1, 0x00, 0x0E, 0x10, 0x04, 0];
        assert_eq!(p.classify(RequestKind::Output, &req), Access::Read);
        assert!(p.accept(Some(&req), &long(&[0x11, 1, 0x00, 0x0E, 0x04, 0, 1])));
        // Now fn 1 of index 4 (unified battery status) is a read …
        assert_eq!(
            p.classify(RequestKind::Output, &[0x10, 1, 0x04, 0x1E, 0, 0, 0]),
            Access::Read
        );
        // … but the same call on another device index is not known yet.
        assert_eq!(
            p.classify(RequestKind::Output, &[0x10, 2, 0x04, 0x1E, 0, 0, 0]),
            Access::Forbidden
        );
    }

    #[test]
    fn onboard_writes_only_reach_user_profile_sectors() {
        let mut p = HidppPolicy::new(0x0C);
        // Root getFeature(0x8100) → index 8.
        let req = [0x10, 1, 0x00, 0x0C, 0x81, 0x00, 0];
        assert!(p.accept(Some(&req), &long(&[0x11, 1, 0x00, 0x0C, 0x08, 0, 0])));
        let write_start = |sector: [u8; 2], offset: u8| {
            long(&[
                0x11, 1, 0x08, 0x6C, sector[0], sector[1], 0, offset, 0, 0xFF,
            ])
        };
        assert_eq!(
            p.classify(RequestKind::Output, &write_start([0, 1], 0)),
            Access::Write
        );
        assert_eq!(
            p.classify(RequestKind::Output, &write_start([0, 5], 0)),
            Access::Write
        );
        assert_eq!(
            p.classify(RequestKind::Output, &write_start([0, 0], 0)),
            Access::Forbidden,
            "directory"
        );
        assert_eq!(
            p.classify(RequestKind::Output, &write_start([1, 1], 0)),
            Access::Forbidden,
            "ROM"
        );
        assert_eq!(
            p.classify(RequestKind::Output, &write_start([0, 1], 16)),
            Access::Forbidden,
            "partial write"
        );
        let select = |sector: [u8; 2]| [0x10, 1, 0x08, 0x3C, sector[0], sector[1], 0];
        assert_eq!(
            p.classify(RequestKind::Output, &select([0, 2])),
            Access::Write
        );
        assert_eq!(
            p.classify(RequestKind::Output, &select([1, 1])),
            Access::Forbidden
        );
        // Reading memory is fine anywhere; setting the mode is never sent.
        assert_eq!(
            p.classify(
                RequestKind::Output,
                &long(&[0x11, 1, 0x08, 0x5C, 0, 0, 0, 0])
            ),
            Access::Read
        );
        assert_eq!(
            p.classify(RequestKind::Output, &[0x10, 1, 0x08, 0x1C, 2, 0, 0]),
            Access::Forbidden
        );
    }

    #[test]
    fn foreign_software_ids_and_writes_are_refused() {
        let mut p = HidppPolicy::new(0x0E);
        assert_eq!(
            p.classify(RequestKind::Output, &[0x10, 1, 0x00, 0x0D, 0, 1, 0]),
            Access::Forbidden
        );
        assert_eq!(
            p.classify(RequestKind::Output, &[0x10, 0xFF, 0x80, 0x00, 0, 1, 0]),
            Access::Write,
            "register write"
        );
        assert_eq!(
            p.classify(RequestKind::Output, &[0x10, 0xFF, 0x83, 0xB5, 0x03, 0, 0]),
            Access::Sensitive,
            "receiver serial"
        );
        assert_eq!(
            p.classify(RequestKind::Feature, &[0x00, 0x1F]),
            Access::Forbidden
        );
    }

    #[test]
    fn drops_replies_to_other_applications() {
        let mut p = HidppPolicy::new(0x0E);
        let req = [0x10, 1, 0x00, 0x1E, 0, 0, 0x5B];
        // G HUB's reply (software ID 0xD) is dropped, ours is accepted.
        assert!(!p.accept(Some(&req), &long(&[0x11, 1, 0x00, 0x1D, 4, 2])));
        assert!(p.accept(Some(&req), &long(&[0x11, 1, 0x00, 0x1E, 4, 2, 0x5B])));
        // Device notifications pass.
        assert!(p.accept(Some(&req), &[0x10, 1, 0x41, 0x0C, 0x02, 0x93, 0x40]));
        assert!(p.accept(Some(&req), &long(&[0x11, 1, 0x04, 0x00, 55, 4, 0])));
    }

    #[test]
    fn redacts_serials_and_unit_ids() {
        let text = "feder-capture 1\nvid = \"046D\"\npid = \"C548\"\n---\n\
            w 10 FF 83 B5 03 00 00\n\
            r 11 FF 83 B5 03 AA BB CC DD 00 06 00 00 00 00 00 00 00 00 00\n\
            w 10 FF 83 B5 51 00 00\n\
            r 11 FF 83 B5 51 01 78 B3 11 22 33 44 00 00 00 00 00 00 00 00\n";
        let mut capture = Capture::parse(text).unwrap();
        redact_capture(&mut capture);
        let out = capture.to_text();
        assert!(!out.contains("AA BB CC DD"), "{out}");
        assert!(!out.contains("11 22 33 44"), "{out}");
        assert!(out.contains("78 B3"), "WPID must stay: {out}");
        assert!(out.contains("redacted: unit ID"));
    }

    #[test]
    fn redaction_keeps_wpid_and_kind_of_pairing_info() {
        let text = "feder-capture 1
vid = \"046D\"
pid = \"C547\"
---
            w 10 FF 83 B5 20 00 00
            r 11 FF 83 B5 20 09 08 40 93 11 00 02 B1 00 00 00 00 24 00 00
";
        let mut capture = Capture::parse(text).unwrap();
        redact_capture(&mut capture);
        let out = capture.to_text();
        assert!(
            out.contains("20 09 08 40 93 11 00 02 ** ** ** ** ** ** ** **"),
            "{out}"
        );
    }
}
