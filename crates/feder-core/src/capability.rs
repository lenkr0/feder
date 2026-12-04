use std::fmt;
use std::str::FromStr;

/// Noise control modes of headphones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoiseMode {
    Off,
    Anc,
    AdaptiveAnc,
    Transparency,
    WindReduction,
}

/// One lighting zone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightZone {
    /// Zone ID in the device's lighting commands.
    pub id: u8,
    /// English zone name ("Scroll wheel", "Logo", ...).
    pub name: String,
    /// `false` for single-colour LEDs.
    pub rgb: bool,
}

/// One physical key of a keyboard: its place in the key matrix and in the
/// drawing. Positions and sizes are in quarters of a standard key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeySlot {
    pub row: u8,
    pub col: u8,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

/// Something a device can do. The config GUI is generated from this list:
/// it shows exactly the controls for the capabilities a device reports.
#[derive(Clone, Debug, PartialEq)]
pub enum Capability {
    /// Reports a battery level.
    Battery,
    /// Adjustable sensor resolution.
    Dpi {
        min: u32,
        max: u32,
        step: u32,
        /// Number of DPI stages the device can store (0 = no stages).
        max_stages: u8,
    },
    /// Adjustable USB report rate.
    PollingRate { rates_hz: Vec<u16> },
    /// Controllable lighting zones.
    Lighting { zones: Vec<LightZone> },
    /// Remappable buttons (stored in the device).
    ButtonRemap {
        buttons: Vec<crate::button::ButtonInfo>,
        /// 2 with a HyperShift layer.
        layers: u8,
    },
    /// Profiles stored in the device.
    OnboardProfiles { count: u8 },
    /// Remappable keyboard matrix (e.g. VIA).
    Keymap {
        rows: u8,
        cols: u8,
        /// Layer names ("Windows", "Windows + Fn", ...); their number is the
        /// number of layers.
        layers: Vec<String>,
        /// The physical keys.
        keys: Vec<KeySlot>,
        /// VIA protocol version, which defines the keycode numbers.
        keycodes: u16,
        /// Names of keyboard-specific keycodes, by number.
        custom: Vec<(u8, String)>,
    },
    /// Keyboard backlight with a number of levels.
    Backlight { levels: u8 },
    /// RGB lighting of a keyboard (QMK RGB matrix over VIA): effects by
    /// number, colour as hue and saturation.
    RgbMatrix {
        /// English effect names; the index is the effect number, 0 = off.
        effects: Vec<String>,
        /// Highest brightness value the keyboard takes.
        max_brightness: u8,
    },
    /// Switchable Fn lock.
    FnLock,
    /// Headphone noise control.
    NoiseControl { modes: Vec<NoiseMode> },
    /// Equalizer with fixed bands.
    Equalizer {
        bands_hz: Vec<u32>,
        min_db: i8,
        max_db: i8,
    },
    /// Configurable touch gestures.
    Gestures,
}

impl Capability {
    /// The kind of this capability, without parameters.
    pub fn kind(&self) -> CapabilityKind {
        match self {
            Capability::Battery => CapabilityKind::Battery,
            Capability::Dpi { .. } => CapabilityKind::Dpi,
            Capability::PollingRate { .. } => CapabilityKind::PollingRate,
            Capability::Lighting { .. } => CapabilityKind::Lighting,
            Capability::ButtonRemap { .. } => CapabilityKind::ButtonRemap,
            Capability::OnboardProfiles { .. } => CapabilityKind::OnboardProfiles,
            Capability::Keymap { .. } => CapabilityKind::Keymap,
            Capability::Backlight { .. } => CapabilityKind::Backlight,
            Capability::RgbMatrix { .. } => CapabilityKind::Lighting,
            Capability::FnLock => CapabilityKind::FnLock,
            Capability::NoiseControl { .. } => CapabilityKind::NoiseControl,
            Capability::Equalizer { .. } => CapabilityKind::Equalizer,
            Capability::Gestures => CapabilityKind::Gestures,
        }
    }
}

/// Parameterless capability kinds, used by the device database.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CapabilityKind {
    Battery,
    Dpi,
    PollingRate,
    Lighting,
    ButtonRemap,
    OnboardProfiles,
    Keymap,
    Backlight,
    FnLock,
    NoiseControl,
    Equalizer,
    Gestures,
}

impl CapabilityKind {
    /// All kinds, in display order.
    pub const ALL: [CapabilityKind; 12] = [
        CapabilityKind::Battery,
        CapabilityKind::Dpi,
        CapabilityKind::PollingRate,
        CapabilityKind::Lighting,
        CapabilityKind::ButtonRemap,
        CapabilityKind::OnboardProfiles,
        CapabilityKind::Keymap,
        CapabilityKind::Backlight,
        CapabilityKind::FnLock,
        CapabilityKind::NoiseControl,
        CapabilityKind::Equalizer,
        CapabilityKind::Gestures,
    ];

    /// The name used in the device database (`snake_case`).
    pub fn as_str(self) -> &'static str {
        match self {
            CapabilityKind::Battery => "battery",
            CapabilityKind::Dpi => "dpi",
            CapabilityKind::PollingRate => "polling_rate",
            CapabilityKind::Lighting => "lighting",
            CapabilityKind::ButtonRemap => "button_remap",
            CapabilityKind::OnboardProfiles => "onboard_profiles",
            CapabilityKind::Keymap => "keymap",
            CapabilityKind::Backlight => "backlight",
            CapabilityKind::FnLock => "fn_lock",
            CapabilityKind::NoiseControl => "noise_control",
            CapabilityKind::Equalizer => "equalizer",
            CapabilityKind::Gestures => "gestures",
        }
    }
}

impl fmt::Display for CapabilityKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CapabilityKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        CapabilityKind::ALL
            .into_iter()
            .find(|k| k.as_str() == s)
            .ok_or_else(|| format!("unknown capability `{s}`"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for kind in CapabilityKind::ALL {
            assert_eq!(kind.as_str().parse::<CapabilityKind>(), Ok(kind));
        }
        assert!("teleport".parse::<CapabilityKind>().is_err());
    }
}
