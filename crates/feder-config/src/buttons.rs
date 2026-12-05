//! Button editor: names, the editor's kinds and choices, and turning a
//! recorded key press into a key assignment.

use feder_core::button::{Action, ButtonInfo, dpi, media, mods, mouse};
use feder_core::{tr, trf};

/// Editor kinds, in the order of the editor's segmented control.
pub const KIND_KEY: i32 = 0;
pub const KIND_MOUSE: i32 = 1;
pub const KIND_DPI: i32 = 2;
pub const KIND_MEDIA: i32 = 3;
pub const KIND_HYPERSHIFT: i32 = 4;
pub const KIND_OFF: i32 = 5;
/// An assignment Feder does not edit.
pub const KIND_OTHER: i32 = -1;

/// Mouse buttons offered (the left button is never assigned elsewhere).
pub const MOUSE_CHOICES: [u8; 6] = [
    mouse::RIGHT,
    mouse::MIDDLE,
    mouse::BACK,
    mouse::FORWARD,
    mouse::WHEEL_UP,
    mouse::WHEEL_DOWN,
];
pub const DPI_CHOICES: [u8; 3] = [dpi::UP, dpi::DOWN, dpi::CYCLE];
pub const MEDIA_CHOICES: [u16; 6] = [
    media::PLAY_PAUSE,
    media::NEXT,
    media::PREVIOUS,
    media::VOLUME_UP,
    media::VOLUME_DOWN,
    media::MUTE,
];

/// Display name of a control.
pub fn button_name(info: &ButtonInfo) -> String {
    match info.id {
        0x01 => tr!("Left button", "Linke Maustaste").into(),
        0x02 => tr!("Right button", "Rechte Maustaste").into(),
        0x03 => tr!("Wheel click", "Mausrad-Klick").into(),
        0x09 => tr!("Wheel up", "Rad hoch").into(),
        0x0A => tr!("Wheel down", "Rad runter").into(),
        0x0B => tr!("DPI up", "DPI hoch").into(),
        0x0C => tr!("DPI down", "DPI runter").into(),
        0x34 => tr!("Tilt wheel left", "Rad nach links kippen").into(),
        0x35 => tr!("Tilt wheel right", "Rad nach rechts kippen").into(),
        0x60 => tr!("DPI button", "DPI-Taste").into(),
        0x40..=0x4B => trf!("Side button {}", "Seitentaste {}", info.id - 0x40 + 1),
        _ => info.name.clone(),
    }
}

/// Display order: the 12 side buttons (if all present), then the rest with
/// the left button last.
pub fn ordered(infos: &[ButtonInfo]) -> (Vec<ButtonInfo>, usize) {
    let grid: Vec<ButtonInfo> = (0x40..=0x4B)
        .filter_map(|id| infos.iter().find(|i| i.id == id).cloned())
        .collect();
    let grid_count = if grid.len() == 12 { 12 } else { 0 };
    let rank = |id: u8| match id {
        0x02 => 0,
        0x03 => 1,
        0x0B => 2,
        0x0C => 3,
        0x60 => 4,
        0x34 => 5,
        0x35 => 6,
        0x09 => 7,
        0x0A => 8,
        0x01 => 99,
        _ => 50,
    };
    let mut rest: Vec<ButtonInfo> = infos
        .iter()
        .filter(|i| grid_count == 0 || !(0x40..=0x4B).contains(&i.id))
        .cloned()
        .collect();
    rest.sort_by_key(|i| (rank(i.id), i.id));
    let mut all = if grid_count == 12 { grid } else { Vec::new() };
    all.extend(rest);
    (all, grid_count)
}

fn modifier_prefix(m: u8) -> String {
    let mut s = String::new();
    for (bit, name) in [
        (mods::CTRL, tr!("Ctrl+", "Strg+")),
        (mods::SHIFT, tr!("Shift+", "Umschalt+")),
        (mods::ALT, "Alt+"),
        (mods::WIN, "Win+"),
    ] {
        if m & bit != 0 {
            s.push_str(name);
        }
    }
    s
}

/// Description of an action.
pub fn action_label(action: Action) -> String {
    match action {
        Action::Disabled => tr!("Off", "Aus").into(),
        Action::Key { modifiers, usage } => {
            format!(
                "{}{}",
                modifier_prefix(modifiers),
                feder_win::keys::key_label(usage)
            )
        }
        Action::Mouse(b) => match b {
            mouse::LEFT => tr!("Left click", "Linksklick").into(),
            mouse::RIGHT => tr!("Right click", "Rechtsklick").into(),
            mouse::MIDDLE => tr!("Wheel click", "Mausrad-Klick").into(),
            mouse::BACK => tr!("Back", "Zurück").into(),
            mouse::FORWARD => tr!("Forward", "Vor").into(),
            mouse::WHEEL_UP => tr!("Wheel up", "Rad hoch").into(),
            mouse::WHEEL_DOWN => tr!("Wheel down", "Rad runter").into(),
            other => trf!("Mouse button {other}", "Maustaste {other}"),
        },
        Action::Dpi(d) => match d {
            dpi::UP => tr!("DPI up", "DPI hoch").into(),
            dpi::DOWN => tr!("DPI down", "DPI runter").into(),
            dpi::CYCLE => tr!("Cycle DPI stages", "DPI-Stufe wechseln").into(),
            other => trf!("DPI function {other}", "DPI-Funktion {other}"),
        },
        Action::Media(u) => match u {
            media::PLAY_PAUSE => "Play/Pause".into(),
            media::NEXT => tr!("Next track", "Nächster Titel").into(),
            media::PREVIOUS => tr!("Previous track", "Vorheriger Titel").into(),
            media::VOLUME_UP => tr!("Volume up", "Lauter").into(),
            media::VOLUME_DOWN => tr!("Volume down", "Leiser").into(),
            media::MUTE => tr!("Mute", "Stumm").into(),
            other => trf!("Media key {other:#06X}", "Medientaste {other:#06X}"),
        },
        Action::HyperShift => "HyperShift".into(),
        Action::Other(f) => match f[0] {
            0x02 => trf!("Key {}", "Taste {}", feder_win::keys::key_label(f[3])),
            0x03..=0x05 => tr!("Macro", "Makro").into(),
            0x0E => tr!("Wheel tilt", "Mausrad seitlich").into(),
            _ => tr!("Custom assignment", "Eigene Belegung").into(),
        },
    }
}

/// Editor kind and choice index of an action.
pub fn kind_and_choice(action: Action) -> (i32, i32) {
    let pos = |found: Option<usize>| found.map_or(-1, |i| i as i32);
    match action {
        Action::Key { .. } => (KIND_KEY, -1),
        Action::Mouse(b) => (KIND_MOUSE, pos(MOUSE_CHOICES.iter().position(|&c| c == b))),
        Action::Dpi(d) => (KIND_DPI, pos(DPI_CHOICES.iter().position(|&c| c == d))),
        Action::Media(u) => (KIND_MEDIA, pos(MEDIA_CHOICES.iter().position(|&c| c == u))),
        Action::HyperShift => (KIND_HYPERSHIFT, -1),
        Action::Disabled => (KIND_OFF, -1),
        Action::Other(_) => (KIND_OTHER, -1),
    }
}

/// The action for a choice within a kind (`None` for kinds without choices).
pub fn action_for(kind: i32, choice: usize) -> Option<Action> {
    match kind {
        KIND_MOUSE => MOUSE_CHOICES.get(choice).map(|&b| Action::Mouse(b)),
        KIND_DPI => DPI_CHOICES.get(choice).map(|&d| Action::Dpi(d)),
        KIND_MEDIA => MEDIA_CHOICES.get(choice).map(|&u| Action::Media(u)),
        KIND_HYPERSHIFT => Some(Action::HyperShift),
        KIND_OFF => Some(Action::Disabled),
        _ => None,
    }
}

/// HID usage of a non-printable key as Slint reports it in `KeyEvent.text`.
fn special_usage(c: char) -> Option<u8> {
    let code = c as u32;
    Some(match code {
        0x08 => 0x2A,
        0x09 => 0x2B,
        0x0A | 0x0D => 0x28,
        0x1B => 0x29,
        0x7F => 0x4C,
        0x20 => 0x2C,
        0xF700 => 0x52,
        0xF701 => 0x51,
        0xF702 => 0x50,
        0xF703 => 0x4F,
        0xF704..=0xF70F => 0x3A + (code - 0xF704) as u8,
        0xF710..=0xF71B => 0x68 + (code - 0xF710) as u8,
        0xF727 => 0x49,
        0xF729 => 0x4A,
        0xF72B => 0x4D,
        0xF72C => 0x4B,
        0xF72D => 0x4E,
        0xF72F => 0x47,
        0xF730 => 0x48,
        0xF731 => 0x46,
        0xF735 => 0x65,
        _ => return None,
    })
}

/// A key assignment from a key press in the recorder. Modifier keys alone
/// return `None` (the recorder waits for the actual key).
pub fn recorded_key(text: &str, ctrl: bool, shift: bool, alt: bool, meta: bool) -> Option<Action> {
    let c = text.chars().next()?;
    if (0x10..=0x18).contains(&(c as u32)) {
        return None;
    }
    let (usage, char_mods) = match special_usage(c) {
        Some(u) => (u, 0),
        None => {
            // With Ctrl held, letters may arrive as control characters.
            let c = match c as u32 {
                1..=26 if ctrl => char::from(b'a' + (c as u8) - 1),
                _ => c,
            };
            feder_win::keys::usage_for_char(c)?
        }
    };
    let mut modifiers = char_mods;
    if ctrl {
        modifiers |= mods::CTRL;
    }
    if shift {
        modifiers |= mods::SHIFT;
    }
    if alt {
        modifiers |= mods::ALT;
    }
    if meta {
        modifiers |= mods::WIN;
    }
    Some(Action::Key { modifiers, usage })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(id: u8) -> ButtonInfo {
        ButtonInfo {
            id,
            name: String::new(),
            locked: id == 1,
        }
    }

    #[test]
    fn order_grid_first_left_button_last() {
        let infos: Vec<ButtonInfo> = [0x01, 0x02, 0x03, 0x60, 0x09, 0x0A]
            .into_iter()
            .chain(0x40..=0x4B)
            .map(info)
            .collect();
        let (all, grid) = ordered(&infos);
        assert_eq!(grid, 12);
        assert_eq!(all[0].id, 0x40);
        assert_eq!(all[11].id, 0x4B);
        assert_eq!(all.last().unwrap().id, 0x01);
        assert_eq!(button_name(&all[12]), "Right button");
    }

    #[test]
    fn special_keys_and_kinds() {
        assert_eq!(
            recorded_key("\u{F704}", false, false, false, false),
            Some(Action::Key {
                modifiers: 0,
                usage: 0x3A
            })
        );
        assert_eq!(
            recorded_key("\u{001b}", true, false, false, false),
            Some(Action::Key {
                modifiers: mods::CTRL,
                usage: 0x29
            })
        );
        assert_eq!(
            recorded_key("\u{0011}", true, false, false, false),
            None,
            "Ctrl alone"
        );
        // Digits sit on the same keys in every common layout.
        assert_eq!(
            recorded_key("1", false, false, false, false),
            Some(Action::Key {
                modifiers: 0,
                usage: 0x1E
            })
        );
        assert_eq!(kind_and_choice(Action::Dpi(dpi::CYCLE)), (KIND_DPI, 2));
        assert_eq!(
            action_for(KIND_MEDIA, 0),
            Some(Action::Media(media::PLAY_PAUSE))
        );
        assert_eq!(action_for(KIND_KEY, 0), None);
    }
}
