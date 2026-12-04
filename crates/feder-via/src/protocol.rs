//! VIA command IDs and the safety class of every request.

use feder_core::guard::Access;

use crate::keycode;

/// Length of every request and reply without the report ID.
pub const REPORT_LEN: usize = 32;
/// Largest block of a buffer read.
pub const MAX_CHUNK: u8 = 28;

pub const PROTOCOL_VERSION: u8 = 0x01;
pub const GET_KEYBOARD_VALUE: u8 = 0x02;
pub const SET_KEYBOARD_VALUE: u8 = 0x03;
pub const GET_KEYCODE: u8 = 0x04;
pub const SET_KEYCODE: u8 = 0x05;
/// Resets the whole keymap to the firmware default. Never sent.
pub const KEYMAP_RESET: u8 = 0x06;
pub const CUSTOM_SET: u8 = 0x07;
pub const CUSTOM_GET: u8 = 0x08;
pub const CUSTOM_SAVE: u8 = 0x09;
/// Clears the EEPROM. Never sent.
pub const EEPROM_RESET: u8 = 0x0A;
/// Jumps to the bootloader. Never sent.
pub const BOOTLOADER: u8 = 0x0B;
pub const MACRO_COUNT: u8 = 0x0C;
pub const MACRO_BUFFER_SIZE: u8 = 0x0D;
pub const MACRO_GET_BUFFER: u8 = 0x0E;
pub const MACRO_SET_BUFFER: u8 = 0x0F;
/// Clears all macros. Never sent.
pub const MACRO_RESET: u8 = 0x10;
pub const LAYER_COUNT: u8 = 0x11;
pub const KEYMAP_GET_BUFFER: u8 = 0x12;
pub const KEYMAP_SET_BUFFER: u8 = 0x13;
/// Reply command byte for a command the firmware does not know.
pub const UNHANDLED: u8 = 0xFF;

/// Keyboard value: milliseconds since power-on (u32).
pub const VALUE_UPTIME: u8 = 0x01;
/// Keyboard value: selected layout options (u32).
pub const VALUE_LAYOUT_OPTIONS: u8 = 0x02;
/// Keyboard value: which keys are held right now.
pub const VALUE_MATRIX_STATE: u8 = 0x03;
/// Keyboard value: firmware version (u32).
pub const VALUE_FIRMWARE_VERSION: u8 = 0x04;
/// Keyboard value (protocol 13): version of the keycode numbering.
pub const VALUE_KEYCODES_VERSION: u8 = 0x06;

/// Custom value channel of the RGB matrix lighting.
pub const CHANNEL_RGB_MATRIX: u8 = 3;
pub const RGB_BRIGHTNESS: u8 = 1;
pub const RGB_EFFECT: u8 = 2;
pub const RGB_SPEED: u8 = 3;
/// Hue and saturation.
pub const RGB_COLOR: u8 = 4;

/// Classifies a request. `report[0]` is the report ID, `report[1]` the command.
///
/// Only known reads pass. Writes are classified once the configuration
/// window needs them; until then they are refused like every unknown
/// command (vendor extensions included).
pub fn classify(report: &[u8]) -> Access {
    let arg = |i: usize| report.get(2 + i).copied().unwrap_or(0);
    match report.get(1).copied() {
        Some(PROTOCOL_VERSION | LAYER_COUNT | MACRO_COUNT | MACRO_BUFFER_SIZE | GET_KEYCODE) => {
            Access::Read
        }
        Some(GET_KEYBOARD_VALUE) => match arg(0) {
            VALUE_UPTIME
            | VALUE_LAYOUT_OPTIONS
            | VALUE_FIRMWARE_VERSION
            | VALUE_KEYCODES_VERSION => Access::Read,
            // Would show what the user is typing; Feder never needs it.
            VALUE_MATRIX_STATE => Access::Sensitive,
            _ => Access::Forbidden,
        },
        Some(KEYMAP_GET_BUFFER) if arg(2) <= MAX_CHUNK => Access::Read,
        // Macros may hold text the user stored, even passwords.
        Some(MACRO_GET_BUFFER) => Access::Sensitive,
        Some(CUSTOM_GET) if arg(0) == CHANNEL_RGB_MATRIX && (1..=4).contains(&arg(1)) => {
            Access::Read
        }
        _ => Access::Forbidden,
    }
}

/// VIA protocol versions whose keymap and lighting writes were tested on a
/// device.
pub const WRITES_TESTED: &[u16] = &[12];

/// Like [`classify`], plus the writes of the configuration window: one
/// keycode (never a firmware function such as the bootloader jump) and the
/// RGB matrix values. Everything else stays refused, including keymap,
/// macro and EEPROM resets.
pub fn classify_write(report: &[u8], version: u16) -> Access {
    let arg = |i: usize| report.get(2 + i).copied().unwrap_or(0);
    match report.get(1).copied() {
        Some(SET_KEYCODE) => {
            let code = u16::from_be_bytes([arg(3), arg(4)]);
            if arg(0) < 16 && !keycode::is_forbidden(code, version) {
                Access::Write
            } else {
                Access::Forbidden
            }
        }
        Some(CUSTOM_SET) if arg(0) == CHANNEL_RGB_MATRIX && (1..=4).contains(&arg(1)) => {
            Access::Write
        }
        Some(CUSTOM_SAVE) if arg(0) == CHANNEL_RGB_MATRIX => Access::Write,
        _ => classify(report),
    }
}

/// The request that sets one keycode (with report ID 0).
pub fn set_keycode_request(layer: u8, row: u8, col: u8, code: u16) -> [u8; REPORT_LEN + 1] {
    let mut r = [0u8; REPORT_LEN + 1];
    let [hi, lo] = code.to_be_bytes();
    r[1..7].copy_from_slice(&[SET_KEYCODE, layer, row, col, hi, lo]);
    r
}

/// The request that sets one RGB matrix value (with report ID 0); it takes
/// effect at once but is lost at power-off until [`custom_save_request`].
pub fn custom_set_request(value_id: u8, value: &[u8]) -> [u8; REPORT_LEN + 1] {
    let mut r = [0u8; REPORT_LEN + 1];
    r[1..4].copy_from_slice(&[CUSTOM_SET, CHANNEL_RGB_MATRIX, value_id]);
    r[4..4 + value.len()].copy_from_slice(value);
    r
}

/// The request that stores the RGB matrix values in the EEPROM.
pub fn custom_save_request() -> [u8; REPORT_LEN + 1] {
    let mut r = [0u8; REPORT_LEN + 1];
    r[1..3].copy_from_slice(&[CUSTOM_SAVE, CHANNEL_RGB_MATRIX]);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_may_set_keycodes_but_not_firmware_functions() {
        let set = |code| set_keycode_request(1, 2, 3, code);
        assert_eq!(&set(0x0004)[..8], &[0, 0x05, 1, 2, 3, 0x00, 0x04, 0]);
        assert_eq!(classify_write(&set(0x0004), 12), Access::Write);
        assert_eq!(
            classify_write(&set(0x7C03), 12),
            Access::Write,
            "factory Fn+Esc"
        );
        assert_eq!(
            classify_write(&set(0x7C00), 12),
            Access::Forbidden,
            "bootloader"
        );
        assert_eq!(
            classify_write(&set(0x7C01), 12),
            Access::Forbidden,
            "reboot"
        );
        assert_eq!(classify(&set(0x0004)), Access::Forbidden, "probe");
        let mut save = vec![0; REPORT_LEN + 1];
        save[1..3].copy_from_slice(&[CUSTOM_SAVE, CHANNEL_RGB_MATRIX]);
        assert_eq!(classify_write(&save, 12), Access::Write);
        for command in [
            KEYMAP_RESET,
            EEPROM_RESET,
            BOOTLOADER,
            MACRO_RESET,
            KEYMAP_SET_BUFFER,
        ] {
            let mut r = vec![0; REPORT_LEN + 1];
            r[1] = command;
            assert_eq!(classify_write(&r, 12), Access::Forbidden, "{command:#04X}");
        }
    }

    fn request(bytes: &[u8]) -> Vec<u8> {
        let mut r = vec![0; REPORT_LEN + 1];
        r[1..=bytes.len()].copy_from_slice(bytes);
        r
    }

    #[test]
    fn reads_pass() {
        for r in [
            request(&[PROTOCOL_VERSION]),
            request(&[LAYER_COUNT]),
            request(&[GET_KEYBOARD_VALUE, VALUE_FIRMWARE_VERSION]),
            request(&[KEYMAP_GET_BUFFER, 0x01, 0xC0, 28]),
            request(&[CUSTOM_GET, CHANNEL_RGB_MATRIX, RGB_EFFECT]),
        ] {
            assert_eq!(classify(&r), Access::Read, "{r:02X?}");
        }
    }

    #[test]
    fn resets_bootloader_and_writes_are_refused() {
        for r in [
            request(&[KEYMAP_RESET]),
            request(&[EEPROM_RESET]),
            request(&[BOOTLOADER]),
            request(&[MACRO_RESET]),
            request(&[SET_KEYCODE, 0, 0, 0, 0x00, 0x04]),
            request(&[KEYMAP_SET_BUFFER, 0, 0, 2, 0x00, 0x04]),
            request(&[MACRO_SET_BUFFER, 0, 0, 1, 0x41]),
            request(&[SET_KEYBOARD_VALUE, VALUE_LAYOUT_OPTIONS, 0, 0, 0, 1]),
            request(&[CUSTOM_SET, CHANNEL_RGB_MATRIX, RGB_BRIGHTNESS, 0]),
            request(&[CUSTOM_SAVE, CHANNEL_RGB_MATRIX]),
            request(&[CUSTOM_GET, 0, 1]),
            request(&[KEYMAP_GET_BUFFER, 0, 0, 29]),
            request(&[GET_KEYBOARD_VALUE, 0x42]),
            request(&[0x21]),
            vec![0],
        ] {
            assert_eq!(classify(&r), Access::Forbidden, "{r:02X?}");
        }
    }

    #[test]
    fn key_state_and_macros_are_sensitive() {
        assert_eq!(
            classify(&request(&[GET_KEYBOARD_VALUE, VALUE_MATRIX_STATE])),
            Access::Sensitive
        );
        assert_eq!(
            classify(&request(&[MACRO_GET_BUFFER, 0, 0, 28])),
            Access::Sensitive
        );
    }
}
