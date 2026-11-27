//! Onboard profiles (feature 0x8100): the profile the mouse uses without
//! host software, stored in flash.
//!
//! Feder changes only the DPI stages, the default stage and the report rate
//! of the **active** profile, and leaves every other byte of the sector as
//! it is. It never writes the profile directory (sector 0) or ROM sectors
//! (0x0100 and up); [`crate::HidppPolicy`] refuses such writes as well.
//!
//! Layouts, CRC and the write sequence follow
//! `docs/research/logitech-onboard-profiles.md` (primary source libratbag,
//! MIT; facts only, no code taken over).

use feder_core::transport::HidTransport;

use crate::session::byte;
use crate::{HidppError, LONG, LONG_LEN, SHORT, SHORT_LEN, Session};

/// The profile directory.
pub const DIRECTORY: u16 = 0x0000;
/// First ROM sector (factory profiles, read-only).
pub const ROM_FIRST: u16 = 0x0100;
/// Bytes per memory read or write packet.
const CHUNK: usize = 16;
/// Report rates of the extended layout (and feature 0x8061), by index.
const EXTENDED_RATES_HZ: [u16; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];
/// Number of DPI stages in a profile.
pub const STAGES: usize = 5;

/// Reply of 0x8100 function 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnboardInfo {
    pub memory_model: u8,
    /// Profile format: 1-5 base layout, 6-7 extended layout.
    pub format: u8,
    pub macro_format: u8,
    pub profiles: u8,
    pub rom_profiles: u8,
    pub buttons: u8,
    pub sectors: u8,
    pub sector_size: u16,
}

impl OnboardInfo {
    pub fn parse(p: &[u8]) -> Result<Self, HidppError> {
        Ok(OnboardInfo {
            memory_model: byte(p, 0)?,
            format: byte(p, 1)?,
            macro_format: byte(p, 2)?,
            profiles: byte(p, 3)?,
            rom_profiles: byte(p, 4)?,
            buttons: byte(p, 5)?,
            sectors: byte(p, 6)?,
            sector_size: u16::from_be_bytes([byte(p, 7)?, byte(p, 8)?]),
        })
    }

    /// The profile layout, if Feder knows this format.
    pub fn layout(&self) -> Option<Layout> {
        Layout::for_format(self.format)
    }

    /// `true` if `sector` is a user profile (writable flash, not the directory).
    pub fn is_user_profile(&self, sector: u16) -> bool {
        (1..=u16::from(self.profiles)).contains(&sector)
    }
}

/// CRC-16/CCITT-FALSE (polynomial 0x1021, init 0xFFFF, no reflection, no
/// final XOR), as used for every flash sector.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// `true` if the last two bytes of `sector` hold the CRC of the rest (big-endian).
pub fn crc_ok(sector: &[u8]) -> bool {
    let n = sector.len();
    n >= 3 && crc16(&sector[..n - 2]) == u16::from_be_bytes([sector[n - 2], sector[n - 1]])
}

/// Writes the CRC into the last two bytes of `sector`.
pub fn set_crc(sector: &mut [u8]) {
    let n = sector.len();
    let crc = crc16(&sector[..n - 2]).to_be_bytes();
    sector[n - 2..].copy_from_slice(&crc);
}

/// Reads 0x8100 function 0.
pub fn read_info<T: HidTransport>(
    session: &mut Session<T>,
    dev: u8,
    index: u8,
) -> Result<OnboardInfo, HidppError> {
    OnboardInfo::parse(&session.call(dev, index, 0, &[])?)
}

/// The sector of the active profile (`0x0001`... user, `0x0101`... ROM).
pub fn current_profile<T: HidTransport>(
    session: &mut Session<T>,
    dev: u8,
    index: u8,
) -> Result<u16, HidppError> {
    let p = session.call(dev, index, 4, &[])?;
    Ok(u16::from_be_bytes([byte(&p, 0)?, byte(&p, 1)?]))
}

/// Reads a whole sector in 16-byte packets. The last packet is read at
/// `size - 16` because reads past the sector end fail.
pub fn read_sector<T: HidTransport>(
    session: &mut Session<T>,
    dev: u8,
    index: u8,
    sector: u16,
    size: u16,
) -> Result<Vec<u8>, HidppError> {
    let size = usize::from(size);
    if size < CHUNK {
        return Err(HidppError::Transport(feder_core::Error::Protocol(format!(
            "sector size {size} is smaller than one read"
        ))));
    }
    let mut data = vec![0u8; size];
    let mut offset = 0;
    while offset < size {
        let at = offset.min(size - CHUNK);
        let [s0, s1] = sector.to_be_bytes();
        let [o0, o1] = (at as u16).to_be_bytes();
        let p = session.call(dev, index, 5, &[s0, s1, o0, o1])?;
        if p.len() < CHUNK {
            return Err(HidppError::Transport(feder_core::Error::Protocol(
                "short memory read".into(),
            )));
        }
        data[at..at + CHUNK].copy_from_slice(&p[..CHUNK]);
        offset = at + CHUNK;
    }
    Ok(data)
}

/// The two profile layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Formats 1-5 (PRO X SUPERLIGHT): rate as interval in ms at 0, default
    /// stage at 1, shift stage at 2, five u16 LE stages at 3.
    Base,
    /// Formats 6-7 (PRO X SUPERLIGHT 2): two report-rate indices at 0 and 1,
    /// default stage at 2, shift stage at 3, five 5-byte stages (X LE,
    /// Y LE, lift-off) at 4. On our SUPERLIGHT 2 (format 7) byte 0 is not
    /// the wireless rate (tested 2026-11-27), so Feder uses byte 1.
    Extended,
}

impl Layout {
    pub fn for_format(format: u8) -> Option<Layout> {
        match format {
            1..=5 => Some(Layout::Base),
            6 | 7 => Some(Layout::Extended),
            _ => None,
        }
    }

    /// Byte with the (wireless) report rate.
    fn rate_at(self) -> usize {
        match self {
            Layout::Base => 0,
            Layout::Extended => 1,
        }
    }

    fn default_at(self) -> usize {
        match self {
            Layout::Base => 1,
            Layout::Extended => 2,
        }
    }

    fn shift_at(self) -> usize {
        self.default_at() + 1
    }

    fn stage_at(self, k: usize) -> usize {
        match self {
            Layout::Base => 3 + 2 * k,
            Layout::Extended => 4 + 5 * k,
        }
    }

    /// Bytes of one stage record.
    fn stage_len(self) -> usize {
        match self {
            Layout::Base => 2,
            Layout::Extended => 5,
        }
    }

    /// Smallest sector that holds the fields Feder reads.
    fn min_len(self) -> usize {
        self.stage_at(STAGES) + 2
    }
}

/// The values Feder changes in a profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileValues {
    /// Used stages, in order (X = Y).
    pub dpi_stages: Vec<u16>,
    /// Stage used when the profile is loaded (0-based).
    pub default_stage: usize,
    /// Report rate (wireless rate for the extended layout).
    pub rate_hz: u16,
}

fn u16_le(s: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([s[at], s[at + 1]])
}

/// Reads DPI stages, default stage and report rate from a profile sector.
/// Fails for anything Feder would not write back safely (gaps between
/// stages, unknown rate codes, out-of-range indices).
pub fn decode(layout: Layout, sector: &[u8]) -> Result<ProfileValues, String> {
    if sector.len() < layout.min_len() {
        return Err(format!("sector too short ({} bytes)", sector.len()));
    }
    let mut stages = Vec::new();
    let mut ended = false;
    for k in 0..STAGES {
        let x = u16_le(sector, layout.stage_at(k));
        match (x, ended) {
            (0, _) => ended = true,
            (_, false) => stages.push(x),
            (_, true) => return Err(format!("stage {} follows an unused stage", k + 1)),
        }
    }
    if stages.is_empty() {
        return Err("no DPI stage in use".into());
    }
    let default_stage = usize::from(sector[layout.default_at()]);
    if default_stage >= stages.len() {
        return Err(format!(
            "default stage {} of {} stages",
            default_stage + 1,
            stages.len()
        ));
    }
    let code = sector[layout.rate_at()];
    let rate_hz = match layout {
        Layout::Base => match code {
            ms @ 1..=8 if 1000 % u16::from(ms) == 0 => 1000 / u16::from(ms),
            other => return Err(format!("unknown report interval {other} ms")),
        },
        Layout::Extended => *EXTENDED_RATES_HZ
            .get(usize::from(code))
            .ok_or_else(|| format!("unknown report-rate index {code}"))?,
    };
    Ok(ProfileValues {
        dpi_stages: stages,
        default_stage,
        rate_hz,
    })
}

/// Returns a copy of `sector` with new DPI stages, default stage and report
/// rate and a fresh CRC. All other bytes stay as they are; unchanged stages
/// keep their record bytes (Y value, lift-off distance).
pub fn encode(layout: Layout, sector: &[u8], values: &ProfileValues) -> Result<Vec<u8>, String> {
    let old = decode(layout, sector)?;
    let count = values.dpi_stages.len();
    if count == 0 || count > STAGES {
        return Err(format!(
            "{count} DPI stages, the profile holds 1 to {STAGES}"
        ));
    }
    if values.default_stage >= count {
        return Err("default stage out of range".into());
    }
    if values.dpi_stages.contains(&0) {
        return Err("0 DPI is not a stage".into());
    }
    let mut out = sector.to_vec();
    out[layout.rate_at()] = match layout {
        Layout::Base => {
            let hz = values.rate_hz;
            if hz == 0 || 1000 % hz != 0 || 1000 / hz > 8 {
                return Err(format!("{hz} Hz is not a report interval"));
            }
            (1000 / hz) as u8
        }
        Layout::Extended => EXTENDED_RATES_HZ
            .iter()
            .position(|&r| r == values.rate_hz)
            .ok_or_else(|| format!("{} Hz is not a report rate", values.rate_hz))?
            as u8,
    };
    out[layout.default_at()] = values.default_stage as u8;
    if usize::from(out[layout.shift_at()]) >= count {
        out[layout.shift_at()] = values.default_stage as u8;
    }
    // Lift-off distance for new stages: that of the first stage.
    let lod = match layout {
        Layout::Extended => sector[layout.stage_at(0) + 4],
        Layout::Base => 0,
    };
    for k in 0..STAGES {
        let at = layout.stage_at(k);
        let record = &mut out[at..at + layout.stage_len()];
        match values.dpi_stages.get(k) {
            Some(&v) if old.dpi_stages.get(k) == Some(&v) => {}
            Some(&v) => {
                let [lo, hi] = v.to_le_bytes();
                match layout {
                    Layout::Base => record.copy_from_slice(&[lo, hi]),
                    Layout::Extended => {
                        let keep = if k < old.dpi_stages.len() {
                            record[4]
                        } else {
                            lod
                        };
                        record.copy_from_slice(&[lo, hi, lo, hi, keep]);
                    }
                }
            }
            None => record.fill(0),
        }
    }
    set_crc(&mut out);
    Ok(out)
}

/// A HID++ 2.0 request report as [`Session::call_report`] sends it: short
/// for up to 3 parameter bytes, long otherwise.
pub fn request(dev: u8, index: u8, function: u8, swid: u8, params: &[u8]) -> Vec<u8> {
    let b3 = (function << 4) | (swid & 0x0F);
    let mut r = if params.len() <= 3 {
        let mut r = vec![0; SHORT_LEN];
        r[0] = SHORT;
        r
    } else {
        let mut r = vec![0; LONG_LEN];
        r[0] = LONG;
        r
    };
    r[1..4].copy_from_slice(&[dev, index, b3]);
    r[4..4 + params.len()].copy_from_slice(params);
    r
}

/// The reports that write `image` to `sector` and make the mouse load it:
/// write start (fn 6), the data packets (fn 7), write end (fn 8, the mouse
/// checks the CRC) and re-selecting the profile (fn 3).
pub fn write_reports(
    dev: u8,
    index: u8,
    swid: u8,
    sector: u16,
    image: &[u8],
) -> Vec<(String, Vec<u8>)> {
    let [s0, s1] = sector.to_be_bytes();
    let [n0, n1] = (image.len() as u16).to_be_bytes();
    let mut steps = vec![(
        format!(
            "start writing {} bytes to sector {sector:#06X} (0x8100 fn 6)",
            image.len()
        ),
        request(dev, index, 6, swid, &[s0, s1, 0, 0, n0, n1]),
    )];
    let packets = image.len().div_ceil(CHUNK);
    for (i, chunk) in image.chunks(CHUNK).enumerate() {
        let mut data = [0u8; CHUNK];
        data[..chunk.len()].copy_from_slice(chunk);
        steps.push((
            format!("data {}/{packets} (0x8100 fn 7)", i + 1),
            request(dev, index, 7, swid, &data),
        ));
    }
    steps.push((
        "end writing; the mouse checks the CRC (0x8100 fn 8)".into(),
        request(dev, index, 8, swid, &[]),
    ));
    steps.push((
        format!("load profile {sector:#06X} again (0x8100 fn 3)"),
        request(dev, index, 3, swid, &[s0, s1]),
    ));
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_vectors() {
        assert_eq!(crc16(b"123456789"), 0x29B1);
        assert_eq!(crc16(&[0xFF; 253]), 0xB92A);
    }

    /// A base-layout profile: 800 and 1600 DPI, default stage 1, 1000 Hz.
    fn base_sector() -> Vec<u8> {
        let mut s = vec![0xFF; 255];
        s[0] = 1;
        s[1] = 0;
        s[2] = 0;
        s[3..13].copy_from_slice(&[0x20, 0x03, 0x40, 0x06, 0, 0, 0, 0, 0, 0]);
        set_crc(&mut s);
        s
    }

    /// An extended-layout profile: 800, 1200 DPI (LOD 2), default 0, 1000 Hz.
    fn extended_sector() -> Vec<u8> {
        let mut s = vec![0xFF; 255];
        s[0..4].copy_from_slice(&[3, 3, 0, 0]);
        s[4..29].copy_from_slice(&[
            0x20, 0x03, 0x20, 0x03, 2, 0xB0, 0x04, 0xB0, 0x04, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0,
        ]);
        set_crc(&mut s);
        s
    }

    #[test]
    fn base_round_trip() {
        let s = base_sector();
        assert!(crc_ok(&s));
        let v = decode(Layout::Base, &s).unwrap();
        assert_eq!(v.dpi_stages, [800, 1600]);
        assert_eq!((v.default_stage, v.rate_hz), (0, 1000));

        let new = ProfileValues {
            dpi_stages: vec![400, 800, 3200],
            default_stage: 2,
            rate_hz: 500,
        };
        let out = encode(Layout::Base, &s, &new).unwrap();
        assert!(crc_ok(&out));
        assert_eq!(decode(Layout::Base, &out).unwrap(), new);
        // Only rate, default stage, stages and CRC changed.
        for (i, (a, b)) in s.iter().zip(&out).enumerate() {
            if a != b {
                assert!(matches!(i, 0 | 1 | 3..=8 | 253 | 254), "byte {i} changed");
            }
        }
    }

    #[test]
    fn extended_keeps_y_and_lift_off() {
        let s = extended_sector();
        let v = decode(Layout::Extended, &s).unwrap();
        assert_eq!(v.dpi_stages, [800, 1200]);
        let new = ProfileValues {
            dpi_stages: vec![800, 1600, 3200],
            default_stage: 1,
            rate_hz: 2000,
        };
        let out = encode(Layout::Extended, &s, &new).unwrap();
        assert!(crc_ok(&out));
        assert_eq!(decode(Layout::Extended, &out).unwrap(), new);
        assert_eq!(out[1], 4, "2000 Hz is index 4, in byte 1");
        assert_eq!(out[0], 3, "byte 0 untouched");
        assert_eq!(&out[4..9], &s[4..9], "unchanged stage kept");
        assert_eq!(&out[9..14], &[0x40, 0x06, 0x40, 0x06, 2]);
        assert_eq!(
            &out[14..19],
            &[0x80, 0x0C, 0x80, 0x0C, 2],
            "new stage gets LOD of stage 1"
        );
        // Removing stages zeroes their records.
        let fewer = ProfileValues {
            dpi_stages: vec![800],
            default_stage: 0,
            rate_hz: 1000,
        };
        let out = encode(Layout::Extended, &s, &fewer).unwrap();
        assert_eq!(&out[9..14], &[0; 5]);
    }

    #[test]
    fn refuses_what_it_does_not_understand() {
        let mut gap = base_sector();
        gap[5..7].copy_from_slice(&[0, 0]);
        gap[7..9].copy_from_slice(&[0x40, 0x06]);
        assert!(decode(Layout::Base, &gap).is_err());
        let s = base_sector();
        let bad_rate = ProfileValues {
            dpi_stages: vec![800],
            default_stage: 0,
            rate_hz: 300,
        };
        assert!(encode(Layout::Base, &s, &bad_rate).is_err());
        assert_eq!(Layout::for_format(9), None);
    }

    #[test]
    fn write_sequence() {
        let image = base_sector();
        let steps = write_reports(0x01, 0x08, 0x0C, 0x0001, &image);
        assert_eq!(steps.len(), 1 + 16 + 1 + 1);
        assert_eq!(
            &steps[0].1[..10],
            &[LONG, 0x01, 0x08, 0x6C, 0x00, 0x01, 0, 0, 0x00, 0xFF]
        );
        assert_eq!(
            &steps[1].1[..6],
            &[LONG, 0x01, 0x08, 0x7C, image[0], image[1]]
        );
        let last = &steps[16].1;
        assert_eq!(&last[4..19], &image[240..255]);
        assert_eq!(last[19], 0, "last packet padded");
        assert_eq!(steps[17].1, vec![SHORT, 0x01, 0x08, 0x8C, 0, 0, 0]);
        assert_eq!(steps[18].1, vec![SHORT, 0x01, 0x08, 0x3C, 0x00, 0x01, 0]);
    }
}
