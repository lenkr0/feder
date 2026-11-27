//! Razer mice in the configuration window: DPI, DPI stages and polling rate.
//!
//! Setting commands use VARSTORE (0x01), the storage Razer's own software
//! uses for settings the mouse keeps. Command layouts were checked against
//! OpenNaga (MIT) and secbird (MIT/Apache-2.0); see `docs/protocols/razer.md`.

use std::time::Duration;

use feder_core::db::{self, DeviceDef, Led};
use feder_core::guard::WriteGate;
use feder_core::transport::{HidInfo, HidProvider, HidTransport, OpenMode};
use feder_core::write::{
    Backup, ConfigDevice, DeviceSettings, DpiConfig, Storage, WriteConsent, WritePlan, WriteStep,
    ZoneLight,
};
use feder_core::{
    Battery, Capability, CapabilityKind, ChargeState, Connection, DeviceId, DeviceInfo, Error,
    Family, LightZone, Result,
};

use crate::report::{self, BUFFER_LEN};
use crate::{Razer, RazerError, RazerPolicy, battery_percent, is_control_collection, is_razer};

/// Settings the mouse keeps (Razer "VARSTORE").
const VARSTORE: u8 = 0x01;
/// Polling rates of all supported Razer mice.
pub const RATES_HZ: [u16; 3] = [125, 500, 1000];
/// Lowest DPI and DPI step offered.
pub const MIN_DPI: u32 = 100;
pub const DPI_STEP: u32 = 50;
/// Most DPI stages a Razer mouse stores.
pub const MAX_STAGES: u8 = 5;

fn polling_code(hz: u16) -> Option<u8> {
    match hz {
        1000 => Some(0x01),
        500 => Some(0x02),
        125 => Some(0x08),
        _ => None,
    }
}

fn dpi_bytes(dpi: u32) -> [u8; 2] {
    u16::try_from(dpi).unwrap_or(u16::MAX).to_be_bytes()
}

/// Request: set the current DPI (X = Y).
pub fn set_dpi_request(txid: u8, dpi: u32) -> [u8; BUFFER_LEN] {
    let [hi, lo] = dpi_bytes(dpi);
    report::request(txid, 0x04, 0x05, 7, &[VARSTORE, hi, lo, hi, lo, 0, 0])
}

/// Request: set the DPI stages. Stage IDs are 0-based in SET (the mouse
/// reports them 1-based); the active stage is 1-based.
pub fn set_dpi_stages_request(txid: u8, dpi: &DpiConfig) -> [u8; BUFFER_LEN] {
    let count = dpi.stages.len().min(usize::from(MAX_STAGES));
    let mut args = vec![VARSTORE, (dpi.active + 1) as u8, count as u8];
    for (i, &value) in dpi.stages.iter().take(count).enumerate() {
        let [hi, lo] = dpi_bytes(value);
        args.extend_from_slice(&[i as u8, hi, lo, hi, lo, 0, 0]);
    }
    report::request(txid, 0x04, 0x06, (7 * count + 3) as u8, &args)
}

/// Request: set the effect of one LED (0F:02): `[store, led, effect, flags,
/// rate, colour count, r, g, b, ...]`, the layout 0F:82 reports.
pub fn set_led_effect_request(txid: u8, light: &ZoneLight) -> [u8; BUFFER_LEN] {
    let colors = &light.colors[..light.colors.len().min(2)];
    let mut args = vec![
        VARSTORE,
        light.zone,
        light.effect,
        light.flags,
        light.rate,
        colors.len() as u8,
    ];
    args.extend(colors.iter().flatten());
    report::request(txid, 0x0F, 0x02, args.len() as u8, &args)
}

/// Request: set the brightness of one LED (0F:04).
pub fn set_led_brightness_request(txid: u8, zone: u8, level: u8) -> [u8; BUFFER_LEN] {
    report::request(txid, 0x0F, 0x04, 0x03, &[VARSTORE, zone, level])
}

/// Decodes an effect record of 0F:82.
fn parse_effect(zone: u8, brightness: u8, a: &[u8]) -> ZoneLight {
    let count = usize::from(a[5]).min(2);
    ZoneLight {
        zone,
        brightness,
        effect: a[2],
        flags: a[3],
        rate: a[4],
        colors: (0..count)
            .map(|i| [a[6 + 3 * i], a[7 + 3 * i], a[8 + 3 * i]])
            .collect(),
    }
}

/// Request: set the polling rate.
pub fn set_polling_request(txid: u8, hz: u16) -> Option<[u8; BUFFER_LEN]> {
    polling_code(hz).map(|code| report::request(txid, 0x00, 0x05, 1, &[code]))
}

fn definition(info: &HidInfo) -> Option<&'static DeviceDef> {
    db::find_usb(
        info.vid,
        info.pid,
        info.interface,
        None,
        info.product.as_deref(),
    )
    .or_else(|| db::find_usb(info.vid, info.pid, None, None, None))
    .filter(|d| d.family == Family::Razer && d.razer.is_some())
}

/// Opens every Razer mouse from the device database for configuration.
pub fn find(provider: &dyn HidProvider) -> Vec<Box<dyn ConfigDevice>> {
    let Ok(candidates) = provider.list() else {
        return Vec::new();
    };
    let mut devices: Vec<Box<dyn ConfigDevice>> = Vec::new();
    for c in candidates.into_iter().filter(|c| is_razer(&c.info)) {
        let Some(def) = definition(&c.info) else {
            continue;
        };
        match provider.open(&c.key, OpenMode::FeatureOnly, &is_control_collection) {
            Ok(transport) => {
                let id = DeviceId::new(format!("razer:{}", c.key));
                devices.push(Box::new(RazerConfig::new(id, def, transport)));
            }
            Err(e) => log::warn!("cannot open {}: {e}", def.name),
        }
    }
    devices
}

type Session = Razer<WriteGate<Box<dyn HidTransport>>>;

/// A Razer mouse opened by the configuration window.
#[derive(Debug)]
pub struct RazerConfig {
    info: DeviceInfo,
    session: Session,
    has_battery: bool,
    capabilities: Vec<Capability>,
    /// The mouse answers 04:86 (DPI stages).
    stages: Option<bool>,
    leds: &'static [Led],
}

impl RazerConfig {
    pub fn new(id: DeviceId, def: &'static DeviceDef, transport: Box<dyn HidTransport>) -> Self {
        let params = def.razer.expect("Razer definitions carry Razer parameters");
        let has_battery = def.has(CapabilityKind::Battery);
        let mut capabilities = vec![
            Capability::Dpi {
                min: MIN_DPI,
                max: params.max_dpi,
                step: DPI_STEP,
                max_stages: MAX_STAGES,
            },
            Capability::PollingRate {
                rates_hz: RATES_HZ.to_vec(),
            },
        ];
        if !params.leds.is_empty() {
            capabilities.push(Capability::Lighting {
                zones: params
                    .leds
                    .iter()
                    .map(|l| LightZone {
                        id: l.id,
                        name: l.name.to_owned(),
                        rgb: l.rgb,
                    })
                    .collect(),
            });
        }
        RazerConfig {
            info: DeviceInfo {
                id,
                name: def.name.to_owned(),
                short_name: def.short_name.to_owned(),
                kind: def.kind,
                family: Family::Razer,
                connection: if has_battery {
                    Connection::Receiver
                } else {
                    Connection::Usb
                },
                db_id: Some(def.id),
            },
            session: Razer::new(
                WriteGate::new(transport, Box::new(RazerPolicy)),
                params.txid,
                Duration::from_millis(u64::from(params.delay_ms)),
            ),
            has_battery,
            capabilities,
            stages: None,
            leds: params.leds,
        }
    }

    /// Uses a different request delay (`Duration::ZERO` for replays).
    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.session.set_delay(delay);
        self
    }

    fn read_dpi(&mut self) -> std::result::Result<DpiConfig, RazerError> {
        if self.stages != Some(false) {
            match self.session.dpi_stages() {
                Ok((active, stages)) if !stages.is_empty() => {
                    self.stages = Some(true);
                    return Ok(DpiConfig {
                        stages: stages.iter().map(|&(x, _)| u32::from(x)).collect(),
                        active: usize::from(active.max(1) - 1).min(stages.len() - 1),
                    });
                }
                Ok(_) | Err(RazerError::Unsupported) => self.stages = Some(false),
                Err(e) => return Err(e),
            }
        }
        let (x, _) = self.session.dpi()?;
        Ok(DpiConfig {
            stages: vec![u32::from(x)],
            active: 0,
        })
    }

    /// Brightness and effect of every LED.
    fn read_lighting(&mut self) -> std::result::Result<Vec<ZoneLight>, RazerError> {
        let mut lights = Vec::new();
        for led in self.leds {
            let brightness = self.session.led_brightness(led.id)?;
            let record = self.session.led_effect(led.id)?;
            lights.push(parse_effect(led.id, brightness, &record));
        }
        Ok(lights)
    }

    fn steps(&self, before: &DeviceSettings, after: &DeviceSettings) -> Result<Vec<WriteStep>> {
        let txid = self.session.txid();
        let mut steps = Vec::new();
        if after.dpi != before.dpi
            && let Some(dpi) = &after.dpi
        {
            if self.stages == Some(true) {
                steps.push(WriteStep {
                    label: "set DPI stages (Razer 04:06, VARSTORE)".into(),
                    report: set_dpi_stages_request(txid, dpi).to_vec(),
                });
            }
            let current = dpi.current().ok_or(Error::Unsupported)?;
            steps.push(WriteStep {
                label: format!("set current DPI to {current} (Razer 04:05, VARSTORE)"),
                report: set_dpi_request(txid, current).to_vec(),
            });
        }
        if after.polling_hz != before.polling_hz
            && let Some(hz) = after.polling_hz
        {
            let report = set_polling_request(txid, hz).ok_or(Error::Unsupported)?;
            steps.push(WriteStep {
                label: format!("set polling rate to {hz} Hz (Razer 00:05)"),
                report: report.to_vec(),
            });
        }
        for light in &after.lighting {
            let old = before.lighting.iter().find(|l| l.zone == light.zone);
            let name = self
                .leds
                .iter()
                .find(|l| l.id == light.zone)
                .map_or("LED", |l| l.name);
            let effect_changed = old.is_none_or(|o| {
                (o.effect, o.flags, o.rate, &o.colors)
                    != (light.effect, light.flags, light.rate, &light.colors)
            });
            if effect_changed {
                steps.push(WriteStep {
                    label: format!("set effect of {name} (Razer 0F:02, VARSTORE)"),
                    report: set_led_effect_request(txid, light).to_vec(),
                });
            }
            if old.is_none_or(|o| o.brightness != light.brightness) {
                steps.push(WriteStep {
                    label: format!(
                        "set brightness of {name} to {} (Razer 0F:04, VARSTORE)",
                        light.brightness
                    ),
                    report: set_led_brightness_request(txid, light.zone, light.brightness).to_vec(),
                });
            }
        }
        Ok(steps)
    }

    fn plan_to(&mut self, wanted: &DeviceSettings) -> Result<WritePlan> {
        wanted.validate(&self.capabilities)?;
        let before = self.read_settings()?;
        if self.stages == Some(false) && wanted.dpi.as_ref().is_some_and(|d| d.stages.len() > 1) {
            return Err(Error::InvalidData(
                "this mouse does not store DPI stages".into(),
            ));
        }
        if !wanted.lighting.is_empty()
            && wanted
                .lighting
                .iter()
                .map(|l| l.zone)
                .ne(before.lighting.iter().map(|l| l.zone))
        {
            return Err(Error::InvalidData(
                "lighting zones do not match the device".into(),
            ));
        }
        let after = DeviceSettings {
            dpi: wanted.dpi.clone().or_else(|| before.dpi.clone()),
            polling_hz: wanted.polling_hz.or(before.polling_hz),
            lighting: if wanted.lighting.is_empty() {
                before.lighting.clone()
            } else {
                wanted.lighting.clone()
            },
        };
        let steps = self.steps(&before, &after)?;
        Ok(WritePlan::new(before, after, steps, Storage::Persistent))
    }
}

impl ConfigDevice for RazerConfig {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    fn battery(&mut self) -> Option<Battery> {
        if !self.has_battery {
            return None;
        }
        self.session
            .battery_raw()
            .ok()
            .map(|raw| Battery::new(battery_percent(raw), ChargeState::Unknown))
    }

    fn read_settings(&mut self) -> Result<DeviceSettings> {
        let dpi = self.read_dpi()?;
        let polling_hz = self.session.polling_hz()?;
        let lighting = self.read_lighting()?;
        Ok(DeviceSettings {
            dpi: Some(dpi),
            polling_hz,
            lighting,
        })
    }

    fn backup(&mut self) -> Result<Backup> {
        let settings = self.read_settings()?;
        Ok(Backup::new(&self.info, settings))
    }

    fn plan(&mut self, wanted: &DeviceSettings) -> Result<WritePlan> {
        self.plan_to(wanted)
    }

    fn plan_restore(&mut self, backup: &Backup) -> Result<WritePlan> {
        if Some(backup.device.as_str()) != self.info.db_id {
            return Err(Error::InvalidData(format!(
                "backup of {} does not fit {}",
                backup.name, self.info.name
            )));
        }
        Ok(self.plan_to(&backup.settings)?.with_note(format!(
            "Stellt die Sicherung vom {} wieder her.",
            backup.created
        )))
    }

    fn execute(&mut self, plan: &WritePlan, consent: &WriteConsent) -> Result<DeviceSettings> {
        if !consent.covers(plan) {
            return Err(Error::Refused(
                "the confirmation is for another plan".into(),
            ));
        }
        self.session.transport().arm(consent);
        let mut result = Ok(());
        for step in &plan.steps {
            if let Err(e) = self.session.send(&step.report) {
                result = Err(Error::Protocol(format!("{}: {e}", step.label)));
                break;
            }
        }
        self.session.transport().disarm();
        result?;
        self.read_settings()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::parse;

    #[test]
    fn requests_match_the_documented_layout() {
        let r = set_dpi_request(0x1F, 1600);
        let p = parse(&r).unwrap();
        assert_eq!((p.class, p.id, p.size), (0x04, 0x05, 7));
        assert_eq!(&p.args[..7], &[0x01, 0x06, 0x40, 0x06, 0x40, 0, 0]);

        let dpi = DpiConfig {
            stages: vec![400, 800, 1600],
            active: 1,
        };
        let p = parse(&set_dpi_stages_request(0xFF, &dpi)).unwrap();
        assert_eq!((p.txid, p.class, p.id, p.size), (0xFF, 0x04, 0x06, 24));
        assert_eq!(
            &p.args[..24],
            &[
                0x01, 2, 3, // store, active (1-based), count
                0, 0x01, 0x90, 0x01, 0x90, 0, 0, // stage ids 0-based
                1, 0x03, 0x20, 0x03, 0x20, 0, 0, //
                2, 0x06, 0x40, 0x06, 0x40, 0, 0,
            ]
        );

        let p = parse(&set_polling_request(0x1F, 500).unwrap()).unwrap();
        assert_eq!((p.class, p.id, p.size, p.args[0]), (0x00, 0x05, 1, 0x02));
        assert!(set_polling_request(0x1F, 250).is_none());
    }
}
