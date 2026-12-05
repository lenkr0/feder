//! The write path of a Razer mouse, against a scripted device: plan,
//! consent, backup, write, read back.

use std::time::Duration;

use feder_core::button::{Action, ButtonAssign, HYPERSHIFT};
use feder_core::capture::{Capture, Replay};
use feder_core::db;
use feder_core::guard::hex;
use feder_core::write::{
    self, Backup, ConfigDevice, DeviceSettings, DpiConfig, Storage, WriteConsent, ZoneLight,
};
use feder_core::{DeviceId, Error};
use feder_razer::config::{
    RazerConfig, set_button_request, set_dpi_request, set_dpi_stages_request,
    set_led_brightness_request, set_led_effect_request, set_polling_request,
};
use feder_razer::report::request;

const TXID: u8 = 0x1F;

/// Script of requests and replies, in capture text.
struct Script {
    text: String,
    /// What the LEDs report: (zone, brightness, 0F:82 record).
    lights: Vec<(u8, u8, Vec<u8>)>,
    /// Stored assignments: (control, [normal, HyperShift]).
    buttons: Vec<(u8, [[u8; 7]; 2])>,
    /// The control list (02:84) is read once per device.
    ids_read: bool,
}

const KEY_1: [u8; 7] = [0x02, 2, 0, 0x1E, 0, 0, 0];
const KEY_2: [u8; 7] = [0x02, 2, 0, 0x1F, 0, 0, 0];
const LEFT: [u8; 7] = [0x01, 1, 1, 0, 0, 0, 0];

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
            buttons: vec![
                (0x01, [LEFT, LEFT]),
                (0x40, [KEY_1, KEY_1]),
                (0x41, [KEY_2, KEY_2]),
            ],
            ids_read: false,
        }
    }

    fn button(&mut self, id: u8, functions: [[u8; 7]; 2]) -> &mut Self {
        let slot = self.buttons.iter_mut().find(|b| b.0 == id).unwrap();
        slot.1 = functions;
        self
    }

    /// Reads of `bank` for both layers, as `read_settings` (bank 1) or the
    /// mirror check after a write (bank 0) asks for them.
    fn read_bank(&mut self, bank: u8) -> &mut Self {
        for layer in 0..2u8 {
            for (id, f) in self.buttons.clone() {
                let mut reply = vec![bank, id, 0];
                reply.extend_from_slice(&f[usize::from(layer)]);
                self.ok(&request(TXID, 0x02, 0x8C, 0x0A, &[bank, id, layer]), &reply);
            }
        }
        self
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
        if !self.ids_read {
            self.ids_read = true;
            let mut ids = vec![self.buttons.len() as u8];
            ids.extend(self.buttons.iter().map(|b| b.0));
            self.ok(&request(TXID, 0x02, 0x84, 0x16, &[]), &ids);
        }
        self.read_bank(1)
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
        buttons: Vec::new(),
        ..DeviceSettings::default()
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
        buttons: Vec::new(),
        ..DeviceSettings::default()
    };
    let backup = Backup::new(&info, old.clone());
    let plan = device.plan_restore(&backup).unwrap();
    assert_eq!(
        (&plan.after.dpi, plan.after.polling_hz),
        (&old.dpi, old.polling_hz)
    );
    assert_eq!(plan.steps.len(), 3);
    assert!(plan.notes[0].contains("Restores the backup"));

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
        buttons: Vec::new(),
        ..DeviceSettings::default()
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

fn assign(button: u8, layer: u8, function: [u8; 7]) -> ButtonAssign {
    ButtonAssign {
        button,
        layer,
        function,
    }
}

#[test]
fn buttons_hypershift_layer_first_then_normal_and_mirror_checked() {
    // Side button 1 becomes HyperShift, side button 2 types "1" with HyperShift.
    let wanted_buttons = vec![
        assign(0x01, 0, LEFT),
        assign(0x40, 0, HYPERSHIFT),
        assign(0x41, 0, KEY_2),
        assign(0x01, 1, LEFT),
        assign(0x40, 1, KEY_1),
        assign(0x41, 1, KEY_1),
    ];
    let mut script = Script::new();
    script.read_settings(&STAGES, 2, 0x01); // plan
    // plan checks the device mode before button writes
    script.ok(&request(TXID, 0x00, 0x84, 0x02, &[]), &[0x00, 0x00]);
    script.read_settings(&STAGES, 2, 0x01); // backup
    script
        .echo(&set_button_request(TXID, &assign(0x41, 1, KEY_1)))
        .echo(&set_button_request(TXID, &assign(0x40, 0, HYPERSHIFT)))
        .echo(&set_button_request(TXID, &assign(0x41, 0, KEY_2)))
        .button(0x40, [HYPERSHIFT, KEY_1])
        .button(0x41, [KEY_2, KEY_1])
        .read_settings(&STAGES, 2, 0x01) // read back
        .read_bank(0); // mirror
    let mut device = script.device();
    let wanted = DeviceSettings {
        dpi: None,
        polling_hz: None,
        lighting: Vec::new(),
        buttons: wanted_buttons,
        ..DeviceSettings::default()
    };
    let plan = device.plan(&wanted).unwrap();
    let order: Vec<(u8, u8)> = plan
        .steps
        .iter()
        .map(|s| (s.report[10], s.report[11]))
        .collect();
    assert_eq!(
        order,
        [(0x41, 1), (0x40, 0), (0x41, 0)],
        "HyperShift layer first"
    );
    assert!(plan.notes.iter().any(|n| n.contains("left mouse button")));
    assert_eq!(
        Action::decode(plan.after.buttons[1].function),
        Action::HyperShift
    );

    let dir = temp_dir("razer-buttons");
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

#[test]
fn the_left_button_is_never_changed() {
    let mut script = Script::new();
    script.read_settings(&STAGES, 2, 0x01);
    let mut device = script.device();
    let wanted = DeviceSettings {
        buttons: vec![
            assign(0x01, 0, KEY_1),
            assign(0x40, 0, KEY_1),
            assign(0x41, 0, KEY_2),
            assign(0x01, 1, LEFT),
            assign(0x40, 1, KEY_1),
            assign(0x41, 1, KEY_2),
        ],
        ..DeviceSettings::default()
    };
    let err = device.plan(&wanted).unwrap_err();
    assert!(matches!(err, Error::Refused(_)), "{err}");
}
