//! Texts and conversions between device data and the window (German UI).

use std::path::Path;

use feder_core::write::{Applied, DpiConfig, KeyBacklight, Storage, WritePlan, ZoneLight};
use feder_core::{Capability, DeviceInfo, DeviceKind, DeviceSettings, LightZone};

use crate::worker::{PlanText, Tone};
use crate::{buttons, keymap};

/// Hint for a device that is asleep or switched off.
pub fn asleep_text(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Keyboard => {
            "Die Tastatur schläft oder ist ausgeschaltet. Drück eine Taste – Feder liest sie dann von selbst."
        }
        DeviceKind::Mouse => {
            "Die Maus schläft oder ist ausgeschaltet. Beweg sie kurz – Feder liest sie dann von selbst."
        }
        _ => {
            "Das Gerät schläft oder ist ausgeschaltet. Weck es kurz auf – Feder liest es dann von selbst."
        }
    }
}

/// Keyboard backlight choices; the index is the edit mode.
pub const BACKLIGHT_MODES: [&str; 3] = ["Aus", "Automatisch", "Feste Stufe"];

/// Number of backlight levels of a keyboard (0: no backlight).
pub fn backlight_levels(capabilities: &[Capability]) -> u8 {
    capabilities
        .iter()
        .find_map(|c| match c {
            Capability::Backlight { levels } => Some(*levels),
            _ => None,
        })
        .unwrap_or(0)
}

fn backlight_text(light: &KeyBacklight, levels: u8) -> String {
    match (light.on, light.level) {
        (false, _) => "aus".into(),
        (true, None) => "automatisch".into(),
        (true, Some(l)) => format!("feste Stufe {} von {levels}", l + 1),
    }
}

fn media_keys_text(media: bool) -> &'static str {
    if media {
        "Sonderfunktionen ohne Fn"
    } else {
        "F1–F12 ohne Fn"
    }
}

/// Effects offered per lighting zone, by effect ID.
pub const EFFECTS: [&str; 4] = ["Aus", "Statisch", "Atmen", "Spektrum"];

/// Colour palette of the lighting card: saturated colours, because LEDs
/// mix every non-zero channel in (a pastel red glows pink).
pub const PALETTE: [[u8; 3]; 8] = [
    [0xFF, 0x00, 0x00],
    [0xFF, 0x80, 0x00],
    [0xFF, 0xE0, 0x00],
    [0x00, 0xFF, 0x00],
    [0x00, 0xFF, 0xFF],
    [0x00, 0x60, 0xFF],
    [0xA0, 0x00, 0xFF],
    [0xFF, 0xFF, 0xFF],
];

/// Gamma of screen colours (sRGB, approximated).
const GAMMA: f32 = 2.2;

/// Screen colour to LED drive values. LEDs shine linearly, so without this
/// a screen red like #FF4D4F glows light pink on the mouse.
pub fn to_led(color: [u8; 3]) -> [u8; 3] {
    color.map(|v| ((f32::from(v) / 255.0).powf(GAMMA) * 255.0).round() as u8)
}

/// LED drive values to the screen colour shown in the window. Colours of
/// the palette are recognised exactly.
pub fn to_screen(led: [u8; 3]) -> [u8; 3] {
    if let Some(&c) = PALETTE.iter().find(|&&c| to_led(c) == led) {
        return c;
    }
    led.map(|v| ((f32::from(v) / 255.0).powf(1.0 / GAMMA) * 255.0).round() as u8)
}

/// German labels for lighting zones reported by devices.
pub fn zone_label(zone: &str) -> &str {
    match zone {
        "Scroll wheel" => "Mausrad",
        "Side buttons" => "Seitentasten",
        "Logo" => "Logo",
        other => other,
    }
}

fn effect_name(id: u8) -> String {
    match id {
        0..=3 => EFFECTS[usize::from(id)].to_owned(),
        4 => "Welle".into(),
        5 => "Reaktiv".into(),
        7 => "Sternenlicht".into(),
        other => format!("Effekt {other}"),
    }
}

/// Brightness 0-255 as percent.
pub fn percent(level: u8) -> u8 {
    ((u16::from(level) * 100 + 127) / 255) as u8
}

fn light_text(light: &ZoneLight) -> String {
    let mut s = effect_name(light.effect);
    if matches!(light.effect, ZoneLight::STATIC | ZoneLight::BREATHING)
        && let Some([r, g, b]) = light.colors.first()
    {
        s.push_str(&format!(" #{r:02X}{g:02X}{b:02X}"));
    }
    s
}

fn zones(capabilities: &[Capability]) -> &[LightZone] {
    capabilities
        .iter()
        .find_map(|c| match c {
            Capability::Lighting { zones } => Some(zones.as_slice()),
            _ => None,
        })
        .unwrap_or(&[])
}

/// "400 · 800 · 1600"
fn stages_text(dpi: &DpiConfig) -> String {
    dpi.stages
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The changes of a plan, one line each.
pub fn changes(
    before: &DeviceSettings,
    after: &DeviceSettings,
    capabilities: &[Capability],
) -> Vec<String> {
    let mut lines = Vec::new();
    if let (Some(b), Some(a)) = (&before.dpi, &after.dpi) {
        if b.stages != a.stages {
            lines.push(format!(
                "DPI-Stufen: {} → {}",
                stages_text(b),
                stages_text(a)
            ));
        }
        if b.current() != a.current() || b.active != a.active {
            lines.push(format!(
                "Aktive Stufe: {} ({} DPI) → {} ({} DPI)",
                b.active + 1,
                b.current().unwrap_or(0),
                a.active + 1,
                a.current().unwrap_or(0)
            ));
        }
    }
    if let (Some(b), Some(a)) = (before.polling_hz, after.polling_hz)
        && a != b
    {
        lines.push(format!("Abfragerate: {b} Hz → {a} Hz"));
    }
    let zones = zones(capabilities);
    for a in &after.lighting {
        let Some(b) = before.lighting.iter().find(|l| l.zone == a.zone) else {
            continue;
        };
        let name = zones
            .iter()
            .find(|z| z.id == a.zone)
            .map_or("Zone", |z| zone_label(&z.name));
        if (b.effect, &b.colors) != (a.effect, &a.colors) {
            lines.push(format!(
                "Beleuchtung {name}: {} → {}",
                light_text(b),
                light_text(a)
            ));
        }
        if b.brightness != a.brightness {
            lines.push(format!(
                "Helligkeit {name}: {} % → {} %",
                percent(b.brightness),
                percent(a.brightness)
            ));
        }
    }
    let infos = capabilities
        .iter()
        .find_map(|c| match c {
            Capability::ButtonRemap { buttons, .. } => Some(buttons.as_slice()),
            _ => None,
        })
        .unwrap_or(&[]);
    for a in &after.buttons {
        let Some(b) = before
            .buttons
            .iter()
            .find(|b| b.button == a.button && b.layer == a.layer)
        else {
            continue;
        };
        if b.function == a.function {
            continue;
        }
        let name = infos
            .iter()
            .find(|i| i.id == a.button)
            .map_or_else(|| format!("Taste {:#04X}", a.button), buttons::button_name);
        let layer = if a.layer == 0 { "" } else { " (HyperShift)" };
        lines.push(format!(
            "{name}{layer}: {} → {}",
            buttons::action_label(b.action()),
            buttons::action_label(a.action())
        ));
    }
    if let (Some(b), Some(a)) = (&before.backlight, &after.backlight)
        && a != b
    {
        let levels = backlight_levels(capabilities);
        lines.push(format!(
            "Tastaturbeleuchtung: {} → {}",
            backlight_text(b, levels),
            backlight_text(a, levels)
        ));
    }
    if let (Some(b), Some(a)) = (before.media_keys, after.media_keys)
        && a != b
    {
        lines.push(format!(
            "F-Tasten: {} → {}",
            media_keys_text(b),
            media_keys_text(a)
        ));
    }
    if let Some(cap) = keymap::KeymapCap::find(capabilities)
        && before.keymap.len() == after.keymap.len()
    {
        for (i, (&b, &a)) in before.keymap.iter().zip(&after.keymap).enumerate() {
            if a == b {
                continue;
            }
            let (layer, row, col) = cap.position(i);
            let base = before
                .keymap
                .get(cap.index(0, row, col))
                .map_or_else(String::new, |&c| cap.label(c, false));
            let layer = cap
                .layers
                .get(layer)
                .cloned()
                .unwrap_or_else(|| format!("Ebene {layer}"));
            lines.push(format!(
                "{layer} · Taste „{base}“: {} → {}",
                cap.label(b, false),
                cap.label(a, false)
            ));
        }
    }
    lines
}

/// Words a plan for the confirmation dialog.
pub fn plan_text(
    plan: &WritePlan,
    info: &DeviceInfo,
    capabilities: &[Capability],
    backup_dir: &Path,
    title: String,
) -> PlanText {
    let storage = match plan.storage {
        Storage::Volatile => "Die Werte gelten bis zum Ausschalten des Geräts.",
        Storage::Persistent => match info.kind {
            DeviceKind::Mouse => {
                "Die Maus speichert die Werte selbst und behält sie auch nach dem Ausschalten und an anderen PCs."
            }
            DeviceKind::Keyboard => {
                "Die Tastatur speichert die Werte selbst und behält sie auch nach dem Ausschalten."
            }
            _ => "Das Gerät speichert die Werte selbst und behält sie auch nach dem Ausschalten.",
        },
        Storage::Flash => {
            "Das Onboard-Profil im Flash-Speicher der Maus wird neu geschrieben. Die Werte gelten danach an jedem PC, auch ohne Feder."
        }
    };
    let device_dir = backup_dir.join(info.db_id.unwrap_or(&info.name));
    PlanText {
        title,
        changes: changes(&plan.before, &plan.after, capabilities),
        storage: storage.into(),
        flash: plan.storage == Storage::Flash,
        backup: format!(
            "Vorher sichert Feder die aktuellen Werte in {}. Mit „Letzte Änderung rückgängig“ kommen sie zurück.",
            device_dir.display()
        ),
        notes: plan.notes.clone(),
        steps: plan
            .steps
            .iter()
            .map(|s| (s.label.clone(), s.short_hex()))
            .collect(),
    }
}

/// Result line after a write.
pub fn outcome_text(
    applied: &Applied,
    plan: &WritePlan,
    capabilities: &[Capability],
) -> (String, Tone) {
    let backup = applied.backup.display();
    match &applied.outcome {
        Ok(_) if applied.verified(plan) => (
            format!(
                "Geschrieben und zurückgelesen: Das Gerät meldet die neuen Werte. Sicherung: {backup}"
            ),
            Tone::Success,
        ),
        Ok(read) => {
            let differs = changes(&plan.after, read, capabilities).join("; ");
            (
                format!(
                    "Geschrieben, aber das Gerät meldet andere Werte ({differs}). Die alten Werte lassen sich mit „Letzte Änderung rückgängig“ zurückschreiben."
                ),
                Tone::Warning,
            )
        }
        Err(e) => (
            format!(
                "Schreiben fehlgeschlagen: {e}. Die alten Werte lassen sich mit „Letzte Änderung rückgängig“ zurückschreiben."
            ),
            Tone::Error,
        ),
    }
}

/// "27.11.2026, 15:40 UTC" from an RFC 3339 UTC stamp.
pub fn backup_label(created: &str) -> String {
    let (date, time) = created.split_once('T').unwrap_or((created, ""));
    let mut parts = date.split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
        return format!("Letzte Sicherung: {created}");
    };
    let hm: String = time.chars().take(5).collect();
    format!("Letzte Sicherung vom {d}.{m}.{y}, {hm} UTC")
}

/// Polling rates a device offers.
pub fn rates(capabilities: &[Capability]) -> Vec<u16> {
    capabilities
        .iter()
        .find_map(|c| match c {
            Capability::PollingRate { rates_hz } => Some(rates_hz.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Edit state of one lighting zone: effect index (-1: an effect Feder does
/// not offer), colour, brightness in percent.
pub type LightEdit = (i32, [u8; 3], f32);

/// Values for the window's edit properties: stages, active stage, rate
/// index and the lighting zones.
pub fn edit_state(
    settings: &DeviceSettings,
    capabilities: &[Capability],
) -> (Vec<f32>, i32, i32, Vec<LightEdit>) {
    let (stages, active) = settings.dpi.as_ref().map_or((Vec::new(), 0), |d| {
        (
            d.stages.iter().map(|&v| v as f32).collect(),
            d.active as i32,
        )
    });
    let polling = settings
        .polling_hz
        .and_then(|hz| rates(capabilities).iter().position(|&r| r == hz))
        .map_or(-1, |i| i as i32);
    let lights = settings
        .lighting
        .iter()
        .map(|l| {
            let effect = if usize::from(l.effect) < EFFECTS.len() {
                i32::from(l.effect)
            } else {
                -1
            };
            let color = l
                .colors
                .first()
                .map_or([0xFF, 0xFF, 0xFF], |&c| to_screen(c));
            (effect, color, f32::from(percent(l.brightness)))
        })
        .collect();
    (stages, active, polling, lights)
}

/// Edit state of a keyboard: backlight mode (index into
/// [`BACKLIGHT_MODES`]), level (1-based, for "Feste Stufe") and F-key mode.
pub fn keyboard_edit(settings: &DeviceSettings, capabilities: &[Capability]) -> (i32, f32, bool) {
    let levels = backlight_levels(capabilities).max(1);
    let (mode, level) = match settings.backlight {
        Some(KeyBacklight { on: false, level }) => (0, level),
        Some(KeyBacklight { level: None, .. }) | None => (1, None),
        Some(KeyBacklight { level, .. }) => (2, level),
    };
    let level = level.map_or(f32::from(levels.div_ceil(2)), |l| f32::from(l) + 1.0);
    (mode, level, settings.media_keys.unwrap_or(true))
}

/// Backlight and F-key mode from the edit state. Untouched settings stay
/// exactly as read.
pub fn keyboard_wanted(
    mode: i32,
    level: f32,
    media_keys: bool,
    current: &DeviceSettings,
) -> (Option<KeyBacklight>, Option<bool>) {
    let backlight = current.backlight.map(|cur| match mode {
        0 => KeyBacklight { on: false, ..cur },
        1 => KeyBacklight {
            on: true,
            level: None,
        },
        2 => KeyBacklight {
            on: true,
            level: Some((level.round().max(1.0) as u8) - 1),
        },
        _ => cur,
    });
    (backlight, current.media_keys.map(|_| media_keys))
}

/// One lighting zone from its edit state. Unchanged parts keep the bytes
/// the device reported, so nothing is written that the user did not touch.
fn light_wanted(current: &ZoneLight, rgb: bool, edit: LightEdit) -> ZoneLight {
    let (effect, color, level) = edit;
    let level = level.round().clamp(0.0, 100.0);
    let brightness = if f32::from(percent(current.brightness)) == level {
        current.brightness
    } else {
        (level * 255.0 / 100.0).round() as u8
    };
    let Ok(effect) = u8::try_from(effect) else {
        return ZoneLight {
            brightness,
            ..current.clone()
        };
    };
    let color = match current.colors.first().copied() {
        // Single-colour LEDs and untouched colours keep their exact bytes.
        Some(c) if !rgb || to_screen(c) == color => c,
        None if !rgb => [0x00, 0xFF, 0x00],
        _ => to_led(color),
    };
    let colors = match effect {
        ZoneLight::STATIC | ZoneLight::BREATHING => vec![color],
        _ => Vec::new(),
    };
    if effect == current.effect && colors == current.colors {
        return ZoneLight {
            brightness,
            ..current.clone()
        };
    }
    // Flags as the devices report them: static 0, breathing = colour count,
    // spectrum 1 (read from a Naga X), off 0. The rate byte is kept.
    let flags = match effect {
        ZoneLight::BREATHING => 1,
        ZoneLight::SPECTRUM => 1,
        _ => 0,
    };
    ZoneLight {
        zone: current.zone,
        brightness,
        effect,
        flags,
        rate: current.rate,
        colors,
    }
}

/// Settings from the window's edit properties.
pub fn wanted(
    stages: &[f32],
    active: i32,
    polling: i32,
    lights: &[LightEdit],
    current: &DeviceSettings,
    capabilities: &[Capability],
) -> DeviceSettings {
    let dpi = current.dpi.as_ref().map(|_| DpiConfig {
        stages: stages.iter().map(|&v| v.round().max(0.0) as u32).collect(),
        active: usize::try_from(active).unwrap_or(0),
    });
    let polling_hz = usize::try_from(polling)
        .ok()
        .and_then(|i| rates(capabilities).get(i).copied())
        .or(current.polling_hz);
    let zones = zones(capabilities);
    let lighting = current
        .lighting
        .iter()
        .enumerate()
        .map(|(i, cur)| {
            let rgb = zones.iter().any(|z| z.id == cur.zone && z.rgb);
            lights
                .get(i)
                .map_or_else(|| cur.clone(), |&edit| light_wanted(cur, rgb, edit))
        })
        .collect();
    DeviceSettings {
        dpi,
        polling_hz,
        lighting,
        // The button editor fills these in (see the controller).
        buttons: current.buttons.clone(),
        // So do the keyboard cards.
        backlight: current.backlight,
        media_keys: current.media_keys,
        // And the keymap editor.
        keymap: current.keymap.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(stages: &[u32], active: usize, hz: u16) -> DeviceSettings {
        DeviceSettings {
            dpi: Some(DpiConfig {
                stages: stages.to_vec(),
                active,
            }),
            polling_hz: Some(hz),
            lighting: Vec::new(),
            buttons: Vec::new(),
            ..DeviceSettings::default()
        }
    }

    fn spectrum(zone: u8) -> ZoneLight {
        ZoneLight {
            zone,
            brightness: 0xA8,
            effect: ZoneLight::SPECTRUM,
            flags: 1,
            rate: 0x28,
            colors: Vec::new(),
        }
    }

    fn caps() -> Vec<Capability> {
        vec![
            Capability::PollingRate {
                rates_hz: vec![125, 500, 1000],
            },
            Capability::Lighting {
                zones: vec![LightZone {
                    id: 0x01,
                    name: "Scroll wheel".into(),
                    rgb: true,
                }],
            },
        ]
    }

    #[test]
    fn change_lines() {
        let lines = changes(
            &settings(&[400, 800, 1600], 2, 1000),
            &settings(&[400, 1200], 1, 500),
            &[],
        );
        assert_eq!(
            lines,
            [
                "DPI-Stufen: 400 · 800 · 1600 → 400 · 1200",
                "Aktive Stufe: 3 (1600 DPI) → 2 (1200 DPI)",
                "Abfragerate: 1000 Hz → 500 Hz",
            ]
        );
        assert!(changes(&settings(&[400], 0, 500), &settings(&[400], 0, 500), &[]).is_empty());
    }

    #[test]
    fn edit_round_trip_keeps_everything() {
        let caps = caps();
        let mut s = settings(&[400, 800, 1600], 2, 500);
        s.lighting = vec![spectrum(0x01)];
        let (stages, active, polling, lights) = edit_state(&s, &caps);
        assert_eq!((stages.len(), active, polling), (3, 2, 1));
        assert_eq!(lights, [(3, [0xFF, 0xFF, 0xFF], 66.0)]);
        assert_eq!(wanted(&stages, active, polling, &lights, &s, &caps), s);
    }

    #[test]
    fn lighting_edits() {
        let caps = caps();
        let mut s = settings(&[800], 0, 1000);
        s.lighting = vec![spectrum(0x01)];
        let red = [(1, [0xFF, 0x00, 0x00], 100.0)];
        let w = wanted(&[800.0], 0, 2, &red, &s, &caps);
        let light = &w.lighting[0];
        assert_eq!(
            (light.effect, light.flags, light.rate),
            (ZoneLight::STATIC, 0, 0x28)
        );
        assert_eq!(
            (light.brightness, light.colors.clone()),
            (0xFF, vec![[0xFF, 0, 0]])
        );
        assert_eq!(
            changes(&s, &w, &caps),
            [
                "Beleuchtung Mausrad: Spektrum → Statisch #FF0000",
                "Helligkeit Mausrad: 66 % → 100 %",
            ]
        );
        // A pastel screen colour is darkened for the LED.
        assert_eq!(to_led([0xFF, 0x4D, 0x4F]), [0xFF, 0x12, 0x13]);
        // Palette colours are recognised again, without drift.
        let orange = [(1, PALETTE[1], 100.0)];
        let w = wanted(&[800.0], 0, 2, &orange, &s, &caps);
        assert_eq!(w.lighting[0].colors, vec![to_led(PALETTE[1])]);
        let (_, _, _, lights) = edit_state(&w, &caps);
        assert_eq!(lights[0].1, PALETTE[1]);
        assert_eq!(wanted(&[800.0], 0, 2, &lights, &w, &caps), w, "no drift");
    }

    #[test]
    fn backup_labels() {
        assert_eq!(
            backup_label("2026-11-27T15:40:12Z"),
            "Letzte Sicherung vom 27.11.2026, 15:40 UTC"
        );
    }
}
