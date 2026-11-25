//! Tray icon images: drawn in memory at the exact pixel size the taskbar
//! uses, then turned into an `HICON`.

mod hicon;
#[cfg(test)]
mod preview;
pub mod render;
mod text;

pub use hicon::OwnedIcon;
pub use render::BatteryIcon;

use crate::theme::Palette;

/// Renders a battery icon (level as digits plus a level bar).
pub fn battery(size: u32, icon: &BatteryIcon, palette: &Palette) -> Option<OwnedIcon> {
    let canvas = render::battery(size, icon, palette, &text::render_text);
    OwnedIcon::from_bgra(size, &canvas.to_bgra())
}

/// Renders the Feder logo (a feather), shown while no battery device is connected.
pub fn logo(size: u32, palette: &Palette) -> Option<OwnedIcon> {
    let canvas = render::logo(size, palette);
    OwnedIcon::from_bgra(size, &canvas.to_bgra())
}
