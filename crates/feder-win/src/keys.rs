//! Keyboard keys as USB HID usages, the form mice store them in.
//!
//! A mouse sends the usage of a physical key; what it types depends on the
//! keyboard layout. So Feder names keys with the current Windows layout
//! (`GetKeyNameTextW`) and turns a typed character into the physical key
//! that produces it (`VkKeyScanExW`), e.g. `-` on a German layout is the key
//! a US layout calls `/`.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyNameTextW, GetKeyboardLayout, MAPVK_VK_TO_CHAR, MAPVK_VK_TO_VSC_EX, MAPVK_VSC_TO_VK_EX,
    MapVirtualKeyExW, VkKeyScanExW,
};

/// Extended (E0-prefixed) scan codes carry this bit.
const EXT: u16 = 0xE000;

/// USB HID keyboard usage → set-1 scan code (USB HID to PS/2 table).
const TABLE: &[(u8, u16)] = &[
    (0x04, 0x1E),
    (0x05, 0x30),
    (0x06, 0x2E),
    (0x07, 0x20),
    (0x08, 0x12),
    (0x09, 0x21),
    (0x0A, 0x22),
    (0x0B, 0x23),
    (0x0C, 0x17),
    (0x0D, 0x24),
    (0x0E, 0x25),
    (0x0F, 0x26),
    (0x10, 0x32),
    (0x11, 0x31),
    (0x12, 0x18),
    (0x13, 0x19),
    (0x14, 0x10),
    (0x15, 0x13),
    (0x16, 0x1F),
    (0x17, 0x14),
    (0x18, 0x16),
    (0x19, 0x2F),
    (0x1A, 0x11),
    (0x1B, 0x2D),
    (0x1C, 0x15),
    (0x1D, 0x2C),
    (0x1E, 0x02),
    (0x1F, 0x03),
    (0x20, 0x04),
    (0x21, 0x05),
    (0x22, 0x06),
    (0x23, 0x07),
    (0x24, 0x08),
    (0x25, 0x09),
    (0x26, 0x0A),
    (0x27, 0x0B),
    (0x28, 0x1C),
    (0x29, 0x01),
    (0x2A, 0x0E),
    (0x2B, 0x0F),
    (0x2C, 0x39),
    (0x2D, 0x0C),
    (0x2E, 0x0D),
    (0x2F, 0x1A),
    (0x30, 0x1B),
    (0x31, 0x2B),
    (0x33, 0x27),
    (0x34, 0x28),
    (0x35, 0x29),
    (0x36, 0x33),
    (0x37, 0x34),
    (0x38, 0x35),
    (0x39, 0x3A),
    (0x3A, 0x3B),
    (0x3B, 0x3C),
    (0x3C, 0x3D),
    (0x3D, 0x3E),
    (0x3E, 0x3F),
    (0x3F, 0x40),
    (0x40, 0x41),
    (0x41, 0x42),
    (0x42, 0x43),
    (0x43, 0x44),
    (0x44, 0x57),
    (0x45, 0x58),
    (0x46, EXT | 0x37),
    (0x47, 0x46),
    (0x49, EXT | 0x52),
    (0x4A, EXT | 0x47),
    (0x4B, EXT | 0x49),
    (0x4C, EXT | 0x53),
    (0x4D, EXT | 0x4F),
    (0x4E, EXT | 0x51),
    (0x4F, EXT | 0x4D),
    (0x50, EXT | 0x4B),
    (0x51, EXT | 0x50),
    (0x52, EXT | 0x48),
    (0x53, 0x45),
    (0x54, EXT | 0x35),
    (0x55, 0x37),
    (0x56, 0x4A),
    (0x57, 0x4E),
    (0x58, EXT | 0x1C),
    (0x59, 0x4F),
    (0x5A, 0x50),
    (0x5B, 0x51),
    (0x5C, 0x4B),
    (0x5D, 0x4C),
    (0x5E, 0x4D),
    (0x5F, 0x47),
    (0x60, 0x48),
    (0x61, 0x49),
    (0x62, 0x52),
    (0x63, 0x53),
    (0x64, 0x56),
    (0x65, EXT | 0x5D),
    (0x68, 0x64),
    (0x69, 0x65),
    (0x6A, 0x66),
    (0x6B, 0x67),
    (0x6C, 0x68),
    (0x6D, 0x69),
    (0x6E, 0x6A),
    (0x6F, 0x6B),
    (0x70, 0x6C),
    (0x71, 0x6D),
    (0x72, 0x6E),
    (0x73, 0x76),
];

/// Set-1 scan code of a usage (extended keys with 0xE000 set).
pub fn scancode(usage: u8) -> Option<u16> {
    TABLE.iter().find(|(u, _)| *u == usage).map(|(_, sc)| *sc)
}

/// Usage of a set-1 scan code.
pub fn usage_for_scancode(scancode: u16) -> Option<u8> {
    TABLE
        .iter()
        .find(|(_, sc)| *sc == scancode)
        .map(|(u, _)| *u)
}

/// Name of the key with `usage` in the current keyboard layout ("Z", "ß",
/// "Eingabe", "F5", ...).
pub fn key_label(usage: u8) -> String {
    let Some(sc) = scancode(usage) else {
        return feder_core::trf!("Key {usage:#04X}", "Taste {usage:#04X}");
    };
    if let Some(c) = key_char(sc) {
        return c.to_uppercase().collect();
    }
    let lparam = (i32::from(sc & 0xFF) << 16) | if sc & EXT != 0 { 1 << 24 } else { 0 };
    let mut buf = [0u16; 64];
    // SAFETY: `buf` is writable for its full length, which we pass.
    let n = unsafe { GetKeyNameTextW(lparam, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        return feder_core::trf!("Key {usage:#04X}", "Taste {usage:#04X}");
    }
    let name = String::from_utf16_lossy(&buf[..n as usize]);
    // Single letters come back in upper case already; longer names are
    // shown as Windows writes them ("EINGABE" on German systems).
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => c.to_string(),
        _ => {
            let lower = name.to_lowercase();
            let mut out = String::new();
            let mut upper_next = true;
            for c in lower.chars() {
                if upper_next {
                    out.extend(c.to_uppercase());
                } else {
                    out.push(c);
                }
                upper_next = c == ' ' || c == '-';
            }
            out
        }
    }
}

/// The character a non-extended key types without modifiers, dead keys
/// included (`^` and `´` on a German layout, which `GetKeyNameTextW` calls
/// "ZIRKUMFLEX" and "AKUT").
fn key_char(sc: u16) -> Option<char> {
    if sc & EXT != 0 {
        return None;
    }
    // SAFETY: plain calls without pointers; layout 0 = this thread's layout.
    let layout = unsafe { GetKeyboardLayout(0) };
    // SAFETY: as above.
    let vk = unsafe { MapVirtualKeyExW(u32::from(sc), MAPVK_VSC_TO_VK_EX, layout) };
    if vk == 0 {
        return None;
    }
    // SAFETY: as above. Dead keys come back with the top bit set.
    let ch = unsafe { MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, layout) } & 0x7FFF_FFFF;
    char::from_u32(ch).filter(|c| !c.is_control() && !c.is_whitespace())
}

/// The physical key and the modifier bits (1 Ctrl, 2 Shift, 4 Alt) that
/// type `c` in the current keyboard layout.
pub fn usage_for_char(c: char) -> Option<(u8, u8)> {
    let mut units = [0u16; 2];
    let encoded = c.encode_utf16(&mut units);
    if encoded.len() != 1 {
        return None;
    }
    // SAFETY: plain calls without pointers; layout 0 = this thread's layout.
    let layout = unsafe { GetKeyboardLayout(0) };
    // SAFETY: as above.
    let scan = unsafe { VkKeyScanExW(encoded[0], layout) };
    if scan == -1 {
        return None;
    }
    let vk = (scan & 0xFF) as u32;
    let state = ((scan >> 8) & 0xFF) as u8;
    // SAFETY: as above.
    let sc = unsafe { MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC_EX, layout) } as u16;
    let sc = if sc & 0xFF00 == 0xE000 {
        EXT | (sc & 0xFF)
    } else {
        sc & 0xFF
    };
    let usage = usage_for_scancode(sc)?;
    // VkKeyScan: 1 Shift, 2 Ctrl, 4 Alt; HID modifier bits: 1 Ctrl, 2 Shift, 4 Alt.
    let mut mods = 0;
    if state & 1 != 0 {
        mods |= 0x02;
    }
    if state & 2 != 0 {
        mods |= 0x01;
    }
    if state & 4 != 0 {
        mods |= 0x04;
    }
    Some((usage, mods))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_consistent() {
        for (usage, sc) in TABLE {
            assert_eq!(usage_for_scancode(*sc), Some(*usage), "{usage:#04X}");
        }
        assert_eq!(scancode(0x1E), Some(0x02), "1");
        assert_eq!(scancode(0x52), Some(EXT | 0x48), "arrow up");
    }

    #[test]
    fn digits_are_found_on_any_layout() {
        // Digits sit on the same physical keys on US and German layouts.
        assert_eq!(usage_for_char('1').map(|(u, _)| u), Some(0x1E));
        assert_eq!(usage_for_char('0').map(|(u, _)| u), Some(0x27));
    }
}
