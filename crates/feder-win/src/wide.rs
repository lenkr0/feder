use std::iter;

/// Converts a string to a NUL-terminated UTF-16 buffer for Win32 calls.
pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(iter::once(0)).collect()
}

/// Copies `s` into a fixed-size UTF-16 field (like `szTip`), truncating if
/// needed. The result is always NUL-terminated and never ends in half of a
/// surrogate pair.
pub fn fill_wide(dst: &mut [u16], s: &str) {
    if dst.is_empty() {
        return;
    }
    let max = dst.len() - 1;
    let mut len = 0;
    for ch in s.chars() {
        let mut buf = [0u16; 2];
        let units = ch.encode_utf16(&mut buf);
        if len + units.len() > max {
            break;
        }
        dst[len..len + units.len()].copy_from_slice(units);
        len += units.len();
    }
    dst[len..].fill(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_wide_is_nul_terminated() {
        assert_eq!(to_wide("ab"), vec![97, 98, 0]);
    }

    #[test]
    fn fill_wide_truncates_without_splitting_surrogates() {
        let mut dst = [0xFFFFu16; 4];
        fill_wide(&mut dst, "ab⚡😀");
        // "a", "b", "⚡" fit; the emoji needs two units and would not leave room for NUL.
        assert_eq!(dst, [97, 98, 0x26A1, 0]);
    }
}
