//! VIA definition files: the JSON a keyboard maker publishes for the VIA
//! app. Feder reads the facts it needs from them: USB IDs, matrix size, key
//! positions, keyboard-specific keycodes and the RGB matrix menu.
//!
//! Key positions use the Keyboard Layout Editor (KLE) format: rows of keys,
//! where an object before a key changes its position (`x`, `y`, `rx`, `ry`)
//! or size (`w`, `h`). VIA puts the matrix position `row,col` in the first
//! legend, a layout option `option,choice` in the fourth and marks rotary
//! encoders with `e` in the tenth. The format was implemented from its
//! public description; no code of the VIA app or KLE was used.

use std::collections::{BTreeMap, HashSet};

use feder_core::KeySlot;
use serde_json::{Map, Value};

use crate::layout::{Layout, Lighting};
use crate::protocol::{CHANNEL_RGB_MATRIX, RGB_BRIGHTNESS, RGB_EFFECT};

/// Largest definition file Feder reads.
pub const MAX_FILE_LEN: u64 = 4 * 1024 * 1024;
/// Largest matrix Feder accepts (the keymap of 4 layers must fit 16-bit
/// offsets with room to spare).
const MAX_MATRIX: u64 = 32;

/// A keyboard described by a VIA definition file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub rows: u8,
    pub cols: u8,
    pub layout: Layout,
}

/// File name under which an imported definition of `vid:pid` is kept.
pub fn file_name(vid: u16, pid: u16) -> String {
    format!("{vid:04x}-{pid:04x}.json")
}

/// USB ID as VIA writes it ("0xFFFE") or as a number.
fn usb_id(v: &Value, what: &str) -> Result<u16, String> {
    match v {
        Value::String(s) => {
            let digits = s
                .strip_prefix("0x")
                .or_else(|| s.strip_prefix("0X"))
                .unwrap_or(s);
            u16::from_str_radix(digits, 16).map_err(|_| format!("{what} `{s}` is not a USB ID"))
        }
        Value::Number(n) => n
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .ok_or_else(|| format!("{what} {n} is not a USB ID")),
        _ => Err(format!("the file has no {what}")),
    }
}

fn number(v: &Value) -> Option<f32> {
    v.as_f64().map(|f| f as f32)
}

/// Matrix position of a VIA key legend, or `None` for keys Feder leaves
/// out: encoders, alternatives of layout options other than the default,
/// and legends without a position.
fn matrix_position(label: &str, rows: u8, cols: u8) -> Result<Option<(u8, u8)>, String> {
    let legends: Vec<&str> = label.split('\n').collect();
    if legends.get(9).is_some_and(|l| l.trim() == "e") {
        return Ok(None);
    }
    if let Some((_, choice)) = legends.get(3).and_then(|l| l.split_once(','))
        && choice.trim() != "0"
    {
        return Ok(None);
    }
    let Some((row, col)) = legends.first().and_then(|l| l.split_once(',')) else {
        return Ok(None);
    };
    let (Ok(row), Ok(col)) = (row.trim().parse::<u8>(), col.trim().parse::<u8>()) else {
        return Ok(None);
    };
    if row >= rows || col >= cols {
        return Err(format!(
            "key `{row},{col}` is outside the {rows}x{cols} matrix"
        ));
    }
    Ok(Some((row, col)))
}

/// Key positions from the KLE rows of `layouts.keymap`.
fn keys(rows_json: &[Value], rows: u8, cols: u8) -> Result<Vec<KeySlot>, String> {
    struct Raw {
        row: u8,
        col: u8,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    }
    let mut raw = Vec::new();
    let mut seen = HashSet::new();
    let (mut y, mut rx, mut ry) = (0.0f32, 0.0f32, 0.0f32);
    for row in rows_json {
        // A leading object holds metadata of the whole layout.
        let Some(items) = row.as_array() else {
            continue;
        };
        let mut x = rx;
        let (mut w, mut h, mut decal) = (1.0f32, 1.0f32, false);
        for item in items {
            match item {
                Value::Object(p) => {
                    let get = |k: &str| p.get(k).and_then(number);
                    if let Some(v) = get("rx") {
                        rx = v;
                        x = rx;
                        y = ry;
                    }
                    if let Some(v) = get("ry") {
                        ry = v;
                        x = rx;
                        y = ry;
                    }
                    x += get("x").unwrap_or(0.0);
                    y += get("y").unwrap_or(0.0);
                    w = get("w").unwrap_or(w);
                    h = get("h").unwrap_or(h);
                    decal |= p.get("d").and_then(Value::as_bool).unwrap_or(false);
                }
                Value::String(label) => {
                    if !decal && let Some((r, c)) = matrix_position(label, rows, cols)? {
                        if !seen.insert((r, c)) {
                            return Err(format!("key `{r},{c}` appears twice"));
                        }
                        if !(0.25..=16.0).contains(&w) || !(0.25..=16.0).contains(&h) {
                            return Err(format!("key `{r},{c}` has an odd size"));
                        }
                        raw.push(Raw {
                            row: r,
                            col: c,
                            x,
                            y,
                            w,
                            h,
                        });
                    }
                    x += w;
                    (w, h, decal) = (1.0, 1.0, false);
                }
                _ => {}
            }
        }
        y += 1.0;
    }
    if raw.is_empty() {
        return Err("the layout has no keys with a matrix position".into());
    }
    // Layout options left out can leave the drawing off its origin.
    let min_x = raw.iter().map(|k| k.x).fold(f32::MAX, f32::min);
    let min_y = raw.iter().map(|k| k.y).fold(f32::MAX, f32::min);
    let q = |v: f32| (v * 4.0).round().clamp(0.0, f32::from(u16::MAX)) as u16;
    Ok(raw
        .into_iter()
        .map(|k| KeySlot {
            row: k.row,
            col: k.col,
            x: q(k.x - min_x),
            y: q(k.y - min_y),
            w: q(k.w).max(1),
            h: q(k.h).max(1),
        })
        .collect())
}

/// "SOLID_COLOR" → "Solid color"; other names stay as they are.
fn effect_name(name: &str) -> String {
    if !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    {
        let lower = name.replace('_', " ").to_lowercase();
        let mut chars = lower.chars();
        chars
            .next()
            .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
            .unwrap_or_default()
    } else {
        name.to_owned()
    }
}

/// The RGB matrix entries (custom channel 3) of the VIA menus.
fn lighting(menus: &Value) -> Option<Lighting> {
    fn walk<'a>(v: &'a Value, found: &mut Vec<&'a Map<String, Value>>) {
        match v {
            Value::Array(items) => items.iter().for_each(|i| walk(i, found)),
            Value::Object(o) => {
                found.push(o);
                if let Some(c) = o.get("content") {
                    walk(c, found);
                }
            }
            _ => {}
        }
    }
    let mut items = Vec::new();
    walk(menus, &mut items);
    let control = |value_id: u8| {
        items.iter().copied().find(|o| {
            o.get("content").and_then(Value::as_array).is_some_and(|c| {
                c.get(1).and_then(Value::as_u64) == Some(u64::from(CHANNEL_RGB_MATRIX))
                    && c.get(2).and_then(Value::as_u64) == Some(u64::from(value_id))
            })
        })
    };
    let effect = control(RGB_EFFECT)?;
    let mut names: BTreeMap<u8, String> = BTreeMap::new();
    for (i, option) in effect.get("options")?.as_array()?.iter().enumerate() {
        let (name, value) = match option {
            Value::String(s) => (s.as_str(), u64::try_from(i).ok()?),
            Value::Array(pair) => (pair.first()?.as_str()?, pair.get(1)?.as_u64()?),
            _ => continue,
        };
        names.insert(u8::try_from(value).ok()?, effect_name(name));
    }
    let last = *names.keys().next_back()?;
    let effects = (0..=last)
        .map(|n| {
            names.get(&n).cloned().unwrap_or_else(|| {
                if n == 0 {
                    "Off".into()
                } else {
                    format!("Effect {n}")
                }
            })
        })
        .collect::<Vec<_>>();
    let max_brightness = control(RGB_BRIGHTNESS)
        .and_then(|o| o.get("options")?.as_array()?.get(1)?.as_u64())
        .map_or(255, |m| u8::try_from(m).unwrap_or(255));
    (effects.len() >= 2 && max_brightness > 0).then_some(Lighting {
        max_brightness,
        effects,
    })
}

/// Reads a VIA definition file.
pub fn parse(text: &str) -> Result<Definition, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not a JSON file: {e}"))?;
    let name = v
        .get("name")
        .and_then(Value::as_str)
        .filter(|n| !n.trim().is_empty())
        .ok_or("the file has no keyboard name")?
        .trim()
        .chars()
        .take(64)
        .collect();
    let vid = usb_id(&v["vendorId"], "vendorId")?;
    let pid = usb_id(&v["productId"], "productId")?;
    let size = |k: &str| {
        v["matrix"][k]
            .as_u64()
            .filter(|n| (1..=MAX_MATRIX).contains(n))
            .map(|n| n as u8)
            .ok_or_else(|| format!("the matrix needs 1 to {MAX_MATRIX} {k}"))
    };
    let (rows, cols) = (size("rows")?, size("cols")?);
    let keymap = v["layouts"]["keymap"]
        .as_array()
        .ok_or("the file has no layouts.keymap")?;
    let keys = keys(keymap, rows, cols)?;
    let custom = v["customKeycodes"]
        .as_array()
        .map(|list| {
            list.iter()
                .enumerate()
                .filter_map(|(i, k)| {
                    let name = ["title", "name", "shortName"]
                        .iter()
                        .find_map(|f| k.get(*f).and_then(Value::as_str))?;
                    Some((u8::try_from(i).ok()?, name.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Definition {
        name,
        vid,
        pid,
        rows,
        cols,
        layout: Layout {
            layers: Vec::new(),
            keys,
            custom,
            lighting: lighting(&v["menus"]),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up 2-row keyboard in the VIA format: an offset, a 2u key, an
    /// ISO-style tall key, a layout option, a decal and an encoder.
    const SAMPLE: &str = r#"{
        "name": "Test Board",
        "vendorId": "0xFEED",
        "productId": "0x0001",
        "matrix": { "rows": 2, "cols": 4 },
        "customKeycodes": [ { "name": "KC_A1", "title": "Profile 1" } ],
        "menus": [ { "label": "Lighting", "content": [ { "label": "Backlight", "content": [
            { "label": "Brightness", "type": "range", "options": [0, 180],
              "content": ["id_qmk_rgb_matrix_brightness", 3, 1] },
            { "label": "Effect", "type": "dropdown",
              "content": ["id_qmk_rgb_matrix_effect", 3, 2],
              "options": [["All Off", 0], ["SOLID_COLOR", 1], ["Rain", 3]] }
        ] } ] } ],
        "layouts": {
            "labels": [ "Split space" ],
            "keymap": [
                [ { "x": 0.5 }, "0,0", { "w": 2 }, "0,1", { "w": 1.25, "h": 2 }, "0,3" ],
                [ { "y": 0.25, "d": true }, "decal", "1,0", "1,1\n\n\n0,0", "1,1\n\n\n0,1",
                  "0\n\n\n\n\n\n\n\n\ne" ]
            ]
        }
    }"#;

    #[test]
    fn a_definition_is_read() {
        let d = parse(SAMPLE).unwrap();
        assert_eq!(d.name, "Test Board");
        assert_eq!((d.vid, d.pid, d.rows, d.cols), (0xFEED, 0x0001, 2, 4));
        let key = |r, c| {
            *d.layout
                .keys
                .iter()
                .find(|k| (k.row, k.col) == (r, c))
                .unwrap()
        };
        assert_eq!(
            d.layout.keys.len(),
            5,
            "decal, option 0,1 and encoder left out"
        );
        // Shifted so the drawing starts at 0.
        assert_eq!((key(0, 0).x, key(0, 0).y), (0, 0));
        assert_eq!((key(0, 1).x, key(0, 1).w), (4, 8));
        assert_eq!((key(0, 3).w, key(0, 3).h), (5, 8));
        // Second row: 1.25 below, after the 1u decal.
        assert_eq!((key(1, 0).x, key(1, 0).y), (2, 5));
        assert_eq!(key(1, 1).x, 6);
        assert_eq!(
            d.layout.custom.get(&0).map(String::as_str),
            Some("Profile 1")
        );
        let light = d.layout.lighting.unwrap();
        assert_eq!(light.max_brightness, 180);
        assert_eq!(
            light.effects,
            ["All Off", "Solid color", "Effect 2", "Rain"]
        );
        assert_eq!(file_name(d.vid, d.pid), "feed-0001.json");
    }

    #[test]
    fn broken_definitions_are_refused() {
        for (text, why) in [
            ("{", "not JSON"),
            (
                r#"{"vendorId":"0x1","productId":"0x2","matrix":{"rows":1,"cols":1},"layouts":{"keymap":[["0,0"]]}}"#,
                "no name",
            ),
            (
                r#"{"name":"x","vendorId":"zz","productId":"0x2","matrix":{"rows":1,"cols":1},"layouts":{"keymap":[["0,0"]]}}"#,
                "bad vendor ID",
            ),
            (
                r#"{"name":"x","vendorId":"0x1","productId":"0x2","matrix":{"rows":0,"cols":1},"layouts":{"keymap":[["0,0"]]}}"#,
                "no rows",
            ),
            (
                r#"{"name":"x","vendorId":"0x1","productId":"0x2","matrix":{"rows":1,"cols":1},"layouts":{"keymap":[["1,0"]]}}"#,
                "outside the matrix",
            ),
            (
                r#"{"name":"x","vendorId":"0x1","productId":"0x2","matrix":{"rows":1,"cols":2},"layouts":{"keymap":[["0,0","0,0"]]}}"#,
                "twice",
            ),
            (
                r#"{"name":"x","vendorId":"0x1","productId":"0x2","matrix":{"rows":1,"cols":1},"layouts":{"keymap":[["a"]]}}"#,
                "no keys",
            ),
        ] {
            assert!(parse(text).is_err(), "{why}");
        }
    }

    #[test]
    fn a_definition_without_lighting_menu_has_none() {
        let text = r#"{"name":"x","vendorId":"0x1","productId":"0x2","matrix":{"rows":1,"cols":1},
            "menus":["qmk_rgb_matrix"],"layouts":{"keymap":[["0,0"]]}}"#;
        assert_eq!(parse(text).unwrap().layout.lighting, None);
    }
}
