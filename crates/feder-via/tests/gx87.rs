//! Replays the read-only capture of an MCHOSE GX87 on a USB cable, recorded
//! with `feder-probe` on 2026-11-27, through the read-only guard.

use feder_core::capture::{Capture, Replay};
use feder_core::guard::ReadOnly;
use feder_via::probe::{self, RgbMatrix};
use feder_via::{Via, ViaPolicy};

fn capture() -> Capture {
    let path = format!(
        "{}/../../fixtures/via/mchose-gx87/cable.fcap",
        env!("CARGO_MANIFEST_DIR")
    );
    Capture::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_database_knows_the_gx87_and_its_matrix() {
    let info = capture().hid_info().unwrap();
    assert!(feder_via::is_via(&info));
    assert_eq!(feder_via::device_def(&info).unwrap().id, "mchose-gx87");
    assert_eq!(feder_via::matrix(&info), Some((6, 18)));
}

#[test]
fn gx87_keymap_and_lighting() {
    let capture = capture();
    let info = capture.hid_info().unwrap();
    let replay = Replay::new(&capture).unwrap();
    let mut via = Via::new(ReadOnly::new(replay, Box::new(ViaPolicy)));
    let r = probe::run(&mut via, feder_via::matrix(&info));
    assert_eq!(via.into_inner().into_inner().remaining(), 0);

    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(r.unsupported.is_empty(), "{:?}", r.unsupported);
    assert_eq!(r.protocol, Some(12));
    assert_eq!(r.layers, Some(4));
    assert_eq!(r.macro_count, Some(16));
    assert_eq!(r.macro_buffer, Some(1146));
    assert_eq!(r.keymap.len(), 4 * 6 * 18);

    // Windows layer: Esc, F1, Space, Fn (MO(1)), right arrow.
    assert_eq!(r.keycode(0, 0, 0), Some(0x0029));
    assert_eq!(r.keycode(0, 0, 1), Some(0x003A));
    assert_eq!(r.keycode(0, 5, 5), Some(0x002C));
    assert_eq!(r.keycode(0, 5, 10), Some(0x5221));
    assert_eq!(r.keycode(0, 5, 16), Some(0x004F));
    // Fn layer: Esc clears the EEPROM, F12 is volume up, the rest is transparent.
    assert_eq!(r.keycode(1, 0, 0), Some(0x7C03));
    assert_eq!(r.keycode(1, 0, 12), Some(0x00A9));
    assert_eq!(r.keycode(1, 1, 1), Some(0x0001));
    // Column 17 is unused, row 6 does not exist.
    assert_eq!(r.keycode(0, 0, 17), Some(0));
    assert_eq!(r.keycode(0, 6, 0), None);

    assert_eq!(
        r.rgb,
        Some(RgbMatrix {
            brightness: 135,
            effect: 1,
            speed: 51,
            hue: 71,
            saturation: 1,
        })
    );
}
