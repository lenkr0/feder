//! Replays real captures of a PRO X SUPERLIGHT on its LIGHTSPEED receiver
//! (046D:C547), recorded with `feder-probe` on 2026-11-26 and 2026-11-27.

use feder_core::capture::{Capture, Replay};
use feder_core::guard::ReadOnly;
use feder_core::{Battery, ChargeState};
use feder_hidpp::probe::{self, Options, ProbeResult};
use feder_hidpp::{HidppPolicy, Ping, SWID_PROBE, Session};

fn load(name: &str) -> Capture {
    let path = format!(
        "{}/../../fixtures/hidpp/pro-x-superlight/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Capture::parse(&text).unwrap()
}

/// Runs the probe through the read-only guard, as `feder-probe` does. If the
/// policy refused any recorded request, the probe would report errors.
fn probe_fixture_with(name: &str, options: Options) -> (ProbeResult, usize) {
    let replay = Replay::new(&load(name)).unwrap();
    let guarded = ReadOnly::new(replay, Box::new(HidppPolicy::new(SWID_PROBE)));
    let mut session = Session::new(guarded, SWID_PROBE);
    let result = probe::run_with(&mut session, options);
    let left = session.into_inner().into_inner().remaining();
    (result, left)
}

/// The first captures were recorded before the probe read DPI, report rate
/// and the onboard profiles.
fn probe_fixture(name: &str) -> (ProbeResult, usize) {
    probe_fixture_with(
        name,
        Options {
            settings: false,
            onboard: false,
            keyboard: false,
        },
    )
}

#[test]
fn onboard_profile_is_read_and_decoded() {
    // Recorded 2026-11-27 with the full probe.
    let (result, left) = probe_fixture_with("receiver-c547-onboard.fcap", Options::default());
    assert_eq!(left, 0, "all recorded events must be used");
    let mouse = &result.devices[0];
    assert!(mouse.errors.is_empty(), "{:?}", mouse.errors);
    assert_eq!(mouse.dpi.as_ref().map(|d| d.current), Some(1700));
    let onboard = mouse.onboard.as_ref().expect("onboard profiles");
    assert_eq!(onboard.info.format, 4);
    assert_eq!(onboard.info.profiles, 5);
    assert_eq!(onboard.info.sector_size, 255);
    assert_eq!(onboard.active, 0x0001);
    assert!(feder_hidpp::onboard::crc_ok(&onboard.directory));
    assert!(feder_hidpp::onboard::crc_ok(&onboard.profile));
    let values = onboard.values.as_ref().unwrap();
    assert_eq!(values.dpi_stages, [1600, 1650, 1700, 3200, 6400]);
    // The default stage is the DPI the mouse runs with.
    assert_eq!(values.dpi_stages[values.default_stage], 1700);
    assert_eq!(values.rate_hz, 1000);
}

#[test]
fn awake_mouse_reports_features_name_and_battery() {
    let (result, left) = probe_fixture("receiver-c547-awake.fcap");
    assert_eq!(left, 0, "all recorded events must be used");

    let receiver = result.receiver.expect("C547 is a receiver");
    assert_eq!(receiver.connected, Some(1));
    assert_eq!(receiver.pairings.len(), 1);
    assert_eq!(receiver.pairings[0].wpid, 0x4093);
    assert_eq!(receiver.pairings[0].kind, 2, "mouse");

    let mouse = &result.devices[0];
    assert!(mouse.errors.is_empty(), "{:?}", mouse.errors);
    assert_eq!(mouse.db_id, Some("logitech-pro-x-superlight"));
    assert_eq!(mouse.ping, Some(Ping::V2 { major: 4, minor: 2 }));
    assert_eq!(mouse.name.as_deref(), Some("PRO X Wireless"));
    assert_eq!(mouse.features.len(), 28);
    for id in [0x1004, 0x2201, 0x8060, 0x8100] {
        assert!(
            mouse.features.iter().any(|f| f.id == id),
            "feature {id:04X} missing"
        );
    }
    assert_eq!(
        mouse.battery,
        Some(Battery::new(30, ChargeState::Discharging))
    );
}

#[test]
fn sleeping_mouse_is_offline() {
    let (result, left) = probe_fixture("receiver-c547-asleep.fcap");
    assert_eq!(left, 0);
    let mouse = &result.devices[0];
    assert_eq!(mouse.ping, Some(Ping::Offline));
    assert!(mouse.features.is_empty());
    assert!(mouse.battery.is_none());
}

#[test]
fn fixtures_are_redacted() {
    for name in ["receiver-c547-awake.fcap", "receiver-c547-asleep.fcap"] {
        let capture = load(name);
        let mut again = capture.clone();
        feder_hidpp::redact_capture(&mut again);
        assert_eq!(again, capture, "{name} was not redacted before committing");
    }
}
