//! Replays the read-only onboard-profile capture of a PRO X SUPERLIGHT 2
//! (receiver 046D:C54D, profile format 7), recorded on 2026-11-27.

use feder_core::capture::{Capture, Replay};
use feder_core::guard::ReadOnly;
use feder_hidpp::onboard::{self, Layout};
use feder_hidpp::probe::{self, Options};
use feder_hidpp::{HidppPolicy, SWID_PROBE, Session};

#[test]
fn format_7_profile_is_read_and_decoded() {
    let path = format!(
        "{}/../../fixtures/hidpp/pro-x-superlight-2/receiver-c54d-onboard.fcap",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap();
    let replay = Replay::new(&Capture::parse(&text).unwrap()).unwrap();
    let guarded = ReadOnly::new(replay, Box::new(HidppPolicy::new(SWID_PROBE)));
    let mut session = Session::new(guarded, SWID_PROBE);
    let result = probe::run_with(&mut session, Options::default());
    assert_eq!(session.into_inner().into_inner().remaining(), 0);

    let mouse = &result.devices[0];
    assert!(mouse.errors.is_empty(), "{:?}", mouse.errors);
    assert_eq!(mouse.dpi.as_ref().map(|d| d.current), Some(800));
    let o = mouse.onboard.as_ref().expect("onboard profiles");
    assert_eq!(
        (o.info.format, o.info.profiles, o.info.sector_size),
        (7, 5, 255)
    );
    assert_eq!(o.info.layout(), Some(Layout::Extended));
    assert_eq!(o.active, 0x0001);
    assert!(onboard::crc_ok(&o.directory));
    assert!(onboard::crc_ok(&o.profile));
    let v = o.values.as_ref().unwrap();
    assert_eq!(v.dpi_stages, [800, 1200, 1600, 2400, 3200]);
    assert_eq!(v.dpi_stages[v.default_stage], 800);
    assert_eq!(v.rate_hz, 1000);
    // Bytes 0 and 1 (wireless and wired rate index) are both 3 = 1000 Hz.
    assert_eq!(&o.profile[0..2], &[3, 3]);
}
