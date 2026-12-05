//! Texts and conversions between device data and the window (English and
//! German UI).

use std::path::Path;

use feder_core::write::{Applied, DpiConfig, KeyBacklight, Storage, WritePlan, ZoneLight};
use feder_core::{Capability, DeviceInfo, DeviceKind, DeviceSettings, LightZone};
use feder_core::{tr, trf};

use crate::worker::{PlanText, Tone};
use crate::{buttons, keymap};

/// Hint for headphones, which have no settings yet.
pub fn headset_text() -> &'static str {
    tr!(
        "Feder has no settings for headphones yet. It reads the battery level from Windows without connecting to the device; noise cancelling and an equaliser will follow in a later version.",
        "Für Kopfhörer hat Feder noch keine Einstellungen. Den Akkustand liest Feder von Windows, ohne Verbindung zum Gerät; Geräuschunterdrückung und Equalizer kommen in einer späteren Version."
    )
}

/// Hint for a device that is asleep or switched off.
pub fn asleep_text(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Keyboard => tr!(
            "The keyboard is asleep or switched off. Press a key and Feder will read it automatically.",
            "Die Tastatur schläft oder ist ausgeschaltet. Drück eine Taste – Feder liest sie dann von selbst."
        ),
        DeviceKind::Mouse => tr!(
            "The mouse is asleep or switched off. Move it briefly and Feder will read it automatically.",
            "Die Maus schläft oder ist ausgeschaltet. Beweg sie kurz – Feder liest sie dann von selbst."
        ),
        _ => tr!(
            "The device is asleep or switched off. Wake it up and Feder will read it automatically.",
            "Das Gerät schläft oder ist ausgeschaltet. Weck es kurz auf – Feder liest es dann von selbst."
        ),
    }
}

/// Keyboard backlight choices; the index is the edit mode.
pub fn backlight_modes() -> [&'static str; 3] {
    [
        tr!("Off", "Aus"),
        tr!("Automatic", "Automatisch"),
        tr!("Fixed level", "Feste Stufe"),
    ]
}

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
        (false, _) => tr!("off", "aus").into(),
        (true, None) => tr!("automatic", "automatisch").into(),
        (true, Some(l)) => trf!(
            "fixed level {} of {levels}",
            "feste Stufe {} von {levels}",
            l + 1
        ),
    }
}

fn media_keys_text(media: bool) -> &'static str {
    if media {
        tr!("Special functions without Fn", "Sonderfunktionen ohne Fn")
    } else {
        tr!("F1–F12 without Fn", "F1–F12 ohne Fn")
    }
}

/// Effects offered per lighting zone, by effect ID.
pub fn effects() -> [&'static str; 4] {
    [
        tr!("Off", "Aus"),
        tr!("Static", "Statisch"),
        tr!("Breathing", "Atmen"),
        tr!("Spectrum", "Spektrum"),
    ]
}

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

/// Display labels for lighting zones reported by devices.
pub fn zone_label(zone: &str) -> &str {
    match zone {
        "Scroll wheel" => tr!("Scroll wheel", "Mausrad"),
        "Side buttons" => tr!("Side buttons", "Seitentasten"),
        "Logo" => "Logo",
        other => other,
    }
}

fn effect_name(id: u8) -> String {
    match id {
        0..=3 => effects()[usize::from(id)].to_owned(),
        4 => tr!("Wave", "Welle").into(),
        5 => tr!("Reactive", "Reaktiv").into(),
        7 => tr!("Starlight", "Sternenlicht").into(),
        other => trf!("Effect {other}", "Effekt {other}"),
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
            lines.push(trf!(
                "DPI stages: {} → {}",
                "DPI-Stufen: {} → {}",
                stages_text(b),
                stages_text(a)
            ));
        }
        if b.current() != a.current() || b.active != a.active {
            lines.push(trf!(
                "Active stage: {} ({} DPI) → {} ({} DPI)",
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
        lines.push(trf!(
            "Polling rate: {b} Hz → {a} Hz",
            "Abfragerate: {b} Hz → {a} Hz"
        ));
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
            lines.push(trf!(
                "{name} lighting: {} → {}",
                "Beleuchtung {name}: {} → {}",
                light_text(b),
                light_text(a)
            ));
        }
        if b.brightness != a.brightness {
            lines.push(trf!(
                "{name} brightness: {}% → {}%",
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
        let name = infos.iter().find(|i| i.id == a.button).map_or_else(
            || trf!("Button {:#04X}", "Taste {:#04X}", a.button),
            buttons::button_name,
        );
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
        lines.push(trf!(
            "Keyboard backlight: {} → {}",
            "Tastaturbeleuchtung: {} → {}",
            backlight_text(b, levels),
            backlight_text(a, levels)
        ));
    }
    if let (Some(b), Some(a)) = (before.media_keys, after.media_keys)
        && a != b
    {
        lines.push(trf!(
            "F keys: {} → {}",
            "F-Tasten: {} → {}",
            media_keys_text(b),
            media_keys_text(a)
        ));
    }
    if let (Some(b), Some(a)) = (before.rgb, after.rgb) {
        let (effects, max) = capabilities
            .iter()
            .find_map(|c| match c {
                Capability::RgbMatrix {
                    effects,
                    max_brightness,
                } => Some((effects.as_slice(), *max_brightness)),
                _ => None,
            })
            .unwrap_or((&[], 255));
        let effect = |n: u8| {
            effects
                .get(usize::from(n))
                .map_or_else(|| trf!("Effect {n}", "Effekt {n}"), |e| rgb_effect_label(e))
        };
        let pct = |v: u8, of: u8| (u16::from(v) * 100 + u16::from(of) / 2) / u16::from(of.max(1));
        if a.effect != b.effect {
            lines.push(trf!(
                "Lighting: {} → {}",
                "Beleuchtung: {} → {}",
                effect(b.effect),
                effect(a.effect)
            ));
        }
        if a.brightness != b.brightness {
            lines.push(trf!(
                "Brightness: {}% → {}%",
                "Helligkeit: {} % → {} %",
                pct(b.brightness, max),
                pct(a.brightness, max)
            ));
        }
        if a.speed != b.speed {
            lines.push(trf!(
                "Speed: {}% → {}%",
                "Tempo: {} % → {} %",
                pct(b.speed, 255),
                pct(a.speed, 255)
            ));
        }
        if (a.hue, a.saturation) != (b.hue, b.saturation) {
            lines.push(trf!(
                "Colour: {} → {}",
                "Farbe: {} → {}",
                rgb_color_text(b.hue, b.saturation),
                rgb_color_text(a.hue, a.saturation)
            ));
        }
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
            let layer = cap.layer_name(layer);
            lines.push(trf!(
                "{layer} · Key “{base}”: {} → {}",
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
        Storage::Volatile => tr!(
            "The values apply until the device is switched off.",
            "Die Werte gelten bis zum Ausschalten des Geräts."
        ),
        Storage::Persistent => match info.kind {
            DeviceKind::Mouse => tr!(
                "The mouse stores the values itself and keeps them even when switched off or used on another PC.",
                "Die Maus speichert die Werte selbst und behält sie auch nach dem Ausschalten und an anderen PCs."
            ),
            DeviceKind::Keyboard => tr!(
                "The keyboard stores the values itself and keeps them even when switched off.",
                "Die Tastatur speichert die Werte selbst und behält sie auch nach dem Ausschalten."
            ),
            _ => tr!(
                "The device stores the values itself and keeps them even when switched off.",
                "Das Gerät speichert die Werte selbst und behält sie auch nach dem Ausschalten."
            ),
        },
        Storage::Flash => tr!(
            "The onboard profile in the mouse's flash memory will be rewritten. The values then apply on any PC, even without Feder.",
            "Das Onboard-Profil im Flash-Speicher der Maus wird neu geschrieben. Die Werte gelten danach an jedem PC, auch ohne Feder."
        ),
    };
    let device_dir = backup_dir.join(info.db_id.unwrap_or(&info.name));
    PlanText {
        title,
        changes: changes(&plan.before, &plan.after, capabilities),
        storage: storage.into(),
        flash: plan.storage == Storage::Flash,
        backup: trf!(
            "Feder first backs up the current values to {}. “Undo last change” brings them back.",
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
            trf!(
                "Written and read back: the device reports the new values. Backup: {backup}",
                "Geschrieben und zurückgelesen: Das Gerät meldet die neuen Werte. Sicherung: {backup}"
            ),
            Tone::Success,
        ),
        Ok(read) => {
            let differs = changes(&plan.after, read, capabilities).join("; ");
            (
                trf!(
                    "Written, but the device reports different values ({differs}). You can write the old values back with “Undo last change”.",
                    "Geschrieben, aber das Gerät meldet andere Werte ({differs}). Die alten Werte lassen sich mit „Letzte Änderung rückgängig“ zurückschreiben."
                ),
                Tone::Warning,
            )
        }
        Err(e) => (
            trf!(
                "Writing failed: {e}. You can write the old values back with “Undo last change”.",
                "Schreiben fehlgeschlagen: {e}. Die alten Werte lassen sich mit „Letzte Änderung rückgängig“ zurückschreiben."
            ),
            Tone::Error,
        ),
    }
}

/// "Last backup: 2026-11-27, 15:40 UTC" from an RFC 3339 UTC stamp.
pub fn backup_label(created: &str) -> String {
    let (date, time) = created.split_once('T').unwrap_or((created, ""));
    let mut parts = date.split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
        return trf!("Last backup: {created}", "Letzte Sicherung: {created}");
    };
    let hm: String = time.chars().take(5).collect();
    trf!(
        "Last backup: {y}-{m}-{d}, {hm} UTC",
        "Letzte Sicherung vom {d}.{m}.{y}, {hm} UTC"
    )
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
            let effect = if usize::from(l.effect) < effects().len() {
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
/// [`backlight_modes`]), level (1-based, for "Fixed level") and F-key mode.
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
        // And the keymap editor and the RGB card.
        keymap: current.keymap.clone(),
        rgb: current.rgb,
    }
}

/// Display name of an RGB matrix effect (the layout files name them in
/// American English).
pub fn rgb_effect_label(name: &str) -> String {
    match name {
        "Off" => tr!("Off", "Aus"),
        "Solid color" => tr!("Solid colour", "Einfarbig"),
        "Breathing" => tr!("Breathing", "Atmen"),
        "Color cycle" => tr!("Colour cycle", "Farbwechsel"),
        "Color wave left to right" => tr!("Colour wave left to right", "Farbwelle links → rechts"),
        "Color wave top to bottom" => tr!("Colour wave top to bottom", "Farbwelle oben → unten"),
        "Rainbow chevron" => tr!("Rainbow chevron", "Regenbogen-Pfeile"),
        "Color rings outward" => tr!("Colour rings outward", "Farbringe nach außen"),
        "Color rings outward, dual" => tr!("Colour rings outward, dual", "Farbringe doppelt"),
        "Pinwheel" => tr!("Pinwheel", "Windrad"),
        "Spiral" => tr!("Spiral", "Spirale"),
        "Dual beacon" => tr!("Dual beacon", "Doppel-Leuchtturm"),
        "Rainbow beacon" => tr!("Rainbow beacon", "Regenbogen-Leuchtturm"),
        "Raindrops" => tr!("Raindrops", "Regentropfen"),
        "Typing heatmap" => tr!("Typing heatmap", "Tipp-Wärmebild"),
        "Reactive, simple" => tr!("Reactive, simple", "Reaktiv, einfach"),
        "Reactive" => tr!("Reactive", "Reaktiv"),
        "Reactive nexus" => tr!("Reactive nexus", "Reaktiv, Kreuz"),
        "Multisplash" => tr!("Multisplash", "Mehrfach-Spritzer"),
        other => other,
    }
    .to_owned()
}

/// Screen colour of an RGB matrix hue and saturation (0-255 each) at full
/// brightness.
pub fn hue_sat_to_rgb(hue: u8, saturation: u8) -> [u8; 3] {
    let h = f32::from(hue) / 255.0 * 6.0;
    let s = f32::from(saturation) / 255.0;
    let sector = (h.floor() as i32).rem_euclid(6);
    let f = h - h.floor();
    let (p, q, t) = (1.0 - s, 1.0 - s * f, 1.0 - s * (1.0 - f));
    let (r, g, b) = match sector {
        0 => (1.0, t, p),
        1 => (q, 1.0, p),
        2 => (p, 1.0, t),
        3 => (p, q, 1.0),
        4 => (t, p, 1.0),
        _ => (1.0, p, q),
    };
    [r, g, b].map(|v: f32| (v * 255.0).round() as u8)
}

/// Hue and saturation (0-255 each) of a screen colour; its brightness is
/// the card's own slider.
pub fn rgb_to_hue_sat([r, g, b]: [u8; 3]) -> (u8, u8) {
    let (r, g, b) = (f32::from(r), f32::from(g), f32::from(b));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    if max == 0.0 {
        return (0, 0);
    }
    let d = max - min;
    let saturation = d / max;
    let hue = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (
        ((hue / 6.0 * 255.0).round() as u16 % 256) as u8,
        (saturation * 255.0).round() as u8,
    )
}

fn rgb_color_text(hue: u8, saturation: u8) -> String {
    trf!(
        "Hue {}°, saturation {}%",
        "Farbton {}°, Sättigung {} %",
        (u16::from(hue) * 360 + 127) / 255,
        percent(saturation)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_colours_round_trip() {
        for (h, s) in [(0, 255), (71, 1), (85, 255), (170, 128), (0, 0), (254, 200)] {
            let (h2, s2) = rgb_to_hue_sat(hue_sat_to_rgb(h, s));
            assert!(s2.abs_diff(s) <= 1, "{h} {s} -> {h2} {s2}");
            if s > 20 {
                assert!(
                    h2.abs_diff(h) <= 1 || h2.abs_diff(h) >= 254,
                    "{h} {s} -> {h2}"
                );
            }
        }
        assert_eq!(hue_sat_to_rgb(0, 255), [255, 0, 0]);
        assert_eq!(rgb_to_hue_sat([255, 0, 0]), (0, 255));
        assert_eq!(rgb_effect_label("Solid color"), "Solid colour");
        assert_eq!(rgb_effect_label("Something new"), "Something new");
    }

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
                "DPI stages: 400 · 800 · 1600 → 400 · 1200",
                "Active stage: 3 (1600 DPI) → 2 (1200 DPI)",
                "Polling rate: 1000 Hz → 500 Hz",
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
                "Scroll wheel lighting: Spectrum → Static #FF0000",
                "Scroll wheel brightness: 66% → 100%",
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
            "Last backup: 2026-11-27, 15:40 UTC"
        );
    }
}
