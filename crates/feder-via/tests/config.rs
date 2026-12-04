//! The configuration window's keymap writes, replayed against the GX87
//! capture plus scripted write replies.

use feder_core::capture::{Capture, Event, Op, Replay};
use feder_core::transport::HidTransport;
use feder_core::write::{ConfigDevice, DeviceSettings, Storage, WriteConsent, WritePlan};
use feder_core::{Capability, DeviceId, Error};
use feder_via::config::ViaConfig;
use feder_via::layout;
use feder_via::protocol::{KEYMAP_GET_BUFFER, LAYER_COUNT, PROTOCOL_VERSION};

/// Index of Fn+Q (layer 1, row 2, column 1) in the 6x18 keymap.
const FN_Q: usize = (6 + 2) * 18 + 1;
/// Index of the Fn key (layer 0, row 5, column 10).
const FN_KEY: usize = 5 * 18 + 10;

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

/// Keymap reads with one keycode changed.
fn keymap_reads_with(capture: &Capture, index: usize, code: u16) -> Vec<Event> {
    let mut events = pairs(capture, KEYMAP_GET_BUFFER);
    let byte = index * 2;
    let reply = &mut events[(byte / 28) * 2 + 1];
    // Report ID, command, offset (2), size, then the data.
    let at = 5 + byte % 28;
    let [hi, lo] = code.to_be_bytes();
    reply.data[at] = Some(hi);
    reply.data[at + 1] = Some(lo);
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
    let layout = layout::builtin(def.id, 6, 18).unwrap();
    ViaConfig::open(DeviceId::new("via:test"), def, layout, transport).unwrap()
}

fn settings(keymap: Vec<u16>) -> DeviceSettings {
    DeviceSettings {
        keymap,
        ..DeviceSettings::default()
    }
}

#[test]
fn the_keymap_capability_comes_from_the_device_and_the_layout() {
    let capture = recorded();
    let mut device = device(&capture, pairs(&capture, KEYMAP_GET_BUFFER));
    let Some(Capability::Keymap {
        rows,
        cols,
        layers,
        keys,
        keycodes,
        custom,
    }) = device.capabilities().first()
    else {
        panic!("keymap capability");
    };
    assert_eq!((*rows, *cols, *keycodes), (6, 18, 12));
    assert_eq!(layers[1], "Windows + Fn");
    assert_eq!(keys.len(), 88);
    assert!(custom.contains(&(3, "2,4 GHz".to_owned())));
    let read = device.read_settings().unwrap();
    assert_eq!(read.keymap, recorded_keymap(&capture));
    assert_eq!(read.keymap[FN_Q], 0x7E03);
}

#[test]
fn plan_write_and_read_back() {
    let capture = recorded();
    let mut set = vec![0u8; 33];
    set[1..7].copy_from_slice(&[0x05, 1, 2, 1, 0x00, 0x14]);
    // plan() reads the keymap; execute() sets one keycode and reads it again.
    let mut events = pairs(&capture, KEYMAP_GET_BUFFER);
    events.push(Event::new(Op::Write, &set));
    events.push(Event::new(Op::Read, &set));
    events.extend(keymap_reads_with(&capture, FN_Q, 0x0014));
    let mut device = device(&capture, events);

    let mut keymap = recorded_keymap(&capture);
    keymap[FN_Q] = 0x0014;
    let plan = device.plan(&settings(keymap)).unwrap();
    assert_eq!(plan.steps.len(), 1);
    assert_eq!(plan.steps[0].report, set);
    assert!(plan.steps[0].label.contains("2,1 on layer 1"));
    assert_eq!(plan.storage, Storage::Persistent);
    let after = device
        .execute(&plan, &WriteConsent::confirmed_by_user(&plan))
        .unwrap();
    assert_eq!(after.keymap[FN_Q], 0x0014);
    assert!(after.matches(&plan.after));
}

#[test]
fn layer_keys_and_firmware_functions_are_refused() {
    let capture = recorded();
    let mut events = pairs(&capture, KEYMAP_GET_BUFFER);
    events.extend(pairs(&capture, KEYMAP_GET_BUFFER));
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
}

#[test]
fn nothing_is_sent_without_changes_or_consent() {
    let capture = recorded();
    let mut events = pairs(&capture, KEYMAP_GET_BUFFER);
    events.extend(pairs(&capture, KEYMAP_GET_BUFFER));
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
