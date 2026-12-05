//! Logitech mice in the configuration window: DPI stages, default stage and
//! report rate, stored in the active onboard profile (flash). Keyboards are
//! in [`crate::keyboard`].
//!
//! A plan rewrites the whole active profile sector: the bytes read from the
//! mouse with only these fields changed and a new CRC. After writing, the
//! sector is read back and compared byte for byte. The backup keeps the
//! original sector image, so a restore writes back exactly what was there.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use feder_core::db;
use feder_core::guard::{WriteGate, hex};
use feder_core::transport::{HidProvider, HidTransport, OpenMode};
use feder_core::write::{
    Backup, ConfigDevice, DeviceSettings, DpiConfig, Storage, WriteConsent, WritePlan, WriteStep,
};
use feder_core::{
    Battery, Capability, Connection, DeviceId, DeviceInfo, DeviceKind, Error, Family, Result, tr,
    trf,
};

use crate::features::ONBOARD_PROFILES;
use crate::onboard::{self, Layout, OnboardInfo, ProfileValues};
use crate::probe::{self, DeviceReport, Options};
use crate::session::Ping;
use crate::settings::DpiInfo;
use crate::{
    HidppError, HidppPolicy, INDEX_SELF, SWID_CONFIG, Session, is_hidpp, is_hidpp_collection,
};

pub(crate) type Shared = Arc<Mutex<Session<WriteGate<Box<dyn HidTransport>>>>>;

/// Timeout for each report of a flash write (the end packet erases and
/// programs the sector).
const WRITE_TIMEOUT: Duration = Duration::from_secs(3);
/// How long the window waits for a sleeping device to answer its ping.
const WAKE_TIMEOUT: Duration = Duration::from_millis(400);
/// DPI step offered when the sensor has several ranges.
const DEFAULT_DPI_STEP: u32 = 50;

/// Profile formats whose writing was verified on a real mouse (2026-11-27):
/// 4 = PRO X SUPERLIGHT, 7 = PRO X SUPERLIGHT 2. Mice with other formats are
/// shown but not written until one of them has been tested.
fn writable(format: u8) -> bool {
    matches!(format, 4 | 7)
}

fn not_verified() -> Error {
    Error::Refused(
        tr!(
            "Writing this mouse's profile format has not been tested on a real device yet; for now, Feder only shows the values.",
            "Schreiben ist für das Profilformat dieser Maus noch nicht am Gerät geprüft; Feder zeigt die Werte vorerst nur an."
        )
        .into(),
    )
}

/// Key of a backup's raw sector image.
fn raw_key(sector: u16) -> String {
    format!("sector {sector:04X}")
}

/// Opens every HID++ interface and returns the mice whose active onboard
/// profile Feder can edit and the keyboards with a backlight or F-key mode.
pub fn find(provider: &dyn HidProvider) -> Vec<Box<dyn ConfigDevice>> {
    let Ok(candidates) = provider.list() else {
        return Vec::new();
    };
    let mut devices: Vec<Box<dyn ConfigDevice>> = Vec::new();
    for c in candidates.into_iter().filter(|c| is_hidpp(&c.info)) {
        let transport = match provider.open(&c.key, OpenMode::ReadWrite, &is_hidpp_collection) {
            Ok(t) => t,
            Err(e) => {
                log::warn!("cannot open HID++ interface {}: {e}", c.info.describe());
                continue;
            }
        };
        let receiver = db::receiver(c.info.vid, c.info.pid).is_some();
        let gate = WriteGate::new(transport, Box::new(HidppPolicy::new(SWID_CONFIG)));
        let mut session = Session::new(gate, SWID_CONFIG);
        let result = probe::run_with(
            &mut session,
            Options {
                settings: true,
                onboard: true,
                keyboard: true,
            },
        );
        let shared: Shared = Arc::new(Mutex::new(session));
        for report in result.devices {
            if let Some(sleeping) = SleepingDevice::new(&c.key, receiver, &report, shared.clone()) {
                devices.push(Box::new(sleeping));
            } else if let Some(keyboard) =
                crate::keyboard::KeyboardConfig::new(&c.key, receiver, &report, shared.clone())
            {
                devices.push(Box::new(keyboard));
            } else if let Some(mouse) = HidppConfig::new(&c.key, receiver, report, shared.clone()) {
                devices.push(Box::new(mouse));
            }
        }
    }
    devices
}

/// Name, kind and connection of a device from its probe report and the
/// device database. `None` if neither knows its name.
pub(crate) fn device_info(
    key: &str,
    receiver: bool,
    report: &DeviceReport,
    kind: DeviceKind,
) -> Option<DeviceInfo> {
    let def = report
        .wpid
        .and_then(db::find_wireless)
        .or_else(|| report.db_id.and_then(db::by_id));
    let name = def
        .map(|d| d.name.to_owned())
        .or_else(|| report.name.clone())?;
    Some(DeviceInfo {
        id: DeviceId::new(format!("hidpp:{key}:{:02X}", report.index)),
        short_name: def.map_or_else(|| name.clone(), |d| d.short_name.to_owned()),
        name,
        kind: def.map_or(kind, |d| d.kind),
        family: Family::HidPp,
        connection: if receiver && report.index != INDEX_SELF {
            Connection::Receiver
        } else {
            Connection::Usb
        },
        db_id: def.map(|d| d.id),
    })
}

/// A known device behind a receiver that did not answer the ping (asleep,
/// switched off or out of range). The window lists it so the user knows to
/// wake it, and asks [`ConfigDevice::woke_up`] every few seconds.
pub struct SleepingDevice {
    info: DeviceInfo,
    dev: u8,
    session: Shared,
}

impl std::fmt::Debug for SleepingDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SleepingDevice")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

impl SleepingDevice {
    /// `Some` for an offline device the database knows by its wireless ID.
    pub(crate) fn new(
        key: &str,
        receiver: bool,
        report: &DeviceReport,
        session: Shared,
    ) -> Option<Self> {
        if report.ping != Some(Ping::Offline) || report.wpid.and_then(db::find_wireless).is_none() {
            return None;
        }
        Some(SleepingDevice {
            info: device_info(key, receiver, report, DeviceKind::Other)?,
            dev: report.index,
            session,
        })
    }
}

fn asleep_error() -> Error {
    Error::Refused("the device is asleep".into())
}

impl ConfigDevice for SleepingDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn capabilities(&self) -> &[Capability] {
        &[]
    }

    fn asleep(&self) -> bool {
        true
    }

    fn woke_up(&mut self) -> bool {
        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        // A sleeping device does not answer at all; keep the window responsive.
        let timeout = session.timeout();
        session.set_timeout(WAKE_TIMEOUT);
        let awake = matches!(session.ping(self.dev), Ok(Ping::V2 { .. }));
        session.set_timeout(timeout);
        awake
    }

    fn read_settings(&mut self) -> Result<DeviceSettings> {
        Err(asleep_error())
    }

    fn backup(&mut self) -> Result<Backup> {
        Err(asleep_error())
    }

    fn plan(&mut self, _wanted: &DeviceSettings) -> Result<WritePlan> {
        Err(asleep_error())
    }

    fn plan_restore(&mut self, _backup: &Backup) -> Result<WritePlan> {
        Err(asleep_error())
    }

    fn execute(&mut self, _plan: &WritePlan, _consent: &WriteConsent) -> Result<DeviceSettings> {
        Err(asleep_error())
    }
}

/// A Logitech mouse with an editable onboard profile.
pub struct HidppConfig {
    info: DeviceInfo,
    capabilities: Vec<Capability>,
    battery: Option<Battery>,
    dpi: DpiInfo,
    onboard: OnboardInfo,
    layout: Layout,
    dev: u8,
    feature: u8,
    session: Shared,
}

impl std::fmt::Debug for HidppConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HidppConfig")
            .field("info", &self.info)
            .field("onboard", &self.onboard)
            .finish_non_exhaustive()
    }
}

impl HidppConfig {
    /// Builds the device from a probe report, or `None` if Feder cannot edit
    /// it (no onboard profiles, unknown layout, no DPI or rate feature).
    fn new(key: &str, receiver: bool, report: DeviceReport, session: Shared) -> Option<Self> {
        let onboard = report.onboard.as_ref()?;
        let layout = onboard.info.layout()?;
        let dpi = report.dpi.clone()?;
        let rate = report.rate.clone()?;
        let feature = Session::<Box<dyn HidTransport>>::find(&report.features, ONBOARD_PROFILES)?;
        let info = device_info(key, receiver, &report, DeviceKind::Mouse)?;
        let step = match dpi.ranges.as_slice() {
            [single] => u32::from(single.step.max(1)),
            _ => DEFAULT_DPI_STEP,
        };
        Some(HidppConfig {
            info,
            capabilities: vec![
                Capability::Dpi {
                    min: u32::from(dpi.min),
                    max: u32::from(dpi.max),
                    step,
                    max_stages: onboard::STAGES as u8,
                },
                Capability::PollingRate {
                    rates_hz: rate.supported_hz.clone(),
                },
            ],
            battery: report.battery,
            dpi,
            onboard: onboard.info,
            layout,
            dev: report.index,
            feature,
            session,
        })
    }

    fn session(&self) -> MutexGuard<'_, Session<WriteGate<Box<dyn HidTransport>>>> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The active profile sector and its content. Fails if the mouse runs a
    /// ROM profile or the sector's CRC is wrong.
    fn active_sector(&self) -> Result<(u16, Vec<u8>)> {
        let mut session = self.session();
        let sector = onboard::current_profile(&mut session, self.dev, self.feature).map_err(err)?;
        if !self.onboard.is_user_profile(sector) {
            return Err(Error::Unsupported);
        }
        let data = onboard::read_sector(
            &mut session,
            self.dev,
            self.feature,
            sector,
            self.onboard.sector_size,
        )
        .map_err(err)?;
        if !onboard::crc_ok(&data) {
            return Err(Error::InvalidData(format!(
                "profile sector {sector:#06X} has an invalid CRC; Feder leaves it alone"
            )));
        }
        Ok((sector, data))
    }

    fn settings_of(&self, data: &[u8]) -> Result<DeviceSettings> {
        let values = onboard::decode(self.layout, data).map_err(Error::InvalidData)?;
        Ok(DeviceSettings {
            dpi: Some(DpiConfig {
                stages: values.dpi_stages.iter().map(|&v| u32::from(v)).collect(),
                active: values.default_stage,
            }),
            polling_hz: Some(values.rate_hz),
            ..DeviceSettings::default()
        })
    }

    /// Nearest DPI value the sensor accepts.
    fn legal_dpi(&self, wanted: u32) -> u16 {
        let wanted = wanted.clamp(u32::from(self.dpi.min), u32::from(self.dpi.max));
        let mut best: Option<u32> = None;
        let mut consider = |v: u32| {
            if best.is_none_or(|b| v.abs_diff(wanted) < b.abs_diff(wanted)) {
                best = Some(v);
            }
        };
        for r in &self.dpi.ranges {
            let (from, to, step) = (u32::from(r.from), u32::from(r.to), u32::from(r.step.max(1)));
            if (from..=to).contains(&wanted) {
                let below = from + (wanted - from) / step * step;
                consider(below);
                if below + step <= to {
                    consider(below + step);
                }
            } else {
                consider(from);
                consider(to);
            }
        }
        for &v in &self.dpi.values {
            consider(u32::from(v));
        }
        best.unwrap_or(wanted) as u16
    }

    fn plan_image(&self, sector: u16, current: &[u8], image: Vec<u8>) -> Result<WritePlan> {
        let before = self.settings_of(current)?;
        let after = self.settings_of(&image)?;
        let steps: Vec<WriteStep> = if image == current {
            Vec::new()
        } else {
            onboard::write_reports(self.dev, self.feature, SWID_CONFIG, sector, &image)
                .into_iter()
                .map(|(label, report)| WriteStep { label, report })
                .collect()
        };
        Ok(WritePlan::new(before, after, steps, Storage::Flash).with_note(trf!(
            "Feder only rewrites profile {} (DPI stages, start stage, polling rate); button assignments and all other bytes stay as they are. The directory and the factory profile are never written.",
            "Feder schreibt nur Profil {} neu (DPI-Stufen, Startstufe, Abfragerate); Tastenbelegung und alle anderen Bytes bleiben, wie sie sind. Verzeichnis und Werksprofil werden nie beschrieben.",
            sector
        )))
    }
}

pub(crate) fn err(e: HidppError) -> Error {
    e.into()
}

impl ConfigDevice for HidppConfig {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    fn battery(&mut self) -> Option<Battery> {
        self.battery
    }

    fn read_settings(&mut self) -> Result<DeviceSettings> {
        let (_, data) = self.active_sector()?;
        self.settings_of(&data)
    }

    fn backup(&mut self) -> Result<Backup> {
        let (sector, data) = self.active_sector()?;
        let mut backup = Backup::new(&self.info, self.settings_of(&data)?);
        backup.raw.insert(raw_key(sector), hex(&data));
        Ok(backup)
    }

    fn plan(&mut self, wanted: &DeviceSettings) -> Result<WritePlan> {
        wanted.validate(&self.capabilities)?;
        if !writable(self.onboard.format) {
            return Err(not_verified());
        }
        let (sector, current) = self.active_sector()?;
        let old = onboard::decode(self.layout, &current).map_err(Error::InvalidData)?;
        let values = ProfileValues {
            dpi_stages: match &wanted.dpi {
                Some(d) => d.stages.iter().map(|&v| self.legal_dpi(v)).collect(),
                None => old.dpi_stages.clone(),
            },
            default_stage: wanted.dpi.as_ref().map_or(old.default_stage, |d| d.active),
            rate_hz: wanted.polling_hz.unwrap_or(old.rate_hz),
        };
        let image = onboard::encode(self.layout, &current, &values).map_err(Error::InvalidData)?;
        self.plan_image(sector, &current, image)
    }

    fn plan_restore(&mut self, backup: &Backup) -> Result<WritePlan> {
        if !writable(self.onboard.format) {
            return Err(not_verified());
        }
        if Some(backup.device.as_str()) != self.info.db_id {
            return Err(Error::InvalidData(format!(
                "backup of {} does not fit {}",
                backup.name, self.info.name
            )));
        }
        let (sector, current) = self.active_sector()?;
        let image = backup
            .raw
            .get(&raw_key(sector))
            .map(|h| parse_hex(h))
            .transpose()?
            .ok_or_else(|| {
                Error::InvalidData(format!(
                    "the backup holds no image of the active profile {sector:#06X}"
                ))
            })?;
        if image.len() != current.len() || !onboard::crc_ok(&image) {
            return Err(Error::InvalidData("the backup image is damaged".into()));
        }
        Ok(self.plan_image(sector, &current, image)?.with_note(trf!(
            "Restores the backup from {}.",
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
        if !writable(self.onboard.format) {
            return Err(not_verified());
        }
        // The image is exactly the data the plan sends.
        let size = usize::from(self.onboard.sector_size);
        let mut expected: Vec<u8> = plan
            .steps
            .iter()
            .filter(|s| s.report.len() > 4 && s.report[3] >> 4 == 7)
            .flat_map(|s| s.report[4..].iter().copied())
            .collect();
        expected.truncate(size);
        if expected.len() != size || !onboard::crc_ok(&expected) {
            return Err(Error::Refused(
                "the plan does not hold a complete sector".into(),
            ));
        }
        let result = {
            let mut session = self.session();
            session.set_timeout(WRITE_TIMEOUT);
            session.transport().arm(consent);
            let mut result = Ok(());
            for step in &plan.steps {
                if let Err(e) = session.call_report(&step.report) {
                    result = Err(Error::Protocol(format!("{}: {e}", step.label)));
                    break;
                }
            }
            session.transport().disarm();
            result
        };
        result?;
        let (_, read) = self.active_sector()?;
        if read != expected {
            let differs = read.iter().zip(&expected).filter(|(a, b)| a != b).count();
            return Err(Error::Protocol(format!(
                "the profile read back differs from what was written in {differs} bytes"
            )));
        }
        self.settings_of(&read)
    }
}

pub(crate) fn parse_hex(text: &str) -> Result<Vec<u8>> {
    text.split_whitespace()
        .map(|b| u8::from_str_radix(b, 16))
        .collect::<std::result::Result<Vec<u8>, _>>()
        .map_err(|e| Error::InvalidData(format!("backup image: {e}")))
}

#[cfg(test)]
mod tests {
    use feder_core::capture::{Capture, Replay};
    use feder_core::guard::ReadOnly;

    use super::*;
    use crate::{SWID_CONFIG, SWID_PROBE};

    fn replay(text: &str) -> Replay {
        Replay::new(&Capture::parse(text).unwrap()).unwrap()
    }

    #[test]
    fn a_sleeping_keyboard_is_listed_and_noticed_when_it_wakes() {
        // The probe of the recorded sleeping MX Keys S finds it offline.
        let path = format!(
            "{}/../../fixtures/hidpp/mx-keys-s/bolt-c548-asleep.fcap",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(path).unwrap();
        let guarded = ReadOnly::new(replay(&text), Box::new(HidppPolicy::new(SWID_PROBE)));
        let mut probe_session = Session::new(guarded, SWID_PROBE);
        let result = probe::run_with(&mut probe_session, Options::default());
        let report = &result.devices[0];
        assert_eq!(report.ping, Some(Ping::Offline));

        // Asleep at the first ping, awake at the second (the session's
        // ping counter starts at 0x5B).
        let script = "feder-capture 1\nvid = \"046D\"\npid = \"C548\"\ninterface = \"2\"\n\
                      collections = \"FF00:0001/7/7/0 FF00:0002/20/20/0\"\n---\n\
                      w  10 01 00 1C 00 00 5B\nto\n\
                      w  10 01 00 1C 00 00 5C\nr  10 01 00 1C 04 05 5C\n";
        let transport: Box<dyn HidTransport> = Box::new(replay(script));
        let gate = WriteGate::new(transport, Box::new(HidppPolicy::new(SWID_CONFIG)));
        let shared: Shared = Arc::new(Mutex::new(Session::new(gate, SWID_CONFIG)));
        let mut sleeping = SleepingDevice::new("test", true, report, shared.clone()).unwrap();
        assert_eq!(sleeping.info().name, "MX Keys S");
        assert_eq!(sleeping.info().kind, DeviceKind::Keyboard);
        assert!(sleeping.asleep());
        assert!(sleeping.capabilities().is_empty());
        assert!(sleeping.read_settings().is_err());
        assert!(!sleeping.woke_up());
        assert!(sleeping.woke_up());
        // The ping did not change the session's timeout.
        let timeout = shared.lock().unwrap().timeout();
        assert_eq!(timeout, Duration::from_millis(800));
    }

    #[test]
    fn awake_or_unknown_devices_are_not_listed_as_sleeping() {
        let script = "feder-capture 1\nvid = \"046D\"\npid = \"C548\"\ninterface = \"2\"\n\
                      collections = \"FF00:0001/7/7/0 FF00:0002/20/20/0\"\n---\n";
        let transport: Box<dyn HidTransport> = Box::new(replay(script));
        let gate = WriteGate::new(transport, Box::new(HidppPolicy::new(SWID_CONFIG)));
        let shared: Shared = Arc::new(Mutex::new(Session::new(gate, SWID_CONFIG)));
        let mut report = probe::DeviceReport {
            index: 1,
            wpid: Some(0xB378),
            db_id: None,
            ping: Some(Ping::V2 { major: 4, minor: 5 }),
            name: None,
            kind: None,
            features: Vec::new(),
            battery: None,
            dpi: None,
            rate: None,
            profile_mode: None,
            onboard: None,
            keyboard: None,
            errors: Vec::new(),
        };
        assert!(SleepingDevice::new("test", true, &report, shared.clone()).is_none());
        report.ping = Some(Ping::Offline);
        report.wpid = Some(0x1234);
        assert!(SleepingDevice::new("test", true, &report, shared).is_none());
    }

    #[test]
    fn only_verified_formats_are_written() {
        assert!(writable(4) && writable(7));
        for untested in [1, 2, 3, 5, 6] {
            assert!(!writable(untested), "format {untested}");
        }
    }

    #[test]
    fn hex_round_trip() {
        let bytes = vec![0x00, 0x1F, 0xFF, 0x80];
        assert_eq!(parse_hex(&hex(&bytes)).unwrap(), bytes);
        assert!(parse_hex("zz").is_err());
    }
}
