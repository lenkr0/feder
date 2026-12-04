//! Read-only inventory of a VIA keyboard for `feder-probe` and tests.

use feder_core::transport::HidTransport;

use crate::protocol::{
    CHANNEL_RGB_MATRIX, MACRO_BUFFER_SIZE, MACRO_COUNT, RGB_BRIGHTNESS, RGB_COLOR, RGB_EFFECT,
    RGB_SPEED, VALUE_FIRMWARE_VERSION, VALUE_KEYCODES_VERSION, VALUE_LAYOUT_OPTIONS,
};
use crate::{Via, ViaError};

/// Settings of the RGB matrix lighting (custom channel 3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RgbMatrix {
    pub brightness: u8,
    pub effect: u8,
    pub speed: u8,
    pub hue: u8,
    pub saturation: u8,
}

/// What the probe found out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViaReport {
    pub protocol: Option<u16>,
    pub firmware: Option<u32>,
    pub layout_options: Option<u32>,
    /// Raw reply bytes 2-5 of keyboard value 0x06 (protocol 13 and later).
    pub keycodes_version: Option<[u8; 4]>,
    pub layers: Option<u8>,
    pub macro_count: Option<u8>,
    pub macro_buffer: Option<u16>,
    /// Rows and columns the keymap was read with.
    pub matrix: Option<(u8, u8)>,
    /// Keycodes, layer by layer and row by row.
    pub keymap: Vec<u16>,
    pub rgb: Option<RgbMatrix>,
    /// Requests the firmware does not support.
    pub unsupported: Vec<&'static str>,
    pub errors: Vec<String>,
}

impl ViaReport {
    /// Keycode at `layer`, `row`, `col`, if the keymap was read.
    pub fn keycode(&self, layer: u8, row: u8, col: u8) -> Option<u16> {
        let (rows, cols) = self.matrix?;
        if row >= rows || col >= cols {
            return None;
        }
        let i = (usize::from(layer) * usize::from(rows) + usize::from(row)) * usize::from(cols)
            + usize::from(col);
        self.keymap.get(i).copied()
    }
}

fn u32_at(r: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([r[at], r[at + 1], r[at + 2], r[at + 3]])
}

/// Notes an unsupported request or an error; `false` if the keyboard stopped
/// answering.
fn note<T>(
    report: &mut ViaReport,
    what: &'static str,
    result: Result<T, ViaError>,
) -> (Option<T>, bool) {
    match result {
        Ok(v) => (Some(v), true),
        Err(ViaError::Unhandled) => {
            report.unsupported.push(what);
            (None, true)
        }
        Err(e) => {
            let alive = !matches!(e, ViaError::Timeout);
            report.errors.push(format!("{what}: {e}"));
            (None, alive)
        }
    }
}

/// Reads everything the configuration window needs. `matrix` comes from the
/// device database; without it the keymap is not read.
pub fn run<T: HidTransport>(via: &mut Via<T>, matrix: Option<(u8, u8)>) -> ViaReport {
    let mut r = ViaReport::default();

    let (protocol, alive) = note(&mut r, "protocol version", via.protocol_version());
    r.protocol = protocol;
    if !alive || protocol.is_none() {
        return r;
    }

    let (v, _) = note(
        &mut r,
        "firmware version",
        via.keyboard_value(VALUE_FIRMWARE_VERSION),
    );
    r.firmware = v.map(|v| u32_at(&v, 2));
    let (v, _) = note(
        &mut r,
        "layout options",
        via.keyboard_value(VALUE_LAYOUT_OPTIONS),
    );
    r.layout_options = v.map(|v| u32_at(&v, 2));
    if protocol >= Some(13) {
        let (v, _) = note(
            &mut r,
            "keycodes version",
            via.keyboard_value(VALUE_KEYCODES_VERSION),
        );
        r.keycodes_version = v.map(|v| [v[2], v[3], v[4], v[5]]);
    }

    let (layers, alive) = note(&mut r, "layer count", via.layer_count());
    r.layers = layers;
    if !alive {
        return r;
    }
    let (v, _) = note(&mut r, "macro count", via.call(MACRO_COUNT, &[]));
    r.macro_count = v.map(|v| v[1]);
    let (v, _) = note(
        &mut r,
        "macro buffer size",
        via.call(MACRO_BUFFER_SIZE, &[]),
    );
    r.macro_buffer = v.map(|v| u16::from_be_bytes([v[1], v[2]]));

    if let (Some(layers), Some((rows, cols))) = (layers, matrix) {
        let (keymap, alive) = note(&mut r, "keymap", via.keymap(layers, rows, cols));
        if let Some(keymap) = keymap {
            r.matrix = Some((rows, cols));
            r.keymap = keymap;
        }
        if !alive {
            return r;
        }
    }

    let mut values = [0u8; 5];
    let mut complete = true;
    for (id, what) in [
        (RGB_BRIGHTNESS, "RGB brightness"),
        (RGB_EFFECT, "RGB effect"),
        (RGB_SPEED, "RGB speed"),
        (RGB_COLOR, "RGB colour"),
    ] {
        let (v, alive) = note(&mut r, what, via.custom_value(CHANNEL_RGB_MATRIX, id));
        match v {
            Some(v) if id == RGB_COLOR => values[3..5].copy_from_slice(&v[3..5]),
            Some(v) => values[usize::from(id - 1)] = v[3],
            None => complete = false,
        }
        if !alive {
            return r;
        }
    }
    if complete {
        r.rgb = Some(RgbMatrix {
            brightness: values[0],
            effect: values[1],
            speed: values[2],
            hue: values[3],
            saturation: values[4],
        });
    }
    r
}
