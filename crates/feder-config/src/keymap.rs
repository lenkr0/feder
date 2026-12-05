//! Keymap editor: key labels, the editor's kinds and choices, and turning a
//! recorded key press into a keycode.

use feder_core::button::Action;
use feder_core::{Capability, KeySlot, tr, trf};
use feder_via::keycode::{Keycode, LayerOp, lighting, mods, special};

use crate::buttons;

/// Editor kinds. The window shows them in this order (without
/// "Transparent" on the base layer).
pub const KIND_KEY: i32 = 0;
pub const KIND_MODIFIER: i32 = 1;
pub const KIND_MEDIA: i32 = 2;
pub const KIND_SYSTEM: i32 = 3;
pub const KIND_LIGHT: i32 = 4;
pub const KIND_TRANSPARENT: i32 = 5;
pub const KIND_OFF: i32 = 6;
/// A keycode Feder does not offer (layer keys, keyboard functions, ...).
pub const KIND_OTHER: i32 = -1;

fn kind_names() -> [(i32, &'static str); 7] {
    [
        (KIND_KEY, tr!("Key", "Taste")),
        (KIND_MODIFIER, "Modifier"),
        (KIND_MEDIA, tr!("Media", "Medien")),
        (KIND_SYSTEM, "System"),
        (KIND_LIGHT, tr!("Lighting", "Licht")),
        (KIND_TRANSPARENT, tr!("Transparent", "Durchlässig")),
        (KIND_OFF, tr!("Off", "Aus")),
    ]
}

fn modifiers() -> [(u8, &'static str); 8] {
    [
        (0xE0, tr!("Ctrl", "Strg")),
        (0xE1, tr!("Shift", "Umschalt")),
        (0xE2, "Alt"),
        (0xE3, "Win"),
        (0xE4, tr!("Right Ctrl", "Strg rechts")),
        (0xE5, tr!("Right Shift", "Umschalt rechts")),
        (0xE6, "Alt Gr"),
        (0xE7, tr!("Right Win", "Win rechts")),
    ]
}

fn media() -> [(u8, &'static str); 6] {
    [
        (special::PLAY_PAUSE, "Play/Pause"),
        (special::NEXT, tr!("Next", "Nächster")),
        (special::PREVIOUS, tr!("Previous", "Vorheriger")),
        (special::VOLUME_UP, tr!("Volume up", "Lauter")),
        (special::VOLUME_DOWN, tr!("Volume down", "Leiser")),
        (special::MUTE, tr!("Mute", "Stumm")),
    ]
}

fn system() -> [(u8, &'static str); 6] {
    [
        (
            special::BRIGHTNESS_UP,
            tr!("Screen brighter", "Bildschirm heller"),
        ),
        (
            special::BRIGHTNESS_DOWN,
            tr!("Screen darker", "Bildschirm dunkler"),
        ),
        (special::CALCULATOR, tr!("Calculator", "Rechner")),
        (special::MY_COMPUTER, "Explorer"),
        (special::SEARCH, tr!("Search", "Suche")),
        (special::MAIL, tr!("Email", "E-Mail")),
    ]
}

fn light() -> [(u8, &'static str); 7] {
    [
        (lighting::TOGGLE, tr!("On/Off", "An/Aus")),
        (lighting::NEXT_EFFECT, tr!("Effect", "Effekt")),
        (lighting::HUE_UP, tr!("Colour", "Farbe")),
        (lighting::BRIGHTER, tr!("Brighter", "Heller")),
        (lighting::DARKER, tr!("Darker", "Dunkler")),
        (lighting::FASTER, tr!("Faster", "Schneller")),
        (lighting::SLOWER, tr!("Slower", "Langsamer")),
    ]
}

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
    /// from the device code, shown in the current language.
    pub fn layer_name(&self, layer: usize) -> String {
        match self.layers.get(layer) {
            Some(name) => match name.strip_prefix("Layer ") {
                Some(n) if n.parse::<u8>().is_ok() => trf!("Layer {n}", "Ebene {n}"),
                _ => name.clone(),
            },
            None => trf!("Layer {layer}", "Ebene {layer}"),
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
            Keycode::None => if short { "" } else { tr!("Off", "Aus") }.into(),
            Keycode::Transparent => if short {
                ""
            } else {
                tr!(
                    "Transparent (like the layer below)",
                    "Durchlässig (wie die Ebene darunter)"
                )
            }
            .into(),
            Keycode::Key(usage) => key_name(usage, short),
            Keycode::Mods { mods, key } => format!("{}{}", prefix(mods), key_name(key, true)),
            Keycode::Special(s) => special_name(s, short),
            Keycode::Layer { op, layer } => {
                let name = self.layer_name(usize::from(layer));
                match (op, short) {
                    (LayerOp::Momentary, true) => "Fn".into(),
                    (LayerOp::Momentary, false) => {
                        trf!("Fn (holds “{name}”)", "Fn (hält „{name}“)")
                    }
                    (LayerOp::To, true) => name,
                    (LayerOp::To, false) => trf!("Switch to “{name}”", "Wechsel zu „{name}“"),
                    (_, true) => trf!("Layer {layer}", "Ebene {layer}"),
                    (_, false) => trf!("Toggle layer “{name}”", "Ebene „{name}“ umschalten"),
                }
            }
            Keycode::Lighting(n) => light_name(n, short),
            Keycode::Custom(n) => match (self.custom_name(n), short) {
                (Some(name), true) => name.replace("Bluetooth ", "BT "),
                (Some(name), false) => name.to_owned(),
                (None, true) => trf!("Func {n}", "Fkt {n}"),
                (None, false) => trf!("Keyboard function {n}", "Tastaturfunktion {n}"),
            },
            Keycode::Macro(n) => trf!("Macro {}", "Makro {}", n + 1),
            Keycode::Firmware(3) => if short {
                "Reset"
            } else {
                tr!(
                    "Keyboard factory reset (resets all assignments)",
                    "Werksreset der Tastatur (setzt alle Belegungen zurück)"
                )
            }
            .into(),
            Keycode::Firmware(_) => if short {
                "FW"
            } else {
                tr!("Firmware function", "Firmware-Funktion")
            }
            .into(),
            Keycode::Other(c) => {
                if short {
                    format!("{c:04X}")
                } else {
                    trf!("Function {c:#06X}", "Funktion {c:#06X}")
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
        (mods::CTRL, tr!("Ctrl+", "Strg+")),
        (mods::SHIFT, tr!("Shift+", "Umschalt+")),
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
        0x2A if short => tr!("Bksp", "Rück"),
        0x2A => tr!("Backspace", "Rücktaste"),
        0x2B => "Tab",
        0x2C => tr!("Space", "Leertaste"),
        0x39 if short => "Caps",
        0x39 => tr!("Caps Lock", "Feststelltaste"),
        0x46 => tr!("PrtSc", "Druck"),
        0x47 => tr!("ScrLk", "Rollen"),
        0x48 => "Pause",
        0x49 => tr!("Ins", "Einfg"),
        0x4A => tr!("Home", "Pos1"),
        0x4B if short => tr!("PgUp", "Bild↑"),
        0x4B => tr!("Page Up", "Bild auf"),
        0x4C => tr!("Del", "Entf"),
        0x4D => tr!("End", "Ende"),
        0x4E if short => tr!("PgDn", "Bild↓"),
        0x4E => tr!("Page Down", "Bild ab"),
        0x4F => "→",
        0x50 => "←",
        0x51 => "↓",
        0x52 => "↑",
        0x53 => "Num",
        0x65 => tr!("Menu", "Menü"),
        0xE0 | 0xE4 => tr!("Ctrl", "Strg"),
        0xE1 | 0xE5 if short => "Shift",
        0xE1 | 0xE5 => tr!("Shift", "Umschalt"),
        0xE2 => "Alt",
        0xE3 | 0xE7 => "Win",
        0xE6 => "AltGr",
        0x3A..=0x45 => return format!("F{}", usage - 0x3A + 1),
        0x68..=0x73 => return format!("F{}", usage - 0x68 + 13),
        _ => return feder_win::keys::key_label(usage),
    };
    match usage {
        0xE4 | 0xE5 | 0xE7 if !short => trf!("Right {fixed}", "{fixed} rechts"),
        _ => fixed.into(),
    }
}

fn special_name(s: u8, short: bool) -> String {
    let (long, brief) = match s {
        special::POWER => tr!(("Power off", "Power"), ("Ausschalten", "Aus")),
        special::SLEEP => tr!(("Sleep", "Sleep"), ("Energie sparen", "Schlaf")),
        special::WAKE => tr!(("Wake up", "Wake"), ("Aufwecken", "Wach")),
        special::MUTE => tr!(("Mute", "Mute"), ("Stumm", "Stumm")),
        special::VOLUME_UP => tr!(("Volume up", "Vol+"), ("Lauter", "Laut+")),
        special::VOLUME_DOWN => tr!(("Volume down", "Vol−"), ("Leiser", "Leise")),
        special::NEXT => tr!(("Next track", "Next"), ("Nächster Titel", "Next")),
        special::PREVIOUS => tr!(("Previous track", "Prev"), ("Vorheriger Titel", "Prev")),
        special::STOP => tr!(("Stop", "Stop"), ("Stopp", "Stopp")),
        special::PLAY_PAUSE => ("Play/Pause", "Play"),
        special::MEDIA_SELECT => tr!(("Media player", "Player"), ("Medienplayer", "Player")),
        special::EJECT => tr!(("Eject", "Eject"), ("Auswerfen", "Eject")),
        special::MAIL => tr!(("Email", "Mail"), ("E-Mail", "Mail")),
        special::CALCULATOR => tr!(("Calculator", "Calc"), ("Rechner", "Rechner")),
        special::MY_COMPUTER => tr!(
            ("Explorer (This PC)", "Explorer"),
            ("Explorer (Dieser PC)", "Explorer")
        ),
        special::SEARCH => tr!(("Search", "Search"), ("Suche", "Suche")),
        special::BROWSER_HOME => tr!(
            ("Browser: home page", "Home"),
            ("Browser: Startseite", "Home")
        ),
        special::BROWSER_BACK => tr!(("Browser: back", "Back"), ("Browser: zurück", "Zurück")),
        special::BROWSER_FORWARD => tr!(("Browser: forward", "Fwd"), ("Browser: vor", "Vor")),
        special::BROWSER_STOP => tr!(("Browser: stop", "Stop"), ("Browser: stopp", "Stopp")),
        special::BROWSER_REFRESH => {
            tr!(("Browser: reload", "Reload"), ("Browser: neu laden", "Neu"))
        }
        special::BROWSER_FAVORITES => tr!(
            ("Browser: favourites", "Fav"),
            ("Browser: Favoriten", "Fav")
        ),
        special::FAST_FORWARD => tr!(("Fast forward", "FF"), ("Vorspulen", "Vor")),
        special::REWIND => tr!(("Rewind", "Rew"), ("Zurückspulen", "Zurück")),
        special::BRIGHTNESS_UP => tr!(
            ("Screen brighter", "Bright+"),
            ("Bildschirm heller", "Hell+")
        ),
        special::BRIGHTNESS_DOWN => tr!(
            ("Screen darker", "Bright−"),
            ("Bildschirm dunkler", "Hell−")
        ),
        special::CONTROL_PANEL => tr!(("Control Panel", "System"), ("Systemsteuerung", "System")),
        special::ASSISTANT => tr!(("Assistant", "Assist"), ("Assistent", "Assist")),
        special::MISSION_CONTROL => tr!(
            ("Mission Control (Mac)", "Mission"),
            ("Mission Control (Mac)", "Fenster")
        ),
        special::LAUNCHPAD => ("Launchpad (Mac)", "Apps"),
        _ => tr!(("Mouse button", "Mouse"), ("Maustaste", "Maus")),
    };
    if short { brief } else { long }.into()
}

fn light_name(n: u8, short: bool) -> String {
    let (long, brief) = match n {
        lighting::TOGGLE => tr!(("Lighting on/off", "LED"), ("Beleuchtung an/aus", "LED")),
        lighting::NEXT_EFFECT => tr!(
            ("Next lighting effect", "Effect"),
            ("Nächster Lichteffekt", "Effekt")
        ),
        lighting::PREVIOUS_EFFECT => tr!(
            ("Previous lighting effect", "Effect−"),
            ("Vorheriger Lichteffekt", "Effekt−")
        ),
        lighting::HUE_UP => tr!(
            ("Next lighting colour", "Colour"),
            ("Lichtfarbe weiter", "Farbe")
        ),
        lighting::HUE_DOWN => tr!(
            ("Previous lighting colour", "Colour−"),
            ("Lichtfarbe zurück", "Farbe−")
        ),
        lighting::SATURATION_UP => tr!(
            ("Colour saturation +", "Sat+"),
            ("Farbsättigung +", "Sätt+")
        ),
        lighting::SATURATION_DOWN => tr!(
            ("Colour saturation −", "Sat−"),
            ("Farbsättigung −", "Sätt−")
        ),
        lighting::BRIGHTER => tr!(
            ("Lighting brighter", "LED+"),
            ("Beleuchtung heller", "LED+")
        ),
        lighting::DARKER => tr!(("Lighting darker", "LED−"), ("Beleuchtung dunkler", "LED−")),
        lighting::FASTER => tr!(
            ("Lighting effect faster", "Speed+"),
            ("Lichteffekt schneller", "Tempo+")
        ),
        lighting::SLOWER => tr!(
            ("Lighting effect slower", "Speed−"),
            ("Lichteffekt langsamer", "Tempo−")
        ),
        _ => tr!(("Lighting function", "Light"), ("Lichtfunktion", "Licht")),
    };
    if short { brief } else { long }.into()
}

/// The kinds offered on a layer, as (kind, name).
pub fn kinds(layer: usize) -> Vec<(i32, &'static str)> {
    kind_names()
        .into_iter()
        .filter(|&(k, _)| layer > 0 || k != KIND_TRANSPARENT)
        .collect()
}

/// Choice names of a kind (empty for kinds without choices).
pub fn choices(kind: i32) -> Vec<&'static str> {
    let names = |list: &[(u8, &'static str)]| list.iter().map(|&(_, n)| n).collect();
    match kind {
        KIND_MODIFIER => names(&modifiers()),
        KIND_MEDIA => names(&media()),
        KIND_SYSTEM => names(&system()),
        KIND_LIGHT => names(&light()),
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
        Keycode::Key(u) if (0xE0..=0xE7).contains(&u) => (KIND_MODIFIER, pos(&modifiers(), u)),
        Keycode::Key(_) | Keycode::Mods { .. } => (KIND_KEY, -1),
        Keycode::Special(s) if pos(&media(), s) >= 0 => (KIND_MEDIA, pos(&media(), s)),
        Keycode::Special(s) if pos(&system(), s) >= 0 => (KIND_SYSTEM, pos(&system(), s)),
        Keycode::Lighting(n) if pos(&light(), n) >= 0 => (KIND_LIGHT, pos(&light(), n)),
        Keycode::Transparent => (KIND_TRANSPARENT, -1),
        Keycode::None => (KIND_OFF, -1),
        _ => (KIND_OTHER, -1),
    }
}

/// The keycode for a choice within a kind (`None` for "Key", which needs
/// a recorded key, and for invalid choices).
pub fn code_for(kind: i32, choice: usize, version: u16) -> Option<u16> {
    let keycode = match kind {
        KIND_MODIFIER => Keycode::Key(modifiers().get(choice)?.0),
        KIND_MEDIA => Keycode::Special(media().get(choice)?.0),
        KIND_SYSTEM => Keycode::Special(system().get(choice)?.0),
        KIND_LIGHT => Keycode::Lighting(light().get(choice)?.0),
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
        assert_eq!(c.label(0x0A16, false), "Shift+Win+S");
        assert_eq!(c.label(0x5221, true), "Fn");
        assert_eq!(c.label(0x5221, false), "Fn (holds “Windows + Fn”)");
        assert_eq!(c.label(0x5202, false), "Switch to “Mac”");
        assert_eq!(c.label(0x7E00, true), "BT 1");
        assert_eq!(c.label(0x7E05, false), "Keyboard function 5");
        assert_eq!(c.label(0x7C03, true), "Reset");
        assert_eq!(c.label(0x00A9, true), "Vol+");
        assert_eq!(c.label(0x7827, false), "Lighting brighter");
        assert_eq!(c.label(0x0001, true), "");
        assert_eq!(c.label(0x003A, true), "F1");
        assert_eq!(c.label(0x00E5, false), "Right Shift");
        assert!(c.locked(0x5221));
        assert!(!c.locked(0x0004));
        assert_eq!(c.index(1, 2, 1), 145);
        assert_eq!(c.layer_name(1), "Windows + Fn");
        let unnamed = ["Layer 0", "Layer 1"].map(String::from);
        assert_eq!(cap(&unnamed, &[]).layer_name(1), "Layer 1");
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
