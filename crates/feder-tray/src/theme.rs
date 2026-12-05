//! Taskbar theme and the colors used for tray icons.

pub type Rgb = [u8; 3];

/// Light or dark taskbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
}

/// Icon colors: the zinc and status colors of the configuration window
/// (shadcn/ui), slightly lighter for the red on a dark taskbar.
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
                foreground: [0xFA, 0xFA, 0xFA],
                critical: [0xF8, 0x71, 0x71],
                caution: [0xEA, 0xB3, 0x08],
                success: [0x22, 0xC5, 0x5E],
            },
            Theme::Light => Palette {
                foreground: [0x18, 0x18, 0x1B],
                critical: [0xDC, 0x26, 0x26],
                caution: [0xCA, 0x8A, 0x04],
                success: [0x16, 0xA3, 0x4A],
            },
        }
    }
}
