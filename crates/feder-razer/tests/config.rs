//! The write path of a Razer mouse, against a scripted device: plan,
//! consent, backup, write, read back.

use std::time::Duration;

use feder_core::capture::{Capture, Replay};
use feder_core::db;
use feder_core::guard::hex;
use feder_core::write::{
    self, Backup, ConfigDevice, DeviceSettings, DpiConfig, Storage, WriteConsent, ZoneLight,
};
use feder_core::{DeviceId, Error};
use feder_razer::config::{
    RazerConfig, set_dpi_request, set_dpi_stages_request, set_led_brightness_request,
    set_led_effect_request, set_polling_request,
};
use feder_razer::report::request;

const TXID: u8 = 0x1F;

/// Script of requests and replies, in capture text.
struct Script {
    text: String,
    /// What the LEDs report: (zone, brightness, 0F:82 record).
    lights: Vec<(u8, u8, Vec<u8>)>,
}

/// Effect record of the Naga X as read on 2026-11-27: spectrum.
fn spectrum(zone: u8) -> Vec<u8> {
    vec![0x00, zone, 0x03, 0x01, 0x28, 0x00, 0, 0, 0, 0, 0, 0]
}

impl Script {
    fn new() -> Self {
        Script {
            text: "feder-capture 1\nvid = \"1532\"\npid = \"0096\"\ninterface = \"3\"\n\
                   product = \"Razer Naga X\"\ncollections = \"000C:0001/0/0/91\"\n---\n"
                .into(),
            lights: vec![(0x01, 0xA8, spectrum(0x01)), (0x11, 0xA8, spectrum(0x11))],
        }
    }

    fn light(&mut self, zone: u8, brightness: u8, record: Vec<u8>) -> &mut Self {
        let slot = self.lights.iter_mut().find(|l| l.0 == zone).unwrap();
        *slot = (zone, brightness, record);
        self
    }

    /// The device answers `req` with status 2 (success) and `args`.
    fn ok(&mut self, req: &[u8], args: &[u8]) -> &mut Self {
        let mut reply = request(req[2], req[7], req[8], req[6], args);
        reply[1] = 0x02;
        self.text
            .push_str(&format!("fs {}\nfg {}\n", hex(req), hex(&reply)));
        self
    }

    /// The device echoes a setting request.
    fn echo(&mut self, req: &[u8]) -> &mut Self {
        let args = req[9..89].to_vec();
        self.ok(req, &args)
    }

    fn read_settings(&mut self, stages: &[u16], active: u8, polling_code: u8) -> &mut Self {
        let mut args = vec![0x01, active, stages.len() as u8];
        for (i, &v) in stages.iter().enumerate() {
            let [hi, lo] = v.to_be_bytes();
            args.extend_from_slice(&[i as u8 + 1, hi, lo, hi, lo, 0, 0]);
        }
        self.ok(&request(TXID, 0x04, 0x86, 0x26, &[0x01]), &args);
        self.ok(&request(TXID, 0x00, 0x85, 0x01, &[]), &[polling_code]);
        for (zone, brightness, record) in self.lights.clone() {
            self.ok(
                &request(TXID, 0x0F, 0x84, 0x03, &[0x01, zone, 0x00]),
                &[0x01, zone, brightness],
            );
            self.ok(&request(TXID, 0x0F, 0x82, 0x0C, &[0x01, zone]), &record);
        }
        self
    }

    fn device(&self) -> RazerConfig {
        let replay = Replay::new(&Capture::parse(&self.text).unwrap()).unwrap();
        let def = db::by_id("razer-naga-x").unwrap();
        RazerConfig::new(DeviceId::new("razer:test"), def, Box::new(replay))
            .with_delay(Duration::ZERO)
    }
}

const STAGES: [u16; 5] = [400, 800, 1600, 3200, 6400];

fn wanted() -> DeviceSettings {
    DeviceSettings {
        dpi: Some(DpiConfig {
            stages: vec![400, 1200, 2400],
            active: 1,
        }),
        polling_hz: Some(500),
        lighting: Vec::new(),
    }
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("feder-{name}-{}", std::process::id()))
}

#[test]
fn plan_backup_write_and_read_back() {
    let after = wanted();
    let mut script = Script::new();
    script
        .read_settings(&STAGES, 2, 0x01) // plan
        .read_settings(&STAGES, 2, 0x01) // backup in apply()
        .echo(&set_dpi_stages_request(TXID, after.dpi.as_ref().unwrap()))
        .echo(&set_dpi_request(TXID, 1200))
        .echo(&set_polling_request(TXID, 500).unwrap())
        .read_settings(&[400, 1200, 2400], 2, 0x02); // read back
    let mut device = script.device();

    let plan = device.plan(&after).unwrap();
    assert_eq!(plan.storage, Storage::Persistent);
    assert_eq!(
        plan.before.dpi,
        Some(DpiConfig {
            stages: STAGES.iter().map(|&v| u32::from(v)).collect(),
            active: 1
        })
    );
    assert_eq!(
        (&plan.after.dpi, plan.after.polling_hz),
        (&after.dpi, after.polling_hz)
    );
    assert_eq!(
        plan.after.lighting, plan.before.lighting,
        "lighting untouched"
    );
    assert_eq!(plan.steps.len(), 3);
    assert!(
        plan.steps[0]
            .short_hex()
            .starts_with("00 00 1F 00 00 00 18 04 06 01 02 03 00 01 90")
    );

    let dir = temp_dir("razer-apply");
    let applied = write::apply(
        &mut device,
        &plan,
        WriteConsent::confirmed_by_user(&plan),
        &dir,
    )
    .unwrap();
    assert!(applied.verified(&plan), "{:?}", applied.outcome);
    let backup = Backup::load(&applied.backup).unwrap();
    assert_eq!(backup.device, "razer-naga-x");
    assert_eq!(backup.settings, plan.before);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn nothing_is_sent_without_matching_consent_or_after_a_change() {
    let mut script = Script::new();
    script
        .read_settings(&STAGES, 2, 0x01) // plan
        .read_settings(&STAGES, 3, 0x01); // apply(): the user pressed the DPI button
    let mut device = script.device();
    let plan = device.plan(&wanted()).unwrap();

    let dir = temp_dir("razer-refuse");
    // Consent for a different plan: refused before anything is read.
    let stranger = feder_core::write::WritePlan::new(
        Default::default(),
        Default::default(),
        vec![],
        Storage::Volatile,
    );
    let err = write::apply(
        &mut device,
        &plan,
        WriteConsent::confirmed_by_user(&stranger),
        &dir,
    )
    .unwrap_err();
    assert!(matches!(err, Error::Refused(_)), "{err}");

    // The device changed since planning: refused, nothing written, no backup.
    let err = write::apply(
        &mut device,
        &plan,
        WriteConsent::confirmed_by_user(&plan),
        &dir,
    )
    .unwrap_err();
    assert!(matches!(err, Error::Refused(_)), "{err}");
    assert!(!dir.exists());
}

#[test]
fn restoring_a_backup_plans_the_old_values() {
    let mut script = Script::new();
    script.read_settings(&[400, 1200, 2400], 2, 0x02);
    let mut device = script.device();
    let info = device.info().clone();
    let old = DeviceSettings {
        dpi: Some(DpiConfig {
            stages: STAGES.iter().map(|&v| u32::from(v)).collect(),
            active: 2,
        }),
        polling_hz: Some(1000),
        lighting: Vec::new(),
    };
    let backup = Backup::new(&info, old.clone());
    let plan = device.plan_restore(&backup).unwrap();
    assert_eq!(
        (&plan.after.dpi, plan.after.polling_hz),
        (&old.dpi, old.polling_hz)
    );
    assert_eq!(plan.steps.len(), 3);
    assert!(plan.notes[0].contains("Stellt die Sicherung"));

    let mut foreign = backup.clone();
    foreign.device = "razer-deathadder-essential".into();
    assert!(device.plan_restore(&foreign).is_err());
}

#[test]
fn lighting_is_planned_written_and_read_back() {
    let red = ZoneLight {
        zone: 0x01,
        brightness: 0xFF,
        effect: ZoneLight::STATIC,
        flags: 0x00,
        rate: 0x28,
        colors: vec![[0xFF, 0x00, 0x00]],
    };
    let mut script = Script::new();
    script
        .read_settings(&STAGES, 2, 0x01)
        .read_settings(&STAGES, 2, 0x01)
        .echo(&set_led_effect_request(TXID, &red))
        .echo(&set_led_brightness_request(TXID, 0x01, 0xFF))
        .light(
            0x01,
            0xFF,
            vec![
                0x00, 0x01, 0x01, 0x00, 0x28, 0x01, 0xFF, 0x00, 0x00, 0, 0, 0,
            ],
        )
        .read_settings(&STAGES, 2, 0x01);
    let mut device = script.device();
    let side = ZoneLight {
        zone: 0x11,
        brightness: 0xA8,
        effect: ZoneLight::SPECTRUM,
        flags: 0x01,
        rate: 0x28,
        colors: Vec::new(),
    };
    let wanted = DeviceSettings {
        dpi: None,
        polling_hz: None,
        lighting: vec![red.clone(), side],
    };
    let plan = device.plan(&wanted).unwrap();
    assert_eq!(plan.steps.len(), 2, "only the scroll wheel changes");
    let effect = &plan.steps[0].report;
    assert_eq!(
        &effect[6..18],
        &[
            0x09, 0x0F, 0x02, 0x01, 0x01, 0x01, 0x00, 0x28, 0x01, 0xFF, 0x00, 0x00
        ]
    );
    let brightness = &plan.steps[1].report;
    assert_eq!(&brightness[6..12], &[0x03, 0x0F, 0x04, 0x01, 0x01, 0xFF]);

    let dir = temp_dir("razer-light");
    let applied = write::apply(
        &mut device,
        &plan,
        WriteConsent::confirmed_by_user(&plan),
        &dir,
    )
    .unwrap();
    assert!(applied.verified(&plan), "{:?}", applied.outcome);
    std::fs::remove_dir_all(&dir).unwrap();
}
