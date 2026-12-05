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

    /// Fills the part of the pill (rectangle with fully rounded ends) from
    /// `x0` to `x1` that lies left of `clip`, with 4×4 supersampling.
    #[allow(clippy::too_many_arguments)]
    pub fn fill_pill(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        clip: f32,
        rgb: Rgb,
        alpha: f32,
    ) {
        if x1 <= x0 || y1 <= y0 || clip <= x0 {
            return;
        }
        let r = (y1 - y0) / 2.0;
        let cy = y0 + r;
        let inside = |px: f32, py: f32| {
            if px < x0 || px > x1.min(clip) || py < y0 || py > y1 {
                return false;
            }
            let cx = px.clamp(x0 + r, (x1 - r).max(x0 + r));
            (px - cx).powi(2) + (py - cy).powi(2) <= r * r
        };
        const N: u32 = 4;
        let (ys, ye) = (
            y0.floor().max(0.0) as u32,
            (y1.ceil() as u32).min(self.size),
        );
        let (xs, xe) = (
            x0.floor().max(0.0) as u32,
            (x1.min(clip).ceil() as u32).min(self.size),
        );
        for y in ys..ye {
            for x in xs..xe {
                let mut hits = 0;
                for sy in 0..N {
                    for sx in 0..N {
                        let px = x as f32 + (sx as f32 + 0.5) / N as f32;
                        let py = y as f32 + (sy as f32 + 0.5) / N as f32;
                        if inside(px, py) {
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    self.blend(x, y, rgb, alpha * hits as f32 / (N * N) as f32);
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

/// Lays out a battery icon in the look of the configuration window: the
/// level as large digits (Inter) on top and a rounded level bar at the
/// bottom. The bar turns green while charging, amber at 30 % and red when
/// low.
pub fn battery(size: u32, icon: &BatteryIcon, palette: &Palette, text: &TextRenderer) -> Canvas {
    let mut canvas = Canvas::new(size);
    let s = size as f32;
    let bar_h = (s / 7.0).round().max(2.0);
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
    canvas.fill_pill(x0, y0, x1, y1, x1, palette.foreground, TRACK_ALPHA);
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
        // A low level still shows as a dot of colour.
        let fill_w =
            ((x1 - x0) * f32::from(p.min(100)) / 100.0).max(if p > 0 { bar_h } else { 0.0 });
        canvas.fill_pill(x0, y0, x1, y1, x0 + fill_w, fill_color, 1.0);
    }

    if icon.stale {
        canvas.set_opacity(0.45);
    }
    canvas
}

/// Opacity of the empty part of the level bar (like the window's muted track).
const TRACK_ALPHA: f32 = 0.25;

/// The Feder logo: the feather of the configuration window.
pub fn logo(size: u32, palette: &Palette) -> Canvas {
    let mut canvas = Canvas::new(size);
    // The feather spans about 3..22 × 2.6..21.5 of its 24-unit view box.
    canvas.fill_shape(4, palette.foreground, |u, v| {
        even_odd(FEATHER, 12.5 + (u - 0.5) * 21.0, 12.05 + (v - 0.5) * 21.0)
    });
    canvas
}

/// The feather from `crates/feder-config/ui/feather.svg`, flattened into
/// polygons (view box 0..24); the second one is the slit along the quill.
const FEATHER: &[&[(f32, f32)]] = &[
    &[
        (20.60, 2.60),
        (19.76, 2.66),
        (18.93, 2.76),
        (18.12, 2.90),
        (17.33, 3.08),
        (16.56, 3.29),
        (15.81, 3.55),
        (15.08, 3.84),
        (14.37, 4.17),
        (13.69, 4.54),
        (13.03, 4.94),
        (12.40, 5.37),
        (11.80, 5.84),
        (11.23, 6.34),
        (10.68, 6.87),
        (10.17, 7.43),
        (9.70, 8.03),
        (9.25, 8.65),
        (8.84, 9.31),
        (8.47, 9.99),
        (8.14, 10.70),
        (7.84, 11.44),
        (7.59, 12.20),
        (7.37, 12.99),
        (7.20, 13.80),
        (6.70, 16.60),
        (3.20, 20.10),
        (3.08, 20.28),
        (3.01, 20.48),
        (2.99, 20.69),
        (3.02, 20.90),
        (3.10, 21.10),
        (3.23, 21.27),
        (3.40, 21.40),
        (3.60, 21.48),
        (3.81, 21.51),
        (4.02, 21.49),
        (4.22, 21.42),
        (4.40, 21.30),
        (7.90, 17.80),
        (10.70, 17.30),
        (11.51, 17.13),
        (12.30, 16.91),
        (13.06, 16.66),
        (13.80, 16.36),
        (14.51, 16.03),
        (15.19, 15.66),
        (15.85, 15.25),
        (16.47, 14.80),
        (17.07, 14.33),
        (17.63, 13.82),
        (18.16, 13.27),
        (18.66, 12.70),
        (19.13, 12.10),
        (19.56, 11.47),
        (19.96, 10.81),
        (20.33, 10.13),
        (20.66, 9.42),
        (20.95, 8.69),
        (21.21, 7.94),
        (21.42, 7.17),
        (21.60, 6.38),
        (21.74, 5.57),
        (21.84, 4.74),
        (21.90, 3.90),
        (21.90, 3.73),
        (21.88, 3.55),
        (21.83, 3.39),
        (21.76, 3.23),
        (21.67, 3.08),
        (21.55, 2.95),
        (21.42, 2.83),
        (21.27, 2.74),
        (21.11, 2.67),
        (20.95, 2.62),
        (20.77, 2.60),
        (20.60, 2.60),
    ],
    &[(8.40, 16.20), (17.10, 7.50), (17.60, 8.00), (8.90, 16.70)],
];

/// Even-odd point-in-polygon test over all `polygons`.
fn even_odd(polygons: &[&[(f32, f32)]], x: f32, y: f32) -> bool {
    let mut inside = false;
    for poly in polygons {
        let mut j = poly.len() - 1;
        for i in 0..poly.len() {
            let ((xi, yi), (xj, yj)) = (poly[i], poly[j]);
            if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                inside = !inside;
            }
            j = i;
        }
    }
    inside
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
        assert!((empty.alpha_at(8, 15) - TRACK_ALPHA).abs() < 1e-3);
    }

    #[test]
    fn text_is_centered_above_the_bar() {
        let c = battery(32, &icon(87), &Theme::Light.palette(), &block_text);
        // Bar is 5 px, gap 2 px → text area 25 px; block is 16×12 → x 8..24, y 6..18.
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
