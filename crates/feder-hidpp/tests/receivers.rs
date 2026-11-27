//! Replays real captures of the PRO X SUPERLIGHT 2 (LIGHTSPEED receiver
//! 046D:C54D) and the MX Keys S (Logi Bolt receiver 046D:C548), recorded with
//! `feder-probe` on 2026-11-27.

use feder_core::capture::{Capture, Replay};
use feder_core::guard::ReadOnly;
use feder_core::{Battery, ChargeState};
use feder_hidpp::keyboard::BacklightConfig;
use feder_hidpp::probe::{self, ProbeResult};
use feder_hidpp::settings::{DpiRange, ProfileMode};
use feder_hidpp::{HidppPolicy, Ping, SWID_PROBE, Session};

fn probe_fixture(path: &str) -> (ProbeResult, usize) {
    // Recorded before the onboard-profile and keyboard reads existed.
    let options = probe::Options {
        settings: true,
        onboard: false,
        keyboard: false,
    };
    probe_fixture_with(path, options)
}

fn probe_fixture_with(path: &str, options: probe::Options) -> (ProbeResult, usize) {
    let full = format!("{}/../../fixtures/hidpp/{path}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{full}: {e}"));
    let capture = Capture::parse(&text).unwrap();
    let mut again = capture.clone();
    feder_hidpp::redact_capture(&mut again);
    assert_eq!(again, capture, "{path} was not redacted before committing");

    let replay = Replay::new(&capture).unwrap();
    let guarded = ReadOnly::new(replay, Box::new(HidppPolicy::new(SWID_PROBE)));
    let mut session = Session::new(guarded, SWID_PROBE);
    let result = probe::run_with(&mut session, options);
    let left = session.into_inner().into_inner().remaining();
    (result, left)
}

#[test]
fn superlight_2_reports_dpi_rate_and_battery() {
    let (result, left) = probe_fixture("pro-x-superlight-2/receiver-c54d-awake.fcap");
    assert_eq!(left, 0);
    let receiver = result.receiver.unwrap();
    assert_eq!(receiver.pairings[0].wpid, 0x40A9);

    let mouse = &result.devices[0];
    assert!(mouse.errors.is_empty(), "{:?}", mouse.errors);
    assert_eq!(mouse.db_id, Some("logitech-pro-x-superlight-2"));
    assert_eq!(mouse.ping, Some(Ping::V2 { major: 4, minor: 2 }));
    assert_eq!(mouse.name.as_deref(), Some("PRO X 2"));
    assert_eq!(mouse.features.len(), 33);
    assert_eq!(
        mouse.battery,
        Some(Battery::new(16, ChargeState::Discharging))
    );

    let dpi = mouse.dpi.as_ref().unwrap();
    assert_eq!((dpi.current, dpi.default), (800, Some(800)));
    assert_eq!((dpi.min, dpi.max), (100, 44000));
    assert_eq!(dpi.ranges.len(), 9);
    assert_eq!(
        dpi.ranges[8],
        DpiRange {
            from: 32000,
            to: 44000,
            step: 200
        }
    );

    let rate = mouse.rate.as_ref().unwrap();
    assert_eq!(rate.current_hz, Some(1000));
    assert_eq!(
        rate.supported_hz,
        vec![125, 250, 500, 1000, 2000, 4000, 8000]
    );
    assert_eq!(mouse.profile_mode, Some(ProfileMode::Onboard));
}

#[test]
fn mx_keys_s_on_bolt() {
    let (result, left) = probe_fixture("mx-keys-s/bolt-c548-awake.fcap");
    assert_eq!(left, 0);
    let receiver = result.receiver.unwrap();
    assert_eq!(receiver.pairings.len(), 1);
    assert_eq!(receiver.pairings[0].wpid, 0xB378);
    assert_eq!(receiver.pairings[0].kind, 1, "keyboard");

    let keyboard = &result.devices[0];
    assert!(keyboard.errors.is_empty(), "{:?}", keyboard.errors);
    assert_eq!(keyboard.db_id, Some("logitech-mx-keys-s"));
    assert_eq!(keyboard.ping, Some(Ping::V2 { major: 4, minor: 5 }));
    assert_eq!(keyboard.name.as_deref(), Some("MX Keys S"));
    assert_eq!(keyboard.features.len(), 34);
    for id in [0x1004, 0x1982, 0x40A3] {
        assert!(keyboard.features.iter().any(|f| f.id == id), "{id:04X}");
    }
    assert_eq!(
        keyboard.battery,
        Some(Battery::new(50, ChargeState::Discharging))
    );
    assert!(keyboard.dpi.is_none() && keyboard.rate.is_none());
}

/// Backlight and F-key mode of the MX Keys S, before and after the user
/// pressed Fn+Esc and the backlight-up key (2026-11-27).
#[test]
fn mx_keys_s_backlight_and_f_keys() {
    let (before, left) = probe_fixture_with(
        "mx-keys-s/bolt-c548-keyboard.fcap",
        probe::Options::default(),
    );
    assert_eq!(left, 0);
    let keyboard = &before.devices[0];
    assert!(keyboard.errors.is_empty(), "{:?}", keyboard.errors);
    assert_eq!(feder_hidpp::keyboard::current_host(keyboard), Some(0));
    let k = keyboard.keyboard.as_ref().unwrap();
    let light = BacklightConfig::parse(k.backlight.as_deref().unwrap()).unwrap();
    assert!(light.enabled);
    assert_eq!(light.mode(), feder_hidpp::keyboard::MODE_AUTOMATIC);
    assert_eq!((light.level, light.durations), (2, [3, 6, 60]));
    assert_eq!(k.backlight_levels.as_ref().unwrap()[0], 8);
    let states: Vec<u8> = k.fn_inversion.iter().map(|(_, r)| r[1]).collect();
    assert_eq!(states, [1, 1, 1]);

    let (after, left) = probe_fixture_with(
        "mx-keys-s/bolt-c548-keyboard-fn-esc.fcap",
        probe::Options::default(),
    );
    assert_eq!(left, 0);
    let k = after.devices[0].keyboard.as_ref().unwrap();
    let moved = BacklightConfig::parse(k.backlight.as_deref().unwrap()).unwrap();
    // The backlight key changed the level, not the mode.
    assert_eq!((moved.mode(), moved.level), (light.mode(), 5));
    // Fn+Esc changed only the current host.
    let states: Vec<u8> = k.fn_inversion.iter().map(|(_, r)| r[1]).collect();
    assert_eq!(states, [0, 1, 1]);
}

#[test]
fn sleeping_keyboard_on_bolt() {
    let (result, left) = probe_fixture("mx-keys-s/bolt-c548-asleep.fcap");
    assert_eq!(left, 0);
    assert_eq!(result.devices[0].ping, Some(Ping::Offline));
}
