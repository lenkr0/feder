//! HID++ 1.0 receiver registers (Lightspeed, Unifying, Bolt).

use feder_core::db::ReceiverKind;
use feder_core::transport::HidTransport;

use crate::session::byte;
use crate::{HidppError, INDEX_SELF, Session};

/// A device paired to a receiver slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub slot: u8,
    /// Wireless product ID.
    pub wpid: u16,
    /// Device kind (low nibble): 1 keyboard, 2 mouse, …
    pub kind: u8,
}

/// Reads the pairing information of one slot. `None` if the slot is empty.
pub fn pairing<T: HidTransport>(
    session: &mut Session<T>,
    kind: ReceiverKind,
    slot: u8,
) -> Result<Option<Pairing>, HidppError> {
    match kind {
        ReceiverKind::Lightspeed | ReceiverKind::Unifying => {
            // Register 0xB5, sub-address 0x20 + slot - 1:
            // [0] echo, [3..5] WPID big-endian, [7] low nibble = kind.
            let p = session.read_register(INDEX_SELF, 0xB5, true, &[0x1F + slot])?;
            let wpid = u16::from_be_bytes([byte(&p, 3)?, byte(&p, 4)?]);
            Ok((wpid != 0).then(|| Pairing {
                slot,
                wpid,
                kind: p.get(7).copied().unwrap_or(0) & 0x0F,
            }))
        }
        ReceiverKind::Bolt => {
            // Register 0xB5, sub-address 0x50 + slot:
            // [1] low nibble = kind, [2..4] WPID little-endian, [4..8] unit ID.
            let p = session.read_register(INDEX_SELF, 0xB5, true, &[0x50 + slot])?;
            let wpid = u16::from_le_bytes([byte(&p, 2)?, byte(&p, 3)?]);
            Ok((wpid != 0).then(|| Pairing {
                slot,
                wpid,
                kind: byte(&p, 1).unwrap_or(0) & 0x0F,
            }))
        }
    }
}

/// Number of devices currently connected to the receiver (register 0x02).
pub fn connected_count<T: HidTransport>(session: &mut Session<T>) -> Result<u8, HidppError> {
    let p = session.read_register(INDEX_SELF, 0x02, false, &[])?;
    byte(&p, 1)
}

/// Notification flags of the receiver (register 0x00, 24 bits).
pub fn notification_flags<T: HidTransport>(session: &mut Session<T>) -> Result<u32, HidppError> {
    let p = session.read_register(INDEX_SELF, 0x00, false, &[])?;
    Ok(u32::from_be_bytes([
        0,
        byte(&p, 0)?,
        byte(&p, 1)?,
        byte(&p, 2)?,
    ]))
}

/// Human-readable device kind.
pub fn kind_name(kind: u8) -> &'static str {
    match kind {
        1 => "keyboard",
        2 => "mouse",
        3 => "numpad",
        4 => "presenter",
        8 => "trackball",
        9 => "touchpad",
        _ => "unknown",
    }
}
