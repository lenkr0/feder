//! Renders digits through GDI and returns the anti-aliased coverage as a
//! [`Mask`]. The font is Inter, the typeface of the configuration window:
//! an 8 KB subset with just the digits (tabular) and "?", loaded privately
//! for this process. The font size is chosen so that the inked pixels fill
//! the available box as much as possible.

use std::ffi::c_void;
use std::ptr;
use std::sync::OnceLock;

use feder_win::to_wide;
use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, AddFontMemResourceEx, BI_RGB, BITMAPINFO, BITMAPINFOHEADER,
    CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET,
    DEFAULT_PITCH, DIB_RGB_COLORS, DeleteDC, DeleteObject, FF_DONTCARE, FW_BOLD, FW_NORMAL,
    GdiFlush, OUT_TT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
};

use super::render::Mask;

/// Family name of the digit subset (renamed from Inter, so an installed
/// Inter never gets in the way).
const FACE: &str = "Feder Digits";
/// Inter Bold, digits and "?" only; see THIRD_PARTY.md.
static DIGITS: &[u8] = include_bytes!("../../assets/FederDigits-Bold.ttf");
/// If the subset cannot be loaded.
const FALLBACK: &str = "Segoe UI";
const MARGIN: i32 = 4;

/// The face and weight to draw with, loading the subset on first use.
fn face() -> (&'static str, i32) {
    static LOADED: OnceLock<bool> = OnceLock::new();
    let loaded = *LOADED.get_or_init(|| {
        let mut count = 0u32;
        // SAFETY: `DIGITS` is a valid font file; Windows copies the data and
        // keeps the font private to this process until it exits.
        let handle = unsafe {
            AddFontMemResourceEx(
                DIGITS.as_ptr().cast::<c_void>(),
                DIGITS.len() as u32,
                ptr::null(),
                // Windows writes the number of fonts here.
                (&raw mut count).cast_const(),
            )
        };
        !handle.is_null() && count > 0
    });
    if loaded {
        (FACE, FW_NORMAL as i32)
    } else {
        (FALLBACK, FW_BOLD as i32)
    }
}

/// Renders `text` within `max_w` × `max_h`.
///
/// The font size is fitted to a reference ("88" for one or two characters),
/// so "9" and "87" share the same digit height and the icons don't jump in
/// size when the level drops below 10. Three characters ("100") use a
/// horizontally condensed font.
pub fn render_text(text: &str, max_w: u32, max_h: u32) -> Option<Mask> {
    if text.is_empty() || max_w == 0 || max_h == 0 {
        return None;
    }
    let dim = (max_w.max(max_h) * 2) as i32 + 2 * MARGIN;
    let surface = Surface::new(dim)?;
    let condensed = text.chars().count() >= 3;
    let reference = if condensed { text } else { "88" };
    let width_for = |px: i32| if condensed { px * 37 / 100 } else { 0 };

    let px = (6..=(max_h as i32 * 2)).rev().find(|&px| {
        surface.render(reference, px, width_for(px));
        surface
            .ink_bounds()
            .is_some_and(|(x0, y0, x1, y1)| (x1 - x0) as u32 <= max_w && (y1 - y0) as u32 <= max_h)
    })?;

    surface.render(text, px, width_for(px));
    let (x0, y0, x1, y1) = surface.ink_bounds()?;
    let (w, h) = (((x1 - x0) as u32).min(max_w), ((y1 - y0) as u32).min(max_h));
    Some(surface.mask(x0, y0, w, h))
}

/// A memory DC with a 32-bit top-down DIB selected into it.
struct Surface {
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
    bitmap: windows_sys::Win32::Graphics::Gdi::HBITMAP,
    previous: windows_sys::Win32::Graphics::Gdi::HGDIOBJ,
    bits: *mut u32,
    dim: i32,
}

impl Surface {
    fn new(dim: i32) -> Option<Self> {
        // SAFETY: a null HDC creates a memory DC compatible with the screen.
        let dc = unsafe { CreateCompatibleDC(ptr::null_mut()) };
        if dc.is_null() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dim,
                biHeight: -dim, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [Default::default()],
        };
        let mut bits: *mut c_void = ptr::null_mut();
        // SAFETY: `info` describes a valid 32-bit DIB; `bits` receives its memory.
        let bitmap =
            unsafe { CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0) };
        if bitmap.is_null() || bits.is_null() {
            // SAFETY: `dc` was created above.
            unsafe { DeleteDC(dc) };
            return None;
        }
        // SAFETY: `dc` and `bitmap` are valid; the previous object is restored in Drop.
        let previous = unsafe { SelectObject(dc, bitmap) };
        // SAFETY: `dc` is valid.
        unsafe {
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00FF_FFFF);
        }
        Some(Surface {
            dc,
            bitmap,
            previous,
            bits: bits.cast::<u32>(),
            dim,
        })
    }

    fn pixels(&self) -> &[u32] {
        // SAFETY: the DIB holds `dim * dim` 32-bit pixels and lives as long as `self`.
        unsafe { std::slice::from_raw_parts(self.bits, (self.dim * self.dim) as usize) }
    }

    /// Clears the surface and draws white text with an em height of `px` pixels.
    fn render(&self, text: &str, px: i32, width: i32) {
        // SAFETY: see `pixels`; no other reference to the buffer exists right now.
        let pixels =
            unsafe { std::slice::from_raw_parts_mut(self.bits, (self.dim * self.dim) as usize) };
        pixels.fill(0);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let len = i32::try_from(wide.len()).unwrap_or(0);
        let (name, weight) = face();
        let face = to_wide(name);
        // SAFETY: plain font creation; the font is deselected and deleted below.
        unsafe {
            let font = CreateFontW(
                -px,
                width,
                0,
                0,
                weight,
                0,
                0,
                0,
                u32::from(DEFAULT_CHARSET),
                u32::from(OUT_TT_PRECIS),
                u32::from(CLIP_DEFAULT_PRECIS),
                u32::from(ANTIALIASED_QUALITY),
                u32::from(DEFAULT_PITCH | FF_DONTCARE),
                face.as_ptr(),
            );
            if font.is_null() {
                return;
            }
            let old = SelectObject(self.dc, font);
            TextOutW(self.dc, MARGIN, MARGIN, wide.as_ptr(), len);
            GdiFlush();
            SelectObject(self.dc, old);
            DeleteObject(font);
        }
    }

    /// Bounding box (x0, y0, x1, y1) of all inked pixels.
    fn ink_bounds(&self) -> Option<(i32, i32, i32, i32)> {
        let px = self.pixels();
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for y in 0..self.dim {
            for x in 0..self.dim {
                if px[(y * self.dim + x) as usize] & 0xFF != 0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
        }
        (x0 < x1).then_some((x0, y0, x1, y1))
    }

    /// Copies the coverage of a region. GDI renders white text in grayscale,
    /// so any color channel equals the coverage.
    fn mask(&self, x0: i32, y0: i32, w: u32, h: u32) -> Mask {
        let px = self.pixels();
        let mut alpha = Vec::with_capacity((w * h) as usize);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                alpha.push((px[((y0 + y) * self.dim + x0 + x) as usize] & 0xFF) as u8);
            }
        }
        Mask {
            width: w,
            height: h,
            alpha,
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: restores the original bitmap and frees what `new` created.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_fit_into_small_icons() {
        for (text, size) in [("87", 16), ("100", 16), ("5", 16), ("100", 32)] {
            let text_h = size - 3;
            let mask = render_text(text, size, text_h).expect(text);
            assert!(mask.width <= size && mask.height <= text_h, "{text}@{size}");
            // The digits should use a good part of the height.
            assert!(mask.height * 2 >= text_h, "{text}@{size} too small");
        }
    }
}
