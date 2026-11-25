//! Platform-independent drawing of tray icons into an RGBA canvas.

use crate::theme::{Palette, Rgb};

/// An 8-bit coverage mask, e.g. rendered text.
#[derive(Clone, Debug)]
pub struct Mask {
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
}

/// Renders `text` as a coverage mask that fits into `max_w` × `max_h` pixels.
pub type TextRenderer = dyn Fn(&str, u32, u32) -> Option<Mask>;

/// What a battery icon shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryIcon {
    pub percent: Option<u8>,
    pub on_power: bool,
    pub low: bool,
    pub stale: bool,
}

/// Square canvas with straight (non-premultiplied) RGBA pixels in 0..=1.
#[derive(Clone, Debug)]
pub struct Canvas {
    size: u32,
    px: Vec<[f32; 4]>,
    opacity: f32,
}

impl Canvas {
    pub fn new(size: u32) -> Self {
        Canvas {
            size,
            px: vec![[0.0; 4]; (size * size) as usize],
            opacity: 1.0,
        }
    }

    #[cfg(test)]
    pub fn size(&self) -> u32 {
        self.size
    }

    /// Alpha of one pixel (0..=1).
    #[cfg(test)]
    pub fn alpha_at(&self, x: u32, y: u32) -> f32 {
        self.px[(y * self.size + x) as usize][3] * self.opacity
    }

    /// Composites `rgb` with coverage `a` over pixel (x, y).
    fn blend(&mut self, x: u32, y: u32, rgb: Rgb, a: f32) {
        if x >= self.size || y >= self.size || a <= 0.0 {
            return;
        }
        let a = a.min(1.0);
        let dst = &mut self.px[(y * self.size + x) as usize];
        let out_a = a + dst[3] * (1.0 - a);
        for (i, &c) in rgb.iter().enumerate() {
            dst[i] = (f32::from(c) / 255.0 * a + dst[i] * dst[3] * (1.0 - a)) / out_a;
        }
        dst[3] = out_a;
    }

    /// Fills an axis-aligned rectangle with exact (anti-aliased) edge coverage.
    pub fn fill_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, rgb: Rgb, alpha: f32) {
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (ys, ye) = (y0.floor().max(0.0) as u32, y1.ceil() as u32);
        let (xs, xe) = (x0.floor().max(0.0) as u32, x1.ceil() as u32);
        for y in ys..ye.min(self.size) {
            let cy = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).max(0.0);
            for x in xs..xe.min(self.size) {
                let cx = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).max(0.0);
                self.blend(x, y, rgb, alpha * cx * cy);
            }
        }
    }

    /// Draws a coverage mask with its top-left corner at (ox, oy).
    pub fn draw_mask(&mut self, mask: &Mask, ox: u32, oy: u32, rgb: Rgb) {
        for y in 0..mask.height {
            for x in 0..mask.width {
                let a = mask.alpha[(y * mask.width + x) as usize];
                if a > 0 {
                    self.blend(ox + x, oy + y, rgb, f32::from(a) / 255.0);
                }
            }
        }
    }

    /// Fills the shape described by `inside(u, v)` (unit coordinates, 0..1)
    /// with `samples`² supersampling for smooth edges.
    pub fn fill_shape(&mut self, samples: u32, rgb: Rgb, inside: impl Fn(f32, f32) -> bool) {
        let n = self.size as f32;
        let total = (samples * samples) as f32;
        for y in 0..self.size {
            for x in 0..self.size {
                let mut hits = 0u32;
                for sy in 0..samples {
                    for sx in 0..samples {
                        let u = (x as f32 + (sx as f32 + 0.5) / samples as f32) / n;
                        let v = (y as f32 + (sy as f32 + 0.5) / samples as f32) / n;
                        if inside(u, v) {
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    self.blend(x, y, rgb, hits as f32 / total);
                }
            }
        }
    }

    /// Fades the whole image (used for stale values).
    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = opacity.clamp(0.0, 1.0);
    }

    /// Converts to 32-bit BGRA with straight alpha, as `CreateIconIndirect` expects.
    pub fn to_bgra(&self) -> Vec<u8> {
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.px
            .iter()
            .flat_map(|p| {
                [
                    to_u8(p[2]),
                    to_u8(p[1]),
                    to_u8(p[0]),
                    to_u8(p[3] * self.opacity),
                ]
            })
            .collect()
    }
}

/// Lays out a battery icon: the level as large digits on top and a thin level
/// bar at the bottom. The bar turns green while charging and red when low.
pub fn battery(size: u32, icon: &BatteryIcon, palette: &Palette, text: &TextRenderer) -> Canvas {
    let mut canvas = Canvas::new(size);
    let s = size as f32;
    let bar_h = (s / 8.0).round().max(2.0);
    let gap = (s / 16.0).floor().max(1.0);
    let text_h = (s - bar_h - gap) as u32;

    let digits_color = if icon.low {
        palette.critical
    } else {
        palette.foreground
    };
    let label = icon
        .percent
        .map_or_else(|| "?".to_owned(), |p| p.to_string());
    if let Some(mask) = text(&label, size, text_h) {
        let ox = size.saturating_sub(mask.width) / 2;
        let oy = text_h.saturating_sub(mask.height) / 2;
        canvas.draw_mask(&mask, ox, oy, digits_color);
    }

    let inset = (s / 16.0).floor();
    let (x0, x1) = (inset, s - inset);
    let (y0, y1) = (s - bar_h, s);
    canvas.fill_rect(x0, y0, x1, y1, palette.foreground, 0.3);
    if let Some(p) = icon.percent {
        let fill_color = if icon.on_power {
            palette.success
        } else if icon.low {
            palette.critical
        } else if p <= 30 {
            palette.caution
        } else {
            palette.foreground
        };
        let fill_w = (x1 - x0) * f32::from(p.min(100)) / 100.0;
        canvas.fill_rect(x0, y0, x0 + fill_w, y1, fill_color, 1.0);
    }

    if icon.stale {
        canvas.set_opacity(0.45);
    }
    canvas
}

/// The Feder logo: a feather lying diagonally.
pub fn logo(size: u32, palette: &Palette) -> Canvas {
    let mut canvas = Canvas::new(size);
    canvas.fill_shape(4, palette.foreground, feather);
    canvas
}

/// Feather shape in unit coordinates: a quill from bottom left to top right
/// with an asymmetric vane and two notches.
fn feather(x: f32, y: f32) -> bool {
    const BASE: (f32, f32) = (0.14, 0.92);
    const TIP: (f32, f32) = (0.88, 0.10);
    let (dx, dy) = (TIP.0 - BASE.0, TIP.1 - BASE.1);
    let len = dx.hypot(dy);
    let (ux, uy) = (dx / len, dy / len);
    let (px, py) = (x - BASE.0, y - BASE.1);
    let t = (px * ux + py * uy) / len;
    let s = (px * -uy + py * ux) / len;
    if !(0.0..=1.0).contains(&t) {
        return false;
    }
    if s.abs() < 0.03 && t < 0.97 {
        return true;
    }
    const VANE_START: f32 = 0.2;
    if t < VANE_START {
        return false;
    }
    let k = (t - VANE_START) / (1.0 - VANE_START);
    let profile = (std::f32::consts::PI * k.powf(0.7)).sin();
    let half_width = if s > 0.0 { 0.21 } else { 0.15 } * profile;
    if s.abs() > half_width {
        return false;
    }
    let notch_a = s > 0.04 && ((t + 0.8 * s) - 0.58).abs() < 0.035;
    let notch_b = s < -0.04 && ((t - 0.8 * s) - 0.42).abs() < 0.03;
    !(notch_a || notch_b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    /// Stand-in for GDI: a solid block of the requested size.
    fn block_text(_: &str, max_w: u32, max_h: u32) -> Option<Mask> {
        let (w, h) = (max_w / 2, max_h / 2);
        Some(Mask {
            width: w,
            height: h,
            alpha: vec![255; (w * h) as usize],
        })
    }

    fn icon(percent: u8) -> BatteryIcon {
        BatteryIcon {
            percent: Some(percent),
            on_power: false,
            low: false,
            stale: false,
        }
    }

    fn bar_row(c: &Canvas) -> Vec<f32> {
        let y = c.size() - 1;
        (0..c.size()).map(|x| c.alpha_at(x, y)).collect()
    }

    #[test]
    fn bar_fill_follows_level() {
        let palette = Theme::Dark.palette();
        let empty = battery(16, &icon(0), &palette, &block_text);
        let full = battery(16, &icon(100), &palette, &block_text);
        let half = battery(16, &icon(50), &palette, &block_text);
        let sum = |c: &Canvas| bar_row(c).iter().sum::<f32>();
        assert!(sum(&full) > sum(&half));
        assert!(sum(&half) > sum(&empty));
        // Full bar is opaque from inset to inset.
        assert!((full.alpha_at(8, 15) - 1.0).abs() < 1e-3);
        // Empty bar shows only the faint track.
        assert!((empty.alpha_at(8, 15) - 0.3).abs() < 1e-3);
    }

    #[test]
    fn text_is_centered_above_the_bar() {
        let c = battery(32, &icon(87), &Theme::Light.palette(), &block_text);
        // Bar is 4 px, gap 2 px → text area 26 px; block is 16×13 → x 8..24, y 6..19.
        assert_eq!(c.alpha_at(8, 6), 1.0);
        assert_eq!(c.alpha_at(7, 6), 0.0);
        assert_eq!(c.alpha_at(8, 5), 0.0);
    }

    #[test]
    fn stale_icons_are_faded() {
        let mut i = icon(100);
        i.stale = true;
        let c = battery(16, &i, &Theme::Dark.palette(), &block_text);
        assert!(c.alpha_at(8, 15) < 0.5);
    }

    #[test]
    fn logo_is_visible_and_has_transparent_corners() {
        let c = logo(16, &Theme::Dark.palette());
        let covered = (0..16)
            .flat_map(|y| (0..16).map(move |x| (x, y)))
            .filter(|&(x, y)| c.alpha_at(x, y) > 0.5)
            .count();
        assert!(covered > 20, "only {covered} pixels covered");
        assert_eq!(c.alpha_at(0, 0), 0.0);
        assert_eq!(c.alpha_at(15, 15), 0.0);
    }
}
