//! Renders all icon variants into one PNG for visual review.
//!
//! `FEDER_PREVIEW=out.png cargo test -p feder-tray -- --ignored icon_preview`

use super::render::{self, BatteryIcon, Canvas};
use super::text::render_text;
use crate::theme::Theme;

const SIZES: [u32; 4] = [16, 20, 24, 32];
const CELL: u32 = 40;
const SCALE: u32 = 4;

fn cases() -> Vec<Option<BatteryIcon>> {
    let b = |percent, on_power, low, stale| {
        Some(BatteryIcon {
            percent,
            on_power,
            low,
            stale,
        })
    };
    vec![
        b(Some(87), false, false, false),
        b(Some(100), true, false, false),
        b(Some(45), true, false, false),
        b(Some(23), false, false, false),
        b(Some(9), false, true, false),
        b(Some(60), false, false, true),
        b(None, false, false, false),
        None, // logo
    ]
}

#[test]
#[ignore = "writes a PNG for manual review"]
fn icon_preview() {
    let path = std::env::var("FEDER_PREVIEW").unwrap_or_else(|_| "icon-preview.png".into());
    let cases = cases();
    let themes = [
        (Theme::Dark, [0x20, 0x20, 0x20]),
        (Theme::Light, [0xEE, 0xEE, 0xEE]),
    ];
    let width = CELL * cases.len() as u32;
    let height = CELL * (SIZES.len() * themes.len()) as u32;
    let mut img = vec![0u8; (width * height * 3) as usize];

    for (t, (theme, bg)) in themes.iter().enumerate() {
        let palette = theme.palette();
        for (r, &size) in SIZES.iter().enumerate() {
            let row = t * SIZES.len() + r;
            for (c, case) in cases.iter().enumerate() {
                let canvas: Canvas = match case {
                    Some(icon) => render::battery(size, icon, &palette, &render_text),
                    None => render::logo(size, &palette),
                };
                let bgra = canvas.to_bgra();
                let (ox, oy) = (
                    c as u32 * CELL + (CELL - size) / 2,
                    row as u32 * CELL + (CELL - size) / 2,
                );
                for y in 0..CELL {
                    for x in 0..CELL {
                        let i =
                            ((row as u32 * CELL + y) * width + c as u32 * CELL + x) as usize * 3;
                        img[i..i + 3].copy_from_slice(bg);
                    }
                }
                for y in 0..size {
                    for x in 0..size {
                        let s = ((y * size + x) * 4) as usize;
                        let a = f32::from(bgra[s + 3]) / 255.0;
                        let i = ((oy + y) * width + ox + x) as usize * 3;
                        for (k, src) in [bgra[s + 2], bgra[s + 1], bgra[s]].into_iter().enumerate()
                        {
                            img[i + k] = (f32::from(src) * a + f32::from(img[i + k]) * (1.0 - a))
                                .round() as u8;
                        }
                    }
                }
            }
        }
    }

    let (sw, sh) = (width * SCALE, height * SCALE);
    let mut scaled = vec![0u8; (sw * sh * 3) as usize];
    for y in 0..sh {
        for x in 0..sw {
            let src = (((y / SCALE) * width + x / SCALE) * 3) as usize;
            let dst = ((y * sw + x) * 3) as usize;
            scaled[dst..dst + 3].copy_from_slice(&img[src..src + 3]);
        }
    }
    std::fs::write(&path, png_rgb(sw, sh, &scaled)).unwrap();
    println!("wrote {path}");
}

/// Minimal PNG encoder (RGB, uncompressed deflate blocks).
fn png_rgb(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(rgb.len() + height as usize);
    for row in rgb.chunks((width * 3) as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    for (kind, data) in [
        (b"IHDR", &ihdr[..]),
        (b"IDAT", &zlib[..]),
        (b"IEND", &[][..]),
    ] {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
