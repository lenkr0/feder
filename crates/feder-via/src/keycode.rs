//! Keycodes of VIA keymaps.
//!
//! The numbers are interoperability facts from QMK's keycode tables and the
//! VIA app (both GPL, facts only, no code taken). They changed with VIA
//! protocol 11 (QMK's renumbering of 2022) and again for macros and
//! keyboard-specific codes in protocol 12; see `docs/research/via-mchose.md`.
//! Codes Feder does not recognise stay [`Keycode::Other`] and are written back
//! unchanged.

/// Modifier bits of [`Keycode::Mods`] (bit 4 selects the right-hand keys).
pub mod mods {
    pub const CTRL: u8 = 0x01;
    pub const SHIFT: u8 = 0x02;
    pub const ALT: u8 = 0x04;
    pub const GUI: u8 = 0x08;
    pub const RIGHT: u8 = 0x10;
}

/// QMK's codes for system and media functions in the basic range.
pub mod special {
    pub const POWER: u8 = 0xA5;
    pub const SLEEP: u8 = 0xA6;
    pub const WAKE: u8 = 0xA7;
    pub const MUTE: u8 = 0xA8;
    pub const VOLUME_UP: u8 = 0xA9;
    pub const VOLUME_DOWN: u8 = 0xAA;
    pub const NEXT: u8 = 0xAB;
    pub const PREVIOUS: u8 = 0xAC;
    pub const STOP: u8 = 0xAD;
    pub const PLAY_PAUSE: u8 = 0xAE;
    pub const MEDIA_SELECT: u8 = 0xAF;
    pub const EJECT: u8 = 0xB0;
    pub const MAIL: u8 = 0xB1;
    pub const CALCULATOR: u8 = 0xB2;
    pub const MY_COMPUTER: u8 = 0xB3;
    pub const SEARCH: u8 = 0xB4;
    pub const BROWSER_HOME: u8 = 0xB5;
    pub const BROWSER_BACK: u8 = 0xB6;
    pub const BROWSER_FORWARD: u8 = 0xB7;
    pub const BROWSER_STOP: u8 = 0xB8;
    pub const BROWSER_REFRESH: u8 = 0xB9;
    pub const BROWSER_FAVORITES: u8 = 0xBA;
    pub const FAST_FORWARD: u8 = 0xBB;
    pub const REWIND: u8 = 0xBC;
    pub const BRIGHTNESS_UP: u8 = 0xBD;
    pub const BRIGHTNESS_DOWN: u8 = 0xBE;
    pub const CONTROL_PANEL: u8 = 0xBF;
    pub const ASSISTANT: u8 = 0xC0;
    pub const MISSION_CONTROL: u8 = 0xC1;
    pub const LAUNCHPAD: u8 = 0xC2;
    /// First and last mouse-key code.
    pub const MOUSE_FIRST: u8 = 0xCD;
    pub const MOUSE_LAST: u8 = 0xDF;
}

/// RGB lighting functions (offset from the lighting base, protocol 11+).
pub mod lighting {
    pub const TOGGLE: u8 = 0x20;
    pub const NEXT_EFFECT: u8 = 0x21;
    pub const PREVIOUS_EFFECT: u8 = 0x22;
    pub const HUE_UP: u8 = 0x23;
    pub const HUE_DOWN: u8 = 0x24;
    pub const SATURATION_UP: u8 = 0x25;
    pub const SATURATION_DOWN: u8 = 0x26;
    pub const BRIGHTER: u8 = 0x27;
    pub const DARKER: u8 = 0x28;
    pub const FASTER: u8 = 0x29;
    pub const SLOWER: u8 = 0x2A;
}

/// What a layer key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerOp {
    /// Switches to the layer (TO).
    To,
    /// The layer is active while the key is held (MO).
    Momentary,
    /// Sets the default layer (DF).
    Default,
    /// Toggles the layer (TG).
    Toggle,
    /// The layer is active for the next key press (OSL).
    OneShot,
    /// Held: momentary; tapped repeatedly: toggles (TT).
    TapToggle,
}

/// A decoded keycode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keycode {
    /// Does nothing.
    None,
    /// Falls through to the layer below.
    Transparent,
    /// A keyboard key or modifier key (USB HID usage).
    Key(u8),
    /// A system, media or mouse function of the basic range ([`special`]).
    Special(u8),
    /// A key with modifiers held ([`mods`]).
    Mods {
        mods: u8,
        key: u8,
    },
    Layer {
        op: LayerOp,
        layer: u8,
    },
    /// An RGB or backlight function ([`lighting`]).
    Lighting(u8),
    /// A function defined by the keyboard's firmware.
    Custom(u8),
    Macro(u8),
    /// Bootloader, reboot, debug, EEPROM reset and other firmware functions.
    Firmware(u8),
    /// Anything else, kept as it is.
    Other(u16),
}

/// Number ranges of one protocol generation.
struct Table {
    layer: &'static [(LayerOp, u16)],
    macros: Option<u16>,
    custom: Option<u16>,
    lighting: Option<u16>,
    firmware: Option<u16>,
}

const V11: Table = Table {
    layer: &[
        (LayerOp::To, 0x5200),
        (LayerOp::Momentary, 0x5220),
        (LayerOp::Default, 0x5240),
        (LayerOp::Toggle, 0x5260),
        (LayerOp::OneShot, 0x5280),
        (LayerOp::TapToggle, 0x52C0),
    ],
    macros: Some(0x7702),
    custom: Some(0x7F00),
    lighting: Some(0x7800),
    firmware: Some(0x7C00),
};

const V12: Table = Table {
    macros: Some(0x7700),
    custom: Some(0x7E00),
    ..V11
};

const V10: Table = Table {
    layer: &[
        (LayerOp::To, 0x5000),
        (LayerOp::Momentary, 0x5100),
        (LayerOp::Default, 0x5200),
        (LayerOp::Toggle, 0x5300),
        (LayerOp::OneShot, 0x5400),
        (LayerOp::TapToggle, 0x5800),
    ],
    macros: Some(0x5F12),
    custom: Some(0x5F80),
    lighting: None,
    firmware: None,
};

const V9: Table = Table {
    layer: &[
        (LayerOp::To, 0x5010),
        (LayerOp::Momentary, 0x5100),
        (LayerOp::Default, 0x5200),
        (LayerOp::Toggle, 0x5300),
        (LayerOp::OneShot, 0x5400),
        (LayerOp::TapToggle, 0x5800),
    ],
    ..V10
};

fn table(version: u16) -> &'static Table {
    match version {
        0..=9 => &V9,
        10 => &V10,
        11 => &V11,
        _ => &V12,
    }
}

/// Layer keys reach 16 layers; the protocol 11+ blocks hold 32 codes each.
const LAYERS: u16 = 16;
/// Macro and keyboard-specific codes per block.
const BLOCK: u16 = 0x40;

impl Keycode {
    /// Decodes a keycode of a keyboard speaking VIA protocol `version`.
    pub fn decode(code: u16, version: u16) -> Keycode {
        let t = table(version);
        let in_block = |base: Option<u16>, size: u16| {
            base.and_then(|b| code.checked_sub(b))
                .filter(|&n| n < size)
                .map(|n| n as u8)
        };
        match code {
            0x0000 => return Keycode::None,
            0x0001 => return Keycode::Transparent,
            0x0004..=0x00A4 | 0x00E0..=0x00E7 => return Keycode::Key(code as u8),
            0x00A5..=0x00C2 | 0x00CD..=0x00DF => return Keycode::Special(code as u8),
            0x0100..=0x1FFF => {
                let key = (code & 0xFF) as u8;
                if matches!(key, 0x04..=0xA4) {
                    return Keycode::Mods {
                        mods: (code >> 8) as u8 & 0x1F,
                        key,
                    };
                }
            }
            _ => {}
        }
        for &(op, base) in t.layer {
            if let Some(layer) = in_block(Some(base), LAYERS) {
                return Keycode::Layer { op, layer };
            }
        }
        if let Some(n) = in_block(t.lighting, 0x100) {
            return Keycode::Lighting(n);
        }
        if let Some(n) = in_block(t.macros, BLOCK) {
            return Keycode::Macro(n);
        }
        if let Some(n) = in_block(t.custom, BLOCK) {
            return Keycode::Custom(n);
        }
        if let Some(n) = in_block(t.firmware, 0x20) {
            return Keycode::Firmware(n);
        }
        Keycode::Other(code)
    }

    /// The keycode number for protocol `version`; `None` if that version
    /// has no number for it.
    pub fn encode(self, version: u16) -> Option<u16> {
        let t = table(version);
        Some(match self {
            Keycode::None => 0x0000,
            Keycode::Transparent => 0x0001,
            Keycode::Key(k) | Keycode::Special(k) => u16::from(k),
            Keycode::Mods { mods, key } => {
                if mods == 0 || mods > 0x1F {
                    return None;
                }
                u16::from(mods) << 8 | u16::from(key)
            }
            Keycode::Layer { op, layer } => {
                if u16::from(layer) >= LAYERS {
                    return None;
                }
                let base = t.layer.iter().find(|(o, _)| *o == op)?.1;
                base + u16::from(layer)
            }
            Keycode::Lighting(n) => t.lighting? + u16::from(n),
            Keycode::Macro(n) => t.macros? + u16::from(n).min(BLOCK - 1),
            Keycode::Custom(n) => t.custom? + u16::from(n).min(BLOCK - 1),
            Keycode::Firmware(n) => t.firmware? + u16::from(n),
            Keycode::Other(code) => code,
        })
        .filter(|&code| Keycode::decode(code, version) == self)
    }
}

/// `true` for keycodes Feder never writes: firmware functions such as the
/// bootloader jump. The EEPROM reset (`0x7C03` in protocol 12) is allowed so
/// that a backup can put the factory Fn+Esc back.
pub fn is_forbidden(code: u16, version: u16) -> bool {
    match Keycode::decode(code, version) {
        Keycode::Firmware(n) => n != 3,
        // Older firmware keeps bootloader and debug codes in 0x5C00-0x5CFF.
        Keycode::Other(code) => version <= 10 && (0x5C00..=0x5CFF).contains(&code),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Codes from the GX87 (protocol 12).
    #[test]
    fn gx87_codes() {
        let v = 12;
        assert_eq!(Keycode::decode(0x0029, v), Keycode::Key(0x29));
        assert_eq!(Keycode::decode(0x0001, v), Keycode::Transparent);
        assert_eq!(
            Keycode::decode(0x0807, v),
            Keycode::Mods {
                mods: mods::GUI,
                key: 0x07
            }
        );
        assert_eq!(
            Keycode::decode(0x0A16, v),
            Keycode::Mods {
                mods: mods::GUI | mods::SHIFT,
                key: 0x16
            }
        );
        assert_eq!(
            Keycode::decode(0x5221, v),
            Keycode::Layer {
                op: LayerOp::Momentary,
                layer: 1
            }
        );
        assert_eq!(
            Keycode::decode(0x5202, v),
            Keycode::Layer {
                op: LayerOp::To,
                layer: 2
            }
        );
        assert_eq!(
            Keycode::decode(0x00A9, v),
            Keycode::Special(special::VOLUME_UP)
        );
        assert_eq!(
            Keycode::decode(0x7827, v),
            Keycode::Lighting(lighting::BRIGHTER)
        );
        assert_eq!(Keycode::decode(0x7E03, v), Keycode::Custom(3));
        assert_eq!(Keycode::decode(0x7C03, v), Keycode::Firmware(3));
        assert_eq!(Keycode::decode(0x700B, v), Keycode::Other(0x700B));
        for code in [
            0x0000, 0x0001, 0x0004, 0x00E7, 0x00AE, 0x0807, 0x0A16, 0x5221, 0x5202, 0x7827, 0x7E12,
            0x7C03, 0x700B, 0x7700,
        ] {
            assert_eq!(
                Keycode::decode(code, v).encode(v),
                Some(code),
                "{code:#06X}"
            );
        }
    }

    #[test]
    fn versions_differ() {
        assert_eq!(
            Keycode::decode(0x5101, 10),
            Keycode::Layer {
                op: LayerOp::Momentary,
                layer: 1
            }
        );
        assert_eq!(
            Keycode::Layer {
                op: LayerOp::Momentary,
                layer: 1
            }
            .encode(9),
            Some(0x5101)
        );
        assert_eq!(
            Keycode::decode(0x5011, 9),
            Keycode::Layer {
                op: LayerOp::To,
                layer: 1
            }
        );
        assert_eq!(Keycode::decode(0x7F02, 11), Keycode::Custom(2));
        assert_eq!(Keycode::decode(0x7E02, 12), Keycode::Custom(2));
        assert_eq!(Keycode::Lighting(lighting::TOGGLE).encode(10), None);
    }

    #[test]
    fn invalid_encodings_are_refused() {
        assert_eq!(Keycode::Mods { mods: 0, key: 4 }.encode(12), None);
        assert_eq!(Keycode::Key(0x01).encode(12), None, "0x0001 is transparent");
        assert_eq!(
            Keycode::Layer {
                op: LayerOp::Momentary,
                layer: 16
            }
            .encode(12),
            None
        );
    }

    #[test]
    fn firmware_codes_are_forbidden() {
        assert!(is_forbidden(0x7C00, 12), "bootloader");
        assert!(is_forbidden(0x7C01, 12), "reboot");
        assert!(!is_forbidden(0x7C03, 12), "factory Fn+Esc");
        assert!(is_forbidden(0x5C00, 10));
        assert!(!is_forbidden(0x0004, 12));
    }
}
