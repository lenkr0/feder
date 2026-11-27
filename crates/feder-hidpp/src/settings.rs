//! Reading mouse settings: DPI (0x2201 / 0x2202), report rate (0x8060 /
//! 0x8061) and the onboard-profile mode (0x8100). Read-only.

use feder_core::transport::HidTransport;

use crate::features::{
    ADJUSTABLE_DPI, EXTENDED_ADJUSTABLE_DPI, EXTENDED_REPORT_RATE, ONBOARD_PROFILES, REPORT_RATE,
};
use crate::session::{FeatureEntry, byte};
use crate::{HidppError, Session};

/// A range of DPI values with a fixed step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DpiRange {
    pub from: u16,
    pub to: u16,
    pub step: u16,
}

/// DPI capabilities and current value of one sensor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DpiInfo {
    pub current: u16,
    pub default: Option<u16>,
    pub min: u16,
    pub max: u16,
    /// Ranges, e.g. 100-200 in steps of 1, 200-500 in steps of 2, ...
    /// (the PRO X SUPERLIGHT 2 reports nine of them).
    pub ranges: Vec<DpiRange>,
    /// Discrete values not covered by a range.
    pub values: Vec<u16>,
}

/// Report rate: supported values and the current one, in Hz.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RateInfo {
    pub current_hz: Option<u16>,
    pub supported_hz: Vec<u16>,
}

/// Who owns DPI and report rate (feature 0x8100).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileMode {
    /// The active onboard profile; host changes are temporary or ignored.
    Onboard,
    /// The host sets DPI and report rate (until the next power cycle).
    Host,
    Other(u8),
}

/// Report rates of feature 0x8061, by index.
const EXTENDED_RATES_HZ: [u16; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];

/// Decodes a DPI list: big-endian u16 values ending with 0. A value with the
/// three top bits set (0xE000) is a step marker: the values before and after
/// it bound a range with that step. Returns the ranges, the discrete values
/// outside ranges and whether the terminating 0 was found.
pub fn parse_dpi_list(data: &[u8]) -> (Vec<DpiRange>, Vec<u16>, bool) {
    let mut items = Vec::new();
    let mut terminated = false;
    for pair in data.as_chunks::<2>().0 {
        let v = u16::from_be_bytes(*pair);
        if v == 0 {
            terminated = true;
            break;
        }
        items.push(v);
    }
    let is_marker = |v: u16| v & 0xE000 == 0xE000;
    let mut ranges = Vec::new();
    let mut used = vec![false; items.len()];
    for i in 1..items.len().saturating_sub(1) {
        if is_marker(items[i]) {
            let (from, to) = (items[i - 1], items[i + 1]);
            if !is_marker(from) && !is_marker(to) {
                ranges.push(DpiRange {
                    from,
                    to,
                    step: items[i] & 0x1FFF,
                });
                used[i - 1] = true;
                used[i + 1] = true;
            }
            used[i] = true;
        }
    }
    let values = items
        .iter()
        .zip(&used)
        .filter(|(v, used)| !**used && !is_marker(**v))
        .map(|(v, _)| *v)
        .collect();
    (ranges, values, terminated)
}

fn dpi_info(
    current: u16,
    default: Option<u16>,
    ranges: Vec<DpiRange>,
    values: Vec<u16>,
) -> DpiInfo {
    let bounds: Vec<u16> = ranges
        .iter()
        .flat_map(|r| [r.from, r.to])
        .chain(values.iter().copied())
        .collect();
    DpiInfo {
        current,
        default: default.filter(|&d| d != 0),
        min: bounds.iter().copied().min().unwrap_or(current),
        max: bounds.iter().copied().max().unwrap_or(current),
        ranges,
        values,
    }
}

/// Reads DPI capabilities and the current DPI of sensor 0.
pub fn read_dpi<T: HidTransport>(
    session: &mut Session<T>,
    dev: u8,
    table: &[FeatureEntry],
) -> Option<Result<DpiInfo, HidppError>> {
    if let Some(index) = Session::<T>::find(table, EXTENDED_ADJUSTABLE_DPI) {
        return Some(read_extended_dpi(session, dev, index));
    }
    let index = Session::<T>::find(table, ADJUSTABLE_DPI)?;
    Some((|| {
        let list = session.call(dev, index, 1, &[0])?;
        let (ranges, values, _) = parse_dpi_list(list.get(1..).unwrap_or_default());
        let p = session.call(dev, index, 2, &[0])?;
        let current = u16::from_be_bytes([byte(&p, 1)?, byte(&p, 2)?]);
        let default = p.get(3..5).map(|d| u16::from_be_bytes([d[0], d[1]]));
        // A current value of 0 means "use the default".
        let current = if current == 0 {
            default.unwrap_or(0)
        } else {
            current
        };
        Ok(dpi_info(current, default, ranges, values))
    })())
}

fn read_extended_dpi<T: HidTransport>(
    session: &mut Session<T>,
    dev: u8,
    index: u8,
) -> Result<DpiInfo, HidppError> {
    // Ranges for the X direction: one byte stream spread over several pages.
    let mut raw = Vec::new();
    for page in 0..8u8 {
        let p = session.call(dev, index, 2, &[0, 0, page])?;
        raw.extend_from_slice(p.get(3..).unwrap_or_default());
        if parse_dpi_list(&raw).2 {
            break;
        }
    }
    let (ranges, values, _) = parse_dpi_list(&raw);
    let p = session.call(dev, index, 5, &[0])?;
    let current = u16::from_be_bytes([byte(&p, 1)?, byte(&p, 2)?]);
    let default = u16::from_be_bytes([byte(&p, 3)?, byte(&p, 4)?]);
    Ok(dpi_info(current, Some(default), ranges, values))
}

/// Reads the supported and current report rate.
pub fn read_rate<T: HidTransport>(
    session: &mut Session<T>,
    dev: u8,
    table: &[FeatureEntry],
) -> Option<Result<RateInfo, HidppError>> {
    if let Some(index) = Session::<T>::find(table, EXTENDED_REPORT_RATE) {
        return Some((|| {
            let list = session.call(dev, index, 1, &[])?;
            let mask = u16::from_be_bytes([byte(&list, 0)?, byte(&list, 1)?]);
            let supported_hz = EXTENDED_RATES_HZ
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, hz)| *hz)
                .collect();
            let current = byte(&session.call(dev, index, 2, &[])?, 0)?;
            Ok(RateInfo {
                current_hz: EXTENDED_RATES_HZ.get(usize::from(current)).copied(),
                supported_hz,
            })
        })());
    }
    let index = Session::<T>::find(table, REPORT_RATE)?;
    Some((|| {
        let mask = byte(&session.call(dev, index, 0, &[])?, 0)?;
        let supported_hz = (0..8u16)
            .rev()
            .filter(|bit| mask & (1 << bit) != 0)
            .map(|bit| 1000 / (bit + 1))
            .collect();
        let ms = byte(&session.call(dev, index, 1, &[])?, 0)?;
        Ok(RateInfo {
            current_hz: (ms != 0).then(|| 1000 / u16::from(ms)),
            supported_hz,
        })
    })())
}

/// Reads whether the onboard profile or the host is in charge.
pub fn read_profile_mode<T: HidTransport>(
    session: &mut Session<T>,
    dev: u8,
    table: &[FeatureEntry],
) -> Option<Result<ProfileMode, HidppError>> {
    let index = Session::<T>::find(table, ONBOARD_PROFILES)?;
    Some(session.call(dev, index, 2, &[]).and_then(|p| {
        Ok(match byte(&p, 0)? {
            1 => ProfileMode::Onboard,
            2 => ProfileMode::Host,
            other => ProfileMode::Other(other),
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        hex.split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect()
    }

    #[test]
    fn dpi_list_with_range() {
        // 100 ... 25600 in steps of 50.
        let (ranges, values, done) = parse_dpi_list(&bytes("00 64 E0 32 64 00 00 00"));
        assert_eq!(
            ranges,
            vec![DpiRange {
                from: 100,
                to: 25600,
                step: 50
            }]
        );
        assert!(values.is_empty() && done);
    }

    #[test]
    fn dpi_list_with_values() {
        let (ranges, values, done) = parse_dpi_list(&bytes("01 90 03 20 06 40 00 00 12 34"));
        assert!(ranges.is_empty() && done);
        assert_eq!(values, vec![400, 800, 1600]);
    }

    #[test]
    fn superlight_2_staggered_ranges() {
        // Byte stream of three pages as sent by the PRO X SUPERLIGHT 2.
        let data = bytes(
            "00 64 E0 01 00 C8 E0 02 01 F4 E0 05 03 E8 E0 0A 07 D0 E0 14 13 88 E0 32 \
             27 10 E0 64 4E 20 E0 7D 7D 00 E0 C8 AB E0 00 00"
                .replace('\\', " ")
                .as_str(),
        );
        let (ranges, values, done) = parse_dpi_list(&data);
        assert!(done && values.is_empty());
        assert_eq!(ranges.len(), 9);
        assert_eq!(
            ranges[0],
            DpiRange {
                from: 100,
                to: 200,
                step: 1
            }
        );
        assert_eq!(
            ranges[8],
            DpiRange {
                from: 32000,
                to: 44000,
                step: 200
            }
        );
    }
}
