//! Button assignments stored in a mouse (Razer layout of the seven function
//! bytes: `type, length, data...`).
//!
//! Function encodings follow OpenNaga (MIT) and secbird (MIT/Apache-2.0),
//! verified on our Naga X and Naga V2 HyperSpeed; see
//! `docs/protocols/razer.md`. Anything Feder does not recognise is kept as
//! raw bytes and never rewritten unless the user replaces it.

use serde::{Deserialize, Serialize};

/// Modifier bits of a key assignment.
pub mod mods {
    pub const CTRL: u8 = 0x01;
    pub const SHIFT: u8 = 0x02;
    pub const ALT: u8 = 0x04;
    pub const WIN: u8 = 0x08;
}

/// Mouse buttons in a mouse-button assignment.
pub mod mouse {
    pub const LEFT: u8 = 1;
    pub const RIGHT: u8 = 2;
    pub const MIDDLE: u8 = 3;
    pub const BACK: u8 = 4;
    pub const FORWARD: u8 = 5;
    pub const WHEEL_UP: u8 = 9;
    pub const WHEEL_DOWN: u8 = 10;
}

/// DPI functions.
pub mod dpi {
    pub const UP: u8 = 1;
    pub const DOWN: u8 = 2;
    /// Steps through the stages (single DPI button, e.g. Naga X).
    pub const CYCLE: u8 = 6;
}

/// Consumer-control usages offered for media keys.
pub mod media {
    pub const PLAY_PAUSE: u16 = 0x00CD;
    pub const NEXT: u16 = 0x00B5;
    pub const PREVIOUS: u16 = 0x00B6;
    pub const VOLUME_UP: u16 = 0x00E9;
    pub const VOLUME_DOWN: u16 = 0x00EA;
    pub const MUTE: u16 = 0x00E2;
}

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Disabled,
    /// A mouse button or wheel step ([`mouse`]).
    Mouse(u8),
    /// A keyboard key: modifier bits ([`mods`]) and a USB HID usage.
    Key {
        modifiers: u8,
        usage: u8,
    },
    /// A DPI function ([`dpi`]).
    Dpi(u8),
    /// A consumer-control usage ([`media`]).
    Media(u16),
    /// HyperShift while held: the other layer is active.
    HyperShift,
    /// Something Feder does not edit (macro, turbo, profile switch, ...).
    Other([u8; 7]),
}

/// HyperShift while held. The latching variant (`0C 01 02`) is never written.
pub const HYPERSHIFT: [u8; 7] = [0x0C, 1, 1, 0, 0, 0, 0];

impl Action {
    /// Decodes function bytes. Every recognised form must encode back to the
    /// same bytes; otherwise it stays [`Action::Other`].
    pub fn decode(f: [u8; 7]) -> Action {
        let action = match (f[0], f[1]) {
            _ if f == [0; 7] => Action::Disabled,
            (0x01, 1) => Action::Mouse(f[2]),
            (0x02, 2) => Action::Key {
                modifiers: f[2],
                usage: f[3],
            },
            (0x06, 1) => Action::Dpi(f[2]),
            (0x0A, 2) => Action::Media(u16::from_be_bytes([f[2], f[3]])),
            (0x0C, 1) if f == HYPERSHIFT => Action::HyperShift,
            _ => Action::Other(f),
        };
        if action.encode() == f {
            action
        } else {
            Action::Other(f)
        }
    }

    pub fn encode(self) -> [u8; 7] {
        match self {
            Action::Disabled => [0; 7],
            Action::Mouse(b) => [0x01, 1, b, 0, 0, 0, 0],
            Action::Key { modifiers, usage } => [0x02, 2, modifiers, usage, 0, 0, 0],
            Action::Dpi(d) => [0x06, 1, d, 0, 0, 0, 0],
            Action::Media(u) => {
                let [hi, lo] = u.to_be_bytes();
                [0x0A, 2, hi, lo, 0, 0, 0]
            }
            Action::HyperShift => HYPERSHIFT,
            Action::Other(f) => f,
        }
    }
}

/// One assignment as stored in the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonAssign {
    /// Control ID.
    pub button: u8,
    /// 0 normal, 1 HyperShift.
    pub layer: u8,
    pub function: [u8; 7],
}

impl ButtonAssign {
    pub fn action(&self) -> Action {
        Action::decode(self.function)
    }
}

/// One remappable control of a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonInfo {
    pub id: u8,
    /// English name ("Side button 1", "DPI up", ...).
    pub name: String,
    /// Feder never changes this control (the left button).
    pub locked: bool,
}

/// English name of a Razer control ID.
pub fn razer_button_name(id: u8) -> String {
    match id {
        0x01 => "Left button".into(),
        0x02 => "Right button".into(),
        0x03 => "Wheel click".into(),
        0x09 => "Wheel up".into(),
        0x0A => "Wheel down".into(),
        0x0B => "DPI up".into(),
        0x0C => "DPI down".into(),
        0x34 => "Wheel tilt left".into(),
        0x35 => "Wheel tilt right".into(),
        0x60 => "DPI button".into(),
        0x40..=0x4B => format!("Side button {}", id - 0x40 + 1),
        other => format!("Control {other:#04X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_unknowns() {
        for f in [
            [0x01, 1, 1, 0, 0, 0, 0],
            [0x02, 2, 0, 0x1E, 0, 0, 0],
            [0x02, 2, mods::CTRL | mods::SHIFT, 0x04, 0, 0, 0],
            [0x06, 1, dpi::CYCLE, 0, 0, 0, 0],
            [0x0A, 2, 0x00, 0xCD, 0, 0, 0],
            HYPERSHIFT,
            [0; 7],
        ] {
            assert_eq!(Action::decode(f).encode(), f, "{f:02X?}");
            assert!(!matches!(Action::decode(f), Action::Other(_)), "{f:02X?}");
        }
        // Factory short key form and latching HyperShift stay raw.
        for f in [
            [0x02, 1, 0x00, 0x1E, 0, 0, 0],
            [0x0C, 1, 2, 0, 0, 0, 0],
            [0x0E, 3, 0x68, 0, 0x14, 0, 0],
        ] {
            assert_eq!(Action::decode(f), Action::Other(f));
        }
        assert_eq!(
            Action::decode([0x02, 2, 0, 0x1E, 0, 0, 0]),
            Action::Key {
                modifiers: 0,
                usage: 0x1E
            }
        );
    }

    #[test]
    fn names() {
        assert_eq!(razer_button_name(0x40), "Side button 1");
        assert_eq!(razer_button_name(0x4B), "Side button 12");
        assert_eq!(razer_button_name(0x60), "DPI button");
    }
}
