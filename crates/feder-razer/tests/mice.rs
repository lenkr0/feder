//! Replays real captures of the three Razer mice, recorded with
//! `feder-probe` on 2026-11-27, through the read-only guard.

use std::time::Duration;

use feder_core::capture::{Capture, Replay};
use feder_core::guard::ReadOnly;
use feder_core::{Battery, ChargeState};
use feder_razer::RazerPolicy;
use feder_razer::probe::{self, RazerReport};

fn replay_fixture(path: &str) -> RazerReport {
    let full = format!("{}/../../fixtures/razer/{path}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{full}: {e}"));
    let replay = Replay::new(&Capture::parse(&text).unwrap()).unwrap();
    let guarded = ReadOnly::new(replay, Box::new(RazerPolicy));
    // Recorded before the probe read the LEDs.
    let (report, guarded) = probe::run_with(guarded, Some(Duration::ZERO), false);
    assert_eq!(
        guarded.into_inner().remaining(),
        0,
        "all events of {path} used"
    );
    report
}

fn probe_fixture(path: &str) -> RazerReport {
    let report = replay_fixture(path);
    assert!(report.errors.is_empty(), "{path}: {:?}", report.errors);
    report
}

const STAGES: [(u16, u16); 5] = [
    (400, 400),
    (800, 800),
    (1600, 1600),
    (3200, 3200),
    (6400, 6400),
];

#[test]
fn naga_v2_hyperspeed_via_dongle() {
    let r = probe_fixture("naga-v2-hyperspeed/dongle-00b4.fcap");
    assert_eq!(r.db_id, Some("razer-naga-v2-hyperspeed"));
    assert_eq!(r.txid, Some(0x1F));
    assert_eq!(r.firmware, Some((1, 1)));
    assert_eq!(r.device_mode, Some(0x00));
    assert_eq!(r.battery_raw, Some(255));
    assert_eq!(r.battery, Some(Battery::new(100, ChargeState::Unknown)));
    assert_eq!(r.unsupported, vec!["charging"]);
    assert_eq!(r.idle_seconds, Some(300));
    assert_eq!(r.low_battery_raw, Some(0xFF));
    assert_eq!(r.dpi, Some((1600, 1600)));
    assert_eq!(r.dpi_stages, Some((3, STAGES.to_vec())));
    assert_eq!(r.polling_hz, Some(1000));
}

#[test]
fn naga_v2_hyperspeed_switched_off() {
    // The dongle answers every transaction ID with status 4 (no response).
    let r = replay_fixture("naga-v2-hyperspeed/dongle-00b4-off.fcap");
    assert_eq!(r.db_id, Some("razer-naga-v2-hyperspeed"));
    assert_eq!(r.txid, None);
    assert_eq!(r.battery, None);
    assert_eq!(r.errors.len(), 3, "{:?}", r.errors);
    assert!(r.errors.iter().all(|e| e.contains("no response")));
}

#[test]
fn naga_x_wired() {
    let r = probe_fixture("naga-x/usb-0096.fcap");
    assert_eq!(r.db_id, Some("razer-naga-x"));
    assert_eq!(r.txid, Some(0x1F));
    assert_eq!(r.firmware, Some((1, 0)));
    assert_eq!(r.battery, None, "wired, no battery query");
    assert_eq!(r.dpi, Some((800, 800)));
    assert_eq!(r.dpi_stages, Some((2, STAGES.to_vec())));
    assert_eq!(r.polling_hz, Some(1000));
}

#[test]
fn deathadder_essential_2021_wired() {
    let r = probe_fixture("deathadder-essential-2021/usb-0098.fcap");
    assert_eq!(r.db_id, Some("razer-deathadder-essential-2021"));
    assert_eq!(r.txid, Some(0xFF));
    assert_eq!(r.dpi, Some((1600, 1600)));
    assert_eq!(r.dpi_stages, Some((3, STAGES.to_vec())));
    assert_eq!(r.polling_hz, Some(1000));
}

/// Probe with lighting and buttons (captures from 2026-11-27 evening).
fn probe_full(path: &str) -> RazerReport {
    let full = format!("{}/../../fixtures/razer/{path}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{full}: {e}"));
    let replay = Replay::new(&Capture::parse(&text).unwrap()).unwrap();
    let guarded = ReadOnly::new(replay, Box::new(RazerPolicy));
    let (report, guarded) = probe::run(guarded, Some(Duration::ZERO));
    assert_eq!(
        guarded.into_inner().remaining(),
        0,
        "all events of {path} used"
    );
    assert!(report.errors.is_empty(), "{path}: {:?}", report.errors);
    report
}

#[test]
fn naga_x_buttons_are_the_factory_number_row() {
    use feder_core::button::Action;
    let r = probe_full("naga-x/usb-0096-buttons.fcap");
    let b = r.buttons.unwrap().unwrap();
    assert_eq!(b.ids.len(), 18);
    let side_1 = b.ids.iter().position(|&id| id == 0x40).unwrap();
    // Bank 1 (stored), normal layer: key "1".
    assert_eq!(
        Action::decode(b.functions[side_1][1][0]),
        Action::Key {
            modifiers: 0,
            usage: 0x1E
        }
    );
    // The active view mirrors the stored profile.
    assert!(b.functions.iter().all(|f| f[0] == f[1]));
    assert!(b.ids.contains(&0x60), "single DPI button");
}

#[test]
fn naga_v2_hyperspeed_has_21_controls_with_short_key_form() {
    use feder_core::button::Action;
    let r = probe_full("naga-v2-hyperspeed/dongle-00b4-buttons.fcap");
    let b = r.buttons.unwrap().unwrap();
    assert_eq!(b.ids.len(), 21);
    let side_1 = b.ids.iter().position(|&id| id == 0x40).unwrap();
    let f = b.functions[side_1][1][0];
    assert_eq!(f, [0x02, 0x01, 0x00, 0x1E, 0, 0, 0]);
    assert!(
        matches!(Action::decode(f), Action::Other(_)),
        "kept as raw bytes"
    );
}
