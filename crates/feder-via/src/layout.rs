//! Physical keyboard layouts: where each matrix position sits in the drawing.
//!
//! Feder ships its own layout files (`crates/feder-via/layouts/*.toml`,
//! named after the device database ID). The format is described in the
//! files themselves.

use std::collections::{BTreeMap, HashSet};

use feder_core::KeySlot;
use serde::Deserialize;

/// A keyboard layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// Layer names in layer order.
    pub layers: Vec<String>,
    pub keys: Vec<KeySlot>,
    /// Names of keyboard-specific keycodes, by number.
    pub custom: BTreeMap<u8, String>,
    /// RGB matrix lighting, if the keyboard has it.
    pub lighting: Option<Lighting>,
}

/// RGB matrix lighting of a layout.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lighting {
    pub max_brightness: u8,
    /// English effect names; the index is the effect number, 0 = off.
    pub effects: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLayout {
    #[serde(default)]
    layers: Vec<String>,
    row: Vec<RawRow>,
    #[serde(default)]
    custom: BTreeMap<String, String>,
    lighting: Option<Lighting>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRow {
    y: f32,
    keys: Vec<String>,
}

/// Quarter units from key units; `None` unless it is a multiple of 0.25.
fn quarters(units: f32) -> Option<u16> {
    let q = units * 4.0;
    ((0.0..=f32::from(u16::MAX)).contains(&q) && (q - q.round()).abs() < 1e-3)
        .then(|| q.round() as u16)
}

/// Parses one key: `row,col[@x][*w]`.
fn parse_key(s: &str) -> Result<(u8, u8, Option<f32>, f32), String> {
    let (rest, width) = match s.split_once('*') {
        Some((rest, w)) => (rest, w.parse().map_err(|_| format!("width in `{s}`"))?),
        None => (s, 1.0),
    };
    let (pos, x) = match rest.split_once('@') {
        Some((pos, x)) => (pos, Some(x.parse().map_err(|_| format!("x in `{s}`"))?)),
        None => (rest, None),
    };
    let (row, col) = pos
        .split_once(',')
        .ok_or_else(|| format!("`{s}` is not row,col"))?;
    let row = row.trim().parse().map_err(|_| format!("row in `{s}`"))?;
    let col = col.trim().parse().map_err(|_| format!("column in `{s}`"))?;
    Ok((row, col, x, width))
}

/// Parses a layout file and checks it against the matrix size.
pub fn parse(text: &str, rows: u8, cols: u8) -> Result<Layout, String> {
    let raw: RawLayout = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut keys = Vec::new();
    let mut seen = HashSet::new();
    for r in &raw.row {
        let y = quarters(r.y).ok_or_else(|| format!("row position {}", r.y))?;
        let mut next_x = 0.0f32;
        for s in &r.keys {
            let (row, col, x, w) = parse_key(s)?;
            if row >= rows || col >= cols {
                return Err(format!("`{s}` is outside the {rows}x{cols} matrix"));
            }
            if !seen.insert((row, col)) {
                return Err(format!("`{s}` appears twice"));
            }
            let x = x.unwrap_or(next_x);
            next_x = x + w;
            keys.push(KeySlot {
                row,
                col,
                x: quarters(x).ok_or_else(|| format!("position of `{s}`"))?,
                y,
                w: quarters(w)
                    .filter(|&w| w > 0)
                    .ok_or_else(|| format!("width of `{s}`"))?,
                h: 4,
            });
        }
    }
    let mut custom = BTreeMap::new();
    for (n, name) in raw.custom {
        let n: u8 = n.parse().map_err(|_| format!("custom keycode `{n}`"))?;
        custom.insert(n, name);
    }
    if let Some(l) = &raw.lighting
        && (l.effects.len() < 2 || l.effects.len() > 256 || l.max_brightness == 0)
    {
        return Err("lighting needs an off effect, at least one more and a brightness".into());
    }
    Ok(Layout {
        layers: raw.layers,
        keys,
        custom,
        lighting: raw.lighting,
    })
}

/// The layout Feder ships for a device database ID.
pub fn builtin(db_id: &str, rows: u8, cols: u8) -> Option<Layout> {
    let text = match db_id {
        "mchose-gx87" => include_str!("../layouts/mchose-gx87.toml"),
        _ => return None,
    };
    match parse(text, rows, cols) {
        Ok(layout) => Some(layout),
        Err(e) => {
            log::error!("layout of {db_id}: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gx87_layout() {
        let layout = builtin("mchose-gx87", 6, 18).unwrap();
        assert_eq!(layout.keys.len(), 88, "87 keys and the Win+D key");
        assert_eq!(layout.layers.len(), 4);
        assert_eq!(layout.custom.get(&3).map(String::as_str), Some("2,4 GHz"));
        let lighting = layout.lighting.as_ref().unwrap();
        assert_eq!(lighting.max_brightness, 200);
        assert_eq!(lighting.effects.len(), 19);
        assert_eq!(lighting.effects[1], "Solid color");
        let key = |row, col| {
            *layout
                .keys
                .iter()
                .find(|k| (k.row, k.col) == (row, col))
                .unwrap()
        };
        // Backspace ends where the Win+D key ends, 0.25 before Insert.
        let bksp = key(1, 13);
        assert_eq!((bksp.x, bksp.w), (52, 8));
        let extra = key(0, 13);
        assert_eq!((extra.x, extra.w), (56, 4));
        assert_eq!(key(1, 14).x, 61);
        // Right Ctrl ends at 15 units like the other main rows.
        let rctrl = key(5, 13);
        assert_eq!(rctrl.x + rctrl.w, 60);
        assert_eq!(key(3, 13).x + key(3, 13).w, 60, "Enter");
        assert_eq!(key(4, 13).x + key(4, 13).w, 60, "right Shift");
        assert_eq!(key(2, 13).x + key(2, 13).w, 60, "backslash");
        assert_eq!(key(5, 5).w, 25, "space bar");
    }

    #[test]
    fn bad_layouts_are_refused() {
        assert!(parse("[[row]]\ny = 0\nkeys = [\"6,0\"]", 6, 18).is_err());
        assert!(parse("[[row]]\ny = 0\nkeys = [\"0,0\", \"0,0\"]", 6, 18).is_err());
        assert!(parse("[[row]]\ny = 0\nkeys = [\"0,0*0.3\"]", 6, 18).is_err());
        assert!(parse("[[row]]\ny = 0\nkeys = [\"a\"]", 6, 18).is_err());
    }
}
