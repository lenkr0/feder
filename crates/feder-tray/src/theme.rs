//! Taskbar theme and the colors used for tray icons.

pub type Rgb = [u8; 3];

/// Light or dark taskbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
}

/// Icon colors, taken from the Fluent (Windows 11) system palette.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub foreground: Rgb,
    pub critical: Rgb,
    pub caution: Rgb,
    pub success: Rgb,
}

impl Theme {
    /// Reads the current taskbar theme. Falls back to dark, the Windows default.
    pub fn current() -> Theme {
        const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        match feder_win::registry::read_dword(PERSONALIZE, "SystemUsesLightTheme") {
            Some(1) => Theme::Light,
            _ => Theme::Dark,
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            Theme::Dark => Palette {
                foreground: [0xFF, 0xFF, 0xFF],
                critical: [0xFF, 0x99, 0xA4],
                caution: [0xFC, 0xE1, 0x00],
                success: [0x6C, 0xCB, 0x5F],
            },
            Theme::Light => Palette {
                foreground: [0x1B, 0x1B, 0x1B],
                critical: [0xC4, 0x2B, 0x1C],
                caution: [0x9D, 0x5D, 0x00],
                success: [0x0F, 0x7B, 0x0F],
            },
        }
    }
}
