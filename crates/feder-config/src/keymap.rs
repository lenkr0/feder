//! Keymap editor: German key labels, the editor's kinds and choices, and
//! turning a recorded key press into a keycode.

use feder_core::button::Action;
use feder_core::{Capability, KeySlot};
use feder_via::keycode::{Keycode, LayerOp, lighting, mods, special};

use crate::buttons;

/// Editor kinds. The window shows them in this order (without
/// "Durchlässig" on the base layer).
pub const KIND_KEY: i32 = 0;
pub const KIND_MODIFIER: i32 = 1;
pub const KIND_MEDIA: i32 = 2;
pub const KIND_SYSTEM: i32 = 3;
pub const KIND_LIGHT: i32 = 4;
pub const KIND_TRANSPARENT: i32 = 5;
pub const KIND_OFF: i32 = 6;
/// A keycode Feder does not offer (layer keys, keyboard functions, ...).
pub const KIND_OTHER: i32 = -1;

const KIND_NAMES: [(i32, &str); 7] = [
    (KIND_KEY, "Taste"),
    (KIND_MODIFIER, "Modifier"),
    (KIND_MEDIA, "Medien"),
    (KIND_SYSTEM, "System"),
    (KIND_LIGHT, "Licht"),
    (KIND_TRANSPARENT, "Durchlässig"),
    (KIND_OFF, "Aus"),
];

const MODIFIERS: [(u8, &str); 8] = [
    (0xE0, "Strg"),
    (0xE1, "Umschalt"),
    (0xE2, "Alt"),
    (0xE3, "Win"),
    (0xE4, "Strg rechts"),
    (0xE5, "Umschalt rechts"),
    (0xE6, "Alt Gr"),
    (0xE7, "Win rechts"),
];
const MEDIA: [(u8, &str); 6] = [
    (special::PLAY_PAUSE, "Play/Pause"),
    (special::NEXT, "Nächster"),
    (special::PREVIOUS, "Vorheriger"),
    (special::VOLUME_UP, "Lauter"),
    (special::VOLUME_DOWN, "Leiser"),
    (special::MUTE, "Stumm"),
];
const SYSTEM: [(u8, &str); 6] = [
    (special::BRIGHTNESS_UP, "Bildschirm heller"),
    (special::BRIGHTNESS_DOWN, "Bildschirm dunkler"),
    (special::CALCULATOR, "Rechner"),
    (special::MY_COMPUTER, "Explorer"),
    (special::SEARCH, "Suche"),
    (special::MAIL, "E-Mail"),
];
const LIGHT: [(u8, &str); 7] = [
    (lighting::TOGGLE, "An/Aus"),
    (lighting::NEXT_EFFECT, "Effekt"),
    (lighting::HUE_UP, "Farbe"),
    (lighting::BRIGHTER, "Heller"),
    (lighting::DARKER, "Dunkler"),
    (lighting::FASTER, "Schneller"),
    (lighting::SLOWER, "Langsamer"),
];

/// The keymap capability of a device, borrowed.
#[derive(Clone, Copy, Debug)]
pub struct KeymapCap<'a> {
    pub rows: u8,
    pub cols: u8,
    pub layers: &'a [String],
    pub keys: &'a [KeySlot],
    pub version: u16,
    pub custom: &'a [(u8, String)],
}

impl<'a> KeymapCap<'a> {
    pub fn find(capabilities: &'a [Capability]) -> Option<Self> {
        capabilities.iter().find_map(|c| match c {
            Capability::Keymap {
                rows,
                cols,
                layers,
                keys,
                keycodes,
                custom,
            } => Some(KeymapCap {
                rows: *rows,
                cols: *cols,
                layers,
                keys,
                version: *keycodes,
                custom,
            }),
            _ => None,
        })
    }

    /// Keymap index of a matrix position on a layer.
    pub fn index(&self, layer: usize, row: u8, col: u8) -> usize {
        (layer * usize::from(self.rows) + usize::from(row)) * usize::from(self.cols)
            + usize::from(col)
    }

    /// Layer, row and column of a keymap index.
    pub fn position(&self, index: usize) -> (usize, u8, u8) {
        let per_layer = usize::from(self.rows) * usize::from(self.cols);
        let rest = index % per_layer;
        (
            index / per_layer,
            (rest / usize::from(self.cols)) as u8,
            (rest % usize::from(self.cols)) as u8,
        )
    }

    /// Display name of a layer. Definitions without names get "Layer n"
    /// from the device code, shown as "Ebene n".
    pub fn layer_name(&self, layer: usize) -> String {
        match self.layers.get(layer) {
            Some(name) => match name.strip_prefix("Layer ") {
                Some(n) if n.parse::<u8>().is_ok() => format!("Ebene {n}"),
                _ => name.clone(),
            },
            None => format!("Ebene {layer}"),
        }
    }

    fn custom_name(&self, n: u8) -> Option<&str> {
        self.custom
            .iter()
            .find(|(c, _)| *c == n)
            .map(|(_, name)| name.as_str())
    }

    /// Label of a keycode: `short` for the key drawing, otherwise for the
    /// editor and the confirmation dialog.
    pub fn label(&self, code: u16, short: bool) -> String {
        match Keycode::decode(code, self.version) {
            Keycode::None => if short { "" } else { "Aus" }.into(),
            Keycode::Transparent => if short {
                ""
            } else {
                "Durchlässig (wie die Ebene darunter)"
            }
            .into(),
            Keycode::Key(usage) => key_name(usage, short),
            Keycode::Mods { mods, key } => format!("{}{}", prefix(mods), key_name(key, true)),
            Keycode::Special(s) => special_name(s, short),
            Keycode::Layer { op, layer } => {
                let name = self.layer_name(usize::from(layer));
                match (op, short) {
                    (LayerOp::Momentary, true) => "Fn".into(),
                    (LayerOp::Momentary, false) => format!("Fn (hält „{name}“)"),
                    (LayerOp::To, true) => name,
                    (LayerOp::To, false) => format!("Wechsel zu „{name}“"),
                    (_, true) => format!("Ebene {layer}"),
                    (_, false) => format!("Ebene „{name}“ umschalten"),
                }
            }
            Keycode::Lighting(n) => light_name(n, short),
            Keycode::Custom(n) => match (self.custom_name(n), short) {
                (Some(name), true) => name.replace("Bluetooth ", "BT "),
                (Some(name), false) => name.to_owned(),
                (None, true) => format!("Fkt {n}"),
                (None, false) => format!("Tastaturfunktion {n}"),
            },
            Keycode::Macro(n) => format!("Makro {}", n + 1),
            Keycode::Firmware(3) => if short {
                "Reset"
            } else {
                "Werksreset der Tastatur (setzt alle Belegungen zurück)"
            }
            .into(),
            Keycode::Firmware(_) => if short { "FW" } else { "Firmware-Funktion" }.into(),
            Keycode::Other(c) => {
                if short {
                    format!("{c:04X}")
                } else {
                    format!("Funktion {c:#06X}")
                }
            }
        }
    }

    /// `true` for keys Feder never changes: layer keys such as Fn.
    pub fn locked(&self, code: u16) -> bool {
        matches!(Keycode::decode(code, self.version), Keycode::Layer { .. })
    }
}

fn prefix(m: u8) -> String {
    let mut s = String::new();
    let right = m & mods::RIGHT != 0;
    for (bit, name) in [
        (mods::CTRL, "Strg+"),
        (mods::SHIFT, "Umschalt+"),
        (mods::ALT, if right { "AltGr+" } else { "Alt+" }),
        (mods::GUI, "Win+"),
    ] {
        if m & bit != 0 {
            s.push_str(name);
        }
    }
    s
}

/// Name of a keyboard key; printable keys as the current Windows layout
/// prints them.
fn key_name(usage: u8, short: bool) -> String {
    let fixed = match usage {
        0x28 => "Enter",
        0x29 => "Esc",
        0x2A if short => "Rück",
        0x2A => "Rücktaste",
        0x2B => "Tab",
        0x2C => "Leertaste",
        0x39 if short => "Caps",
        0x39 => "Feststelltaste",
        0x46 => "Druck",
        0x47 => "Rollen",
        0x48 => "Pause",
        0x49 => "Einfg",
        0x4A => "Pos1",
        0x4B if short => "Bild↑",
        0x4B => "Bild auf",
        0x4C => "Entf",
        0x4D => "Ende",
        0x4E if short => "Bild↓",
        0x4E => "Bild ab",
        0x4F => "→",
        0x50 => "←",
        0x51 => "↓",
        0x52 => "↑",
        0x53 => "Num",
        0x65 => "Menü",
        0xE0 | 0xE4 => "Strg",
        0xE1 | 0xE5 if short => "Shift",
        0xE1 | 0xE5 => "Umschalt",
        0xE2 => "Alt",
        0xE3 | 0xE7 => "Win",
        0xE6 => "AltGr",
        0x3A..=0x45 => return format!("F{}", usage - 0x3A + 1),
        0x68..=0x73 => return format!("F{}", usage - 0x68 + 13),
        _ => return feder_win::keys::key_label(usage),
    };
    let side = match usage {
        0xE4 | 0xE5 | 0xE7 if !short => " rechts",
        _ => "",
    };
    format!("{fixed}{side}")
}

fn special_name(s: u8, short: bool) -> String {
    let (long, brief) = match s {
        special::POWER => ("Ausschalten", "Aus"),
        special::SLEEP => ("Energie sparen", "Schlaf"),
        special::WAKE => ("Aufwecken", "Wach"),
        special::MUTE => ("Stumm", "Stumm"),
        special::VOLUME_UP => ("Lauter", "Laut+"),
        special::VOLUME_DOWN => ("Leiser", "Leise"),
        special::NEXT => ("Nächster Titel", "Next"),
        special::PREVIOUS => ("Vorheriger Titel", "Prev"),
        special::STOP => ("Stopp", "Stopp"),
        special::PLAY_PAUSE => ("Play/Pause", "Play"),
        special::MEDIA_SELECT => ("Medienplayer", "Player"),
        special::EJECT => ("Auswerfen", "Eject"),
        special::MAIL => ("E-Mail", "Mail"),
        special::CALCULATOR => ("Rechner", "Rechner"),
        special::MY_COMPUTER => ("Explorer (Dieser PC)", "Explorer"),
        special::SEARCH => ("Suche", "Suche"),
        special::BROWSER_HOME => ("Browser: Startseite", "Home"),
        special::BROWSER_BACK => ("Browser: zurück", "Zurück"),
        special::BROWSER_FORWARD => ("Browser: vor", "Vor"),
        special::BROWSER_STOP => ("Browser: stopp", "Stopp"),
        special::BROWSER_REFRESH => ("Browser: neu laden", "Neu"),
        special::BROWSER_FAVORITES => ("Browser: Favoriten", "Fav"),
        special::FAST_FORWARD => ("Vorspulen", "Vor"),
        special::REWIND => ("Zurückspulen", "Zurück"),
        special::BRIGHTNESS_UP => ("Bildschirm heller", "Hell+"),
        special::BRIGHTNESS_DOWN => ("Bildschirm dunkler", "Hell−"),
        special::CONTROL_PANEL => ("Systemsteuerung", "System"),
        special::ASSISTANT => ("Assistent", "Assist"),
        special::MISSION_CONTROL => ("Mission Control (Mac)", "Fenster"),
        special::LAUNCHPAD => ("Launchpad (Mac)", "Apps"),
        _ => ("Maustaste", "Maus"),
    };
    if short { brief } else { long }.into()
}

fn light_name(n: u8, short: bool) -> String {
    let (long, brief) = match n {
        lighting::TOGGLE => ("Beleuchtung an/aus", "LED"),
        lighting::NEXT_EFFECT => ("Nächster Lichteffekt", "Effekt"),
        lighting::PREVIOUS_EFFECT => ("Vorheriger Lichteffekt", "Effekt−"),
        lighting::HUE_UP => ("Lichtfarbe weiter", "Farbe"),
        lighting::HUE_DOWN => ("Lichtfarbe zurück", "Farbe−"),
        lighting::SATURATION_UP => ("Farbsättigung +", "Sätt+"),
        lighting::SATURATION_DOWN => ("Farbsättigung −", "Sätt−"),
        lighting::BRIGHTER => ("Beleuchtung heller", "LED+"),
        lighting::DARKER => ("Beleuchtung dunkler", "LED−"),
        lighting::FASTER => ("Lichteffekt schneller", "Tempo+"),
        lighting::SLOWER => ("Lichteffekt langsamer", "Tempo−"),
        _ => ("Lichtfunktion", "Licht"),
    };
    if short { brief } else { long }.into()
}

/// The kinds offered on a layer, as (kind, name).
pub fn kinds(layer: usize) -> Vec<(i32, &'static str)> {
    KIND_NAMES
        .iter()
        .copied()
        .filter(|&(k, _)| layer > 0 || k != KIND_TRANSPARENT)
        .collect()
}

/// Choice names of a kind (empty for kinds without choices).
pub fn choices(kind: i32) -> Vec<&'static str> {
    let names = |list: &[(u8, &'static str)]| list.iter().map(|&(_, n)| n).collect();
    match kind {
        KIND_MODIFIER => names(&MODIFIERS),
        KIND_MEDIA => names(&MEDIA),
        KIND_SYSTEM => names(&SYSTEM),
        KIND_LIGHT => names(&LIGHT),
        _ => Vec::new(),
    }
}

/// Editor kind and choice index of a keycode.
pub fn kind_and_choice(code: u16, version: u16) -> (i32, i32) {
    let pos = |list: &[(u8, &str)], v: u8| {
        list.iter()
            .position(|&(c, _)| c == v)
            .map_or(-1, |i| i as i32)
    };
    match Keycode::decode(code, version) {
        Keycode::Key(u) if (0xE0..=0xE7).contains(&u) => (KIND_MODIFIER, pos(&MODIFIERS, u)),
        Keycode::Key(_) | Keycode::Mods { .. } => (KIND_KEY, -1),
        Keycode::Special(s) if pos(&MEDIA, s) >= 0 => (KIND_MEDIA, pos(&MEDIA, s)),
        Keycode::Special(s) if pos(&SYSTEM, s) >= 0 => (KIND_SYSTEM, pos(&SYSTEM, s)),
        Keycode::Lighting(n) if pos(&LIGHT, n) >= 0 => (KIND_LIGHT, pos(&LIGHT, n)),
        Keycode::Transparent => (KIND_TRANSPARENT, -1),
        Keycode::None => (KIND_OFF, -1),
        _ => (KIND_OTHER, -1),
    }
}

/// The keycode for a choice within a kind (`None` for "Taste", which needs
/// a recorded key, and for invalid choices).
pub fn code_for(kind: i32, choice: usize, version: u16) -> Option<u16> {
    let keycode = match kind {
        KIND_MODIFIER => Keycode::Key(MODIFIERS.get(choice)?.0),
        KIND_MEDIA => Keycode::Special(MEDIA.get(choice)?.0),
        KIND_SYSTEM => Keycode::Special(SYSTEM.get(choice)?.0),
        KIND_LIGHT => Keycode::Lighting(LIGHT.get(choice)?.0),
        KIND_TRANSPARENT => Keycode::Transparent,
        KIND_OFF => Keycode::None,
        _ => return None,
    };
    keycode.encode(version)
}

/// The keycode for a key press in the recorder (`None` for modifier keys
/// alone, which wait for the actual key).
pub fn recorded(
    text: &str,
    ctrl: bool,
    shift: bool,
    alt: bool,
    meta: bool,
    version: u16,
) -> Option<u16> {
    let Some(Action::Key { modifiers, usage }) =
        buttons::recorded_key(text, ctrl, shift, alt, meta)
    else {
        return None;
    };
    // The modifier bits of mouse assignments and VIA keycodes are the same.
    let keycode = if modifiers == 0 {
        Keycode::Key(usage)
    } else {
        Keycode::Mods {
            mods: modifiers,
            key: usage,
        }
    };
    keycode.encode(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cap(layers: &[String], custom: &[(u8, String)]) -> KeymapCap<'static> {
        KeymapCap {
            rows: 6,
            cols: 18,
            layers: layers.to_vec().leak(),
            keys: &[],
            version: 12,
            custom: custom.to_vec().leak(),
        }
    }

    #[test]
    fn gx87_labels() {
        let layers = ["Windows", "Windows + Fn", "Mac", "Mac + Fn"].map(String::from);
        let c = cap(&layers, &[(0, "Bluetooth 1".into())]);
        assert_eq!(c.label(0x0807, true), "Win+D");
        assert_eq!(c.label(0x0A16, false), "Umschalt+Win+S");
        assert_eq!(c.label(0x5221, true), "Fn");
        assert_eq!(c.label(0x5221, false), "Fn (hält „Windows + Fn“)");
        assert_eq!(c.label(0x5202, false), "Wechsel zu „Mac“");
        assert_eq!(c.label(0x7E00, true), "BT 1");
        assert_eq!(c.label(0x7E05, false), "Tastaturfunktion 5");
        assert_eq!(c.label(0x7C03, true), "Reset");
        assert_eq!(c.label(0x00A9, true), "Laut+");
        assert_eq!(c.label(0x7827, false), "Beleuchtung heller");
        assert_eq!(c.label(0x0001, true), "");
        assert_eq!(c.label(0x003A, true), "F1");
        assert_eq!(c.label(0x00E5, false), "Umschalt rechts");
        assert!(c.locked(0x5221));
        assert!(!c.locked(0x0004));
        assert_eq!(c.index(1, 2, 1), 145);
        assert_eq!(c.layer_name(1), "Windows + Fn");
        let unnamed = ["Layer 0", "Layer 1"].map(String::from);
        assert_eq!(cap(&unnamed, &[]).layer_name(1), "Ebene 1");
        assert_eq!(c.position(145), (1, 2, 1));
    }

    #[test]
    fn kinds_and_codes_round_trip() {
        assert_eq!(kind_and_choice(0x00AE, 12), (KIND_MEDIA, 0));
        assert_eq!(code_for(KIND_MEDIA, 0, 12), Some(0x00AE));
        assert_eq!(kind_and_choice(0x00BD, 12), (KIND_SYSTEM, 0));
        assert_eq!(kind_and_choice(0x7827, 12), (KIND_LIGHT, 3));
        assert_eq!(code_for(KIND_LIGHT, 3, 12), Some(0x7827));
        assert_eq!(kind_and_choice(0x00E0, 12), (KIND_MODIFIER, 0));
        assert_eq!(kind_and_choice(0x0001, 12), (KIND_TRANSPARENT, -1));
        assert_eq!(code_for(KIND_TRANSPARENT, 0, 12), Some(0x0001));
        assert_eq!(code_for(KIND_OFF, 0, 12), Some(0x0000));
        assert_eq!(kind_and_choice(0x7E03, 12), (KIND_OTHER, -1));
        assert_eq!(code_for(KIND_KEY, 0, 12), None);
        assert_eq!(kinds(0).len(), 6, "no transparent key on the base layer");
        assert_eq!(kinds(1).len(), 7);
        assert_eq!(choices(KIND_LIGHT).len(), 7);
    }

    #[test]
    fn recorded_keys() {
        assert_eq!(recorded("1", false, false, false, false, 12), Some(0x001E));
        assert_eq!(
            recorded("\u{001b}", true, false, false, false, 12),
            Some(0x0129),
            "Ctrl+Esc"
        );
        assert_eq!(recorded("\u{0011}", true, false, false, false, 12), None);
    }
}
