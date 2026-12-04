//! The configuration window's keymap and lighting writes, replayed against
//! the GX87 capture plus scripted write replies.

use feder_core::capture::{Capture, Event, Op, Replay};
use feder_core::transport::HidTransport;
use feder_core::write::{ConfigDevice, DeviceSettings, RgbLight, Storage, WriteConsent, WritePlan};
use feder_core::{Capability, DeviceId, Error, LayoutInfo, LayoutSource};
use feder_via::config::{KeyboardDef, ViaConfig, ViaMissing};
use feder_via::protocol::{CUSTOM_GET, KEYMAP_GET_BUFFER, LAYER_COUNT, PROTOCOL_VERSION};

/// Index of Fn+Q (layer 1, row 2, column 1) in the 6x18 keymap.
const FN_Q: usize = (6 + 2) * 18 + 1;
/// Index of the Fn key (layer 0, row 5, column 10).
const FN_KEY: usize = 5 * 18 + 10;
/// The lighting in the capture.
const RECORDED_RGB: RgbLight = RgbLight {
    effect: 1,
    brightness: 135,
    speed: 51,
    hue: 71,
    saturation: 1,
};

fn recorded() -> Capture {
    let path = format!(
        "{}/../../fixtures/via/mchose-gx87/cable.fcap",
        env!("CARGO_MANIFEST_DIR")
    );
    Capture::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The recorded request/reply pairs of one command.
fn pairs(capture: &Capture, command: u8) -> Vec<Event> {
    let mut out = Vec::new();
    for pair in capture.events.chunks(2) {
        if pair[0].op == Op::Write && pair[0].data[1] == Some(command) {
            out.extend_from_slice(pair);
        }
    }
    out
}

/// One `read_settings`: the keymap, then the four lighting values.
fn reads(capture: &Capture) -> Vec<Event> {
    let mut events = pairs(capture, KEYMAP_GET_BUFFER);
    events.extend(pairs(capture, CUSTOM_GET));
    events
}

/// A `read_settings` with one keycode changed.
fn reads_with_key(capture: &Capture, index: usize, code: u16) -> Vec<Event> {
    let mut events = reads(capture);
    let byte = index * 2;
    let reply = &mut events[(byte / 28) * 2 + 1];
    // Report ID, command, offset (2), size, then the data.
    let at = 5 + byte % 28;
    let [hi, lo] = code.to_be_bytes();
    reply.data[at] = Some(hi);
    reply.data[at + 1] = Some(lo);
    events
}

/// A `read_settings` with other lighting values.
fn reads_with_rgb(capture: &Capture, rgb: RgbLight) -> Vec<Event> {
    let mut events = reads(capture);
    let n = events.len();
    // Replies to brightness, effect, speed and colour; value from byte 4.
    let values = [
        vec![rgb.brightness],
        vec![rgb.effect],
        vec![rgb.speed],
        vec![rgb.hue, rgb.saturation],
    ];
    for (i, value) in values.iter().enumerate() {
        let reply = &mut events[n - 8 + i * 2 + 1];
        for (j, &b) in value.iter().enumerate() {
            reply.data[4 + j] = Some(b);
        }
    }
    events
}

/// The recorded keymap.
fn recorded_keymap(capture: &Capture) -> Vec<u16> {
    let mut bytes = Vec::new();
    for pair in pairs(capture, KEYMAP_GET_BUFFER).chunks(2) {
        let reply: Vec<u8> = pair[1].data.iter().map(|b| b.unwrap()).collect();
        let size = usize::from(reply[4]);
        bytes.extend_from_slice(&reply[5..5 + size]);
    }
    bytes
        .chunks(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect()
}

/// The device as the window opens it, followed by `events`.
fn device(capture: &Capture, events: Vec<Event>) -> ViaConfig {
    let mut script = capture.clone();
    script.events = pairs(capture, PROTOCOL_VERSION);
    script.events.extend(pairs(capture, LAYER_COUNT));
    script.events.extend(events);
    let transport: Box<dyn HidTransport> = Box::new(Replay::new(&script).unwrap());
    let def = feder_core::db::by_id("mchose-gx87").unwrap();
    let keyboard = KeyboardDef::builtin(def, 0xFFFE, 0x006F).unwrap();
    ViaConfig::open(DeviceId::new("via:test"), keyboard, transport).unwrap()
}

fn settings(keymap: Vec<u16>) -> DeviceSettings {
    DeviceSettings {
        keymap,
        ..DeviceSettings::default()
    }
}

/// A sent report and its echo.
fn echoed(bytes: &[u8]) -> [Event; 2] {
    let mut report = vec![0u8; 33];
    report[1..=bytes.len()].copy_from_slice(bytes);
    [
        Event::new(Op::Write, &report),
        Event::new(Op::Read, &report),
    ]
}

#[test]
fn capabilities_come_from_the_device_and_the_layout() {
    let capture = recorded();
    let mut device = device(&capture, reads(&capture));
    let caps = device.capabilities();
    let Some(Capability::Keymap {
        rows,
        cols,
        layers,
        keys,
        keycodes,
        custom,
    }) = caps.first()
    else {
        panic!("keymap capability");
    };
    assert_eq!((*rows, *cols, *keycodes), (6, 18, 12));
    assert_eq!(layers[1], "Windows + Fn");
    assert_eq!(keys.len(), 88);
    assert!(custom.contains(&(3, "2,4 GHz".to_owned())));
    assert!(matches!(
        caps.get(1),
        Some(Capability::RgbMatrix {
            max_brightness: 200,
            effects,
        }) if effects.len() == 19
    ));
    let read = device.read_settings().unwrap();
    assert_eq!(read.keymap, recorded_keymap(&capture));
    assert_eq!(read.keymap[FN_Q], 0x7E03);
    assert_eq!(read.rgb, Some(RECORDED_RGB));
}

#[test]
fn a_key_is_written_and_read_back() {
    let capture = recorded();
    // plan() reads; execute() sets one keycode and reads again.
    let mut events = reads(&capture);
    events.extend(echoed(&[0x05, 1, 2, 1, 0x00, 0x14]));
    events.extend(reads_with_key(&capture, FN_Q, 0x0014));
    let mut device = device(&capture, events);

    let mut keymap = recorded_keymap(&capture);
    keymap[FN_Q] = 0x0014;
    let plan = device.plan(&settings(keymap)).unwrap();
    assert_eq!(plan.steps.len(), 1);
    assert_eq!(plan.steps[0].report[..8], [0, 0x05, 1, 2, 1, 0x00, 0x14, 0]);
    assert!(plan.steps[0].label.contains("2,1 on layer 1"));
    assert_eq!(plan.storage, Storage::Persistent);
    assert_eq!(plan.after.rgb, Some(RECORDED_RGB), "lighting untouched");
    let after = device
        .execute(&plan, &WriteConsent::confirmed_by_user(&plan))
        .unwrap();
    assert_eq!(after.keymap[FN_Q], 0x0014);
    assert!(after.matches(&plan.after));
}

#[test]
fn lighting_is_set_then_saved() {
    let capture = recorded();
    let wanted_rgb = RgbLight {
        brightness: 200,
        hue: 0,
        saturation: 255,
        ..RECORDED_RGB
    };
    let mut events = reads(&capture);
    events.extend(echoed(&[0x07, 3, 1, 200]));
    events.extend(echoed(&[0x07, 3, 4, 0, 255]));
    events.extend(echoed(&[0x09, 3]));
    events.extend(reads_with_rgb(&capture, wanted_rgb));
    let mut device = device(&capture, events);

    // Only the lighting is wanted; the keymap stays as it is.
    let wanted = DeviceSettings {
        rgb: Some(wanted_rgb),
        ..DeviceSettings::default()
    };
    let plan = device.plan(&wanted).unwrap();
    let firsts: Vec<&[u8]> = plan.steps.iter().map(|s| &s.report[..6]).collect();
    assert_eq!(
        firsts,
        [
            &[0, 0x07, 3, 1, 200, 0][..],
            &[0, 0x07, 3, 4, 0, 255][..],
            &[0, 0x09, 3, 0, 0, 0][..],
        ]
    );
    assert_eq!(plan.after.keymap, recorded_keymap(&capture));
    let after = device
        .execute(&plan, &WriteConsent::confirmed_by_user(&plan))
        .unwrap();
    assert_eq!(after.rgb, Some(wanted_rgb));
    assert!(after.matches(&plan.after));
}

#[test]
fn layer_keys_firmware_functions_and_too_bright_are_refused() {
    let capture = recorded();
    let mut events = reads(&capture);
    events.extend(reads(&capture));
    events.extend(reads(&capture));
    let mut device = device(&capture, events);
    let keymap = recorded_keymap(&capture);

    let mut wanted = keymap.clone();
    wanted[FN_KEY] = 0x0004;
    assert!(
        matches!(device.plan(&settings(wanted)), Err(Error::Refused(_))),
        "Fn key"
    );
    let mut wanted = keymap;
    wanted[FN_Q] = 0x7C00;
    assert!(
        matches!(device.plan(&settings(wanted)), Err(Error::Refused(_))),
        "bootloader"
    );
    let bright = DeviceSettings {
        rgb: Some(RgbLight {
            brightness: 201,
            ..RECORDED_RGB
        }),
        ..DeviceSettings::default()
    };
    assert!(
        matches!(device.plan(&bright), Err(Error::InvalidData(_))),
        "above 200"
    );
}

#[test]
fn nothing_is_sent_without_changes_or_consent() {
    let capture = recorded();
    let mut events = reads(&capture);
    events.extend(reads(&capture));
    let mut device = device(&capture, events);
    let keymap = recorded_keymap(&capture);

    assert!(
        device
            .plan(&settings(keymap.clone()))
            .unwrap()
            .steps
            .is_empty()
    );
    let mut wanted = keymap;
    wanted[FN_Q] = 0x0014;
    let plan = device.plan(&settings(wanted)).unwrap();
    let other = WritePlan::new(
        DeviceSettings::default(),
        DeviceSettings::default(),
        Vec::new(),
        Storage::Persistent,
    );
    assert!(matches!(
        device.execute(&plan, &WriteConsent::confirmed_by_user(&other)),
        Err(Error::Refused(_))
    ));
}

#[test]
fn a_keyboard_without_layout_is_listed_for_import() {
    let hid = feder_core::transport::HidInfo {
        vid: 0xFEED,
        pid: 0x0001,
        version: 1,
        interface: Some(1),
        product: Some("Test Board".into()),
        collections: Vec::new(),
    };
    let mut d = ViaMissing::new("key", &hid, None);
    assert_eq!(d.info().name, "Test Board");
    assert_eq!(
        d.layout(),
        Some(LayoutInfo {
            vid: 0xFEED,
            pid: 0x0001,
            source: LayoutSource::Missing,
            builtin: false,
        })
    );
    assert!(d.capabilities().is_empty());
    assert_eq!(d.read_settings().unwrap(), DeviceSettings::default());
    assert!(d.plan(&DeviceSettings::default()).is_err());
}

#[test]
fn an_imported_definition_keeps_the_database_entry() {
    let text = r#"{"name": "GX87 from the maker", "vendorId": "0xFFFE", "productId": "0x006F",
        "matrix": {"rows": 6, "cols": 18}, "layouts": {"keymap": [["0,0", "0,1"]]}}"#;
    let definition = feder_via::import::parse(text).unwrap();
    let keyboard = KeyboardDef::imported(definition, feder_core::db::by_id("mchose-gx87"));
    assert_eq!(keyboard.name, "MCHOSE GX87");
    assert_eq!(keyboard.db_id, Some("mchose-gx87"));
    assert_eq!(keyboard.layout.keys.len(), 2);
    assert_eq!(keyboard.info.source, LayoutSource::Imported);
    assert!(keyboard.info.builtin);

    let unknown = feder_via::import::parse(&text.replace("0x006F", "0x1234")).unwrap();
    let keyboard = KeyboardDef::imported(unknown, None);
    assert_eq!(keyboard.name, "GX87 from the maker");
    assert_eq!(keyboard.db_id, None);
    assert!(!keyboard.info.builtin);
}
