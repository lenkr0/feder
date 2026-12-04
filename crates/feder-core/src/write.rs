//! Changing device settings.
//!
//! Every write follows the same path, enforced by [`apply`]:
//!
//! 1. The device builds a [`WritePlan`] from the wanted settings: the old and
//!    new values, every report it will send (byte for byte) and where the
//!    change lands ([`Storage`]).
//! 2. The configuration window shows the plan. Only the user's confirmation
//!    creates a [`WriteConsent`] for exactly this plan.
//! 3. [`apply`] reads the device again, refuses if it changed since the plan
//!    was made, and saves a [`Backup`] to disk.
//! 4. The device sends the planned reports through its write gate
//!    ([`crate::guard::WriteGate`]), then everything is read back and compared.
//!
//! Restoring a backup is an ordinary plan built from the backup.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::logging::utc_timestamp;
use crate::{Battery, Capability, DeviceInfo, Error, Result};

/// DPI stages of a mouse.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpiConfig {
    /// Values (X = Y) in the order the DPI button steps through them.
    pub stages: Vec<u32>,
    /// Index of the active stage (0-based).
    pub active: usize,
}

impl DpiConfig {
    /// DPI of the active stage.
    pub fn current(&self) -> Option<u32> {
        self.stages.get(self.active).copied()
    }
}

/// Lighting of one zone, as the device stores it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneLight {
    /// Zone ID (see [`crate::LightZone`]).
    pub zone: u8,
    /// 0-255.
    pub brightness: u8,
    /// Effect ID: 0 off, 1 static, 2 breathing, 3 spectrum; others are kept as they are.
    pub effect: u8,
    /// Effect parameters as the device reports them.
    pub flags: u8,
    pub rate: u8,
    pub colors: Vec<[u8; 3]>,
}

impl ZoneLight {
    pub const OFF: u8 = 0;
    pub const STATIC: u8 = 1;
    pub const BREATHING: u8 = 2;
    pub const SPECTRUM: u8 = 3;

    /// Same effect, colours and brightness (flags and rate may differ).
    pub fn looks_like(&self, other: &ZoneLight) -> bool {
        self.zone == other.zone
            && self.brightness == other.brightness
            && self.effect == other.effect
            && self.colors == other.colors
    }
}

/// Keyboard backlight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBacklight {
    pub on: bool,
    /// `None`: the keyboard sets the brightness from its light sensor.
    /// `Some(level)`: a fixed level, 0 to the capability's `levels` - 1.
    pub level: Option<u8>,
}

/// RGB lighting of a keyboard (QMK RGB matrix), as the keyboard stores it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbLight {
    /// Effect number; 0 switches the lighting off.
    pub effect: u8,
    /// 0 to the capability's `max_brightness`.
    pub brightness: u8,
    /// Effect speed, 0-255.
    pub speed: u8,
    /// Colour: hue and saturation, 0-255 each.
    pub hue: u8,
    pub saturation: u8,
}

/// Where the layout of a keyboard comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutSource {
    /// Feder has none yet: the keyboard needs a VIA definition file.
    Missing,
    /// Feder's own layout file.
    Builtin,
    /// A VIA definition file the user imported.
    Imported,
}

/// The layout of a keyboard that takes VIA definition files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutInfo {
    /// USB IDs a definition file must name.
    pub vid: u16,
    pub pid: u16,
    pub source: LayoutSource,
    /// Feder ships a layout of its own for this keyboard.
    pub builtin: bool,
}

/// The settings Feder can change, as read from a device. `None` means the
/// device does not have the setting (or it could not be read).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceSettings {
    pub dpi: Option<DpiConfig>,
    pub polling_hz: Option<u16>,
    /// One entry per lighting zone (empty: no lighting).
    pub lighting: Vec<ZoneLight>,
    /// Stored button assignments, both layers (empty: not configurable).
    pub buttons: Vec<crate::button::ButtonAssign>,
    /// Keyboard backlight.
    pub backlight: Option<KeyBacklight>,
    /// `true`: F1-F12 trigger their printed special functions (media,
    /// brightness, ...) without Fn, and Fn + F-key sends F1-F12; `false`:
    /// the other way round.
    pub media_keys: Option<bool>,
    /// Keyboard keymap: one keycode per matrix position, layer by layer and
    /// row by row (empty: not configurable).
    pub keymap: Vec<u16>,
    /// Keyboard RGB lighting.
    pub rgb: Option<RgbLight>,
}

impl DeviceSettings {
    /// `true` if `other` shows the same: equal DPI and polling rate, and per
    /// lighting zone the same effect, colours and brightness (devices may
    /// store effect flags and rate their own way).
    pub fn matches(&self, other: &DeviceSettings) -> bool {
        self.dpi == other.dpi
            && self.polling_hz == other.polling_hz
            && self.buttons == other.buttons
            && self.backlight == other.backlight
            && self.media_keys == other.media_keys
            && self.keymap == other.keymap
            && self.rgb == other.rgb
            && self.lighting.len() == other.lighting.len()
            && self
                .lighting
                .iter()
                .zip(&other.lighting)
                .all(|(a, b)| a.looks_like(b))
    }

    /// Checks `self` against the device's capabilities.
    pub fn validate(&self, capabilities: &[Capability]) -> Result<()> {
        if let Some(dpi) = &self.dpi {
            let Some(&Capability::Dpi {
                min,
                max,
                step,
                max_stages,
            }) = capabilities
                .iter()
                .find(|c| matches!(c, Capability::Dpi { .. }))
            else {
                return Err(Error::Unsupported);
            };
            let max_count = usize::from(max_stages.max(1));
            if dpi.stages.is_empty() || dpi.stages.len() > max_count {
                return Err(Error::InvalidData(format!(
                    "{} DPI stages, the device takes 1 to {max_count}",
                    dpi.stages.len()
                )));
            }
            if dpi.active >= dpi.stages.len() {
                return Err(Error::InvalidData("active DPI stage out of range".into()));
            }
            for &v in &dpi.stages {
                if v < min || v > max || (step > 1 && (v - min) % step != 0) {
                    return Err(Error::InvalidData(format!(
                        "{v} DPI: allowed are {min} to {max} in steps of {step}"
                    )));
                }
            }
        }
        if !self.lighting.is_empty() {
            let zones = capabilities.iter().find_map(|c| match c {
                Capability::Lighting { zones } => Some(zones),
                _ => None,
            });
            let Some(zones) = zones else {
                return Err(Error::Unsupported);
            };
            for light in &self.lighting {
                let Some(zone) = zones.iter().find(|z| z.id == light.zone) else {
                    return Err(Error::InvalidData(format!(
                        "unknown zone {:#04X}",
                        light.zone
                    )));
                };
                if light.colors.len() > 2 {
                    return Err(Error::InvalidData("at most two colours per zone".into()));
                }
                if !zone.rgb && light.colors.len() > 1 {
                    return Err(Error::InvalidData(format!(
                        "{} has one colour only",
                        zone.name
                    )));
                }
            }
        }
        if !self.buttons.is_empty() {
            let Some((buttons, layers)) = capabilities.iter().find_map(|c| match c {
                Capability::ButtonRemap { buttons, layers } => Some((buttons, *layers)),
                _ => None,
            }) else {
                return Err(Error::Unsupported);
            };
            for b in &self.buttons {
                if !buttons.iter().any(|i| i.id == b.button) {
                    return Err(Error::InvalidData(format!(
                        "unknown control {:#04X}",
                        b.button
                    )));
                }
                if b.layer >= layers {
                    return Err(Error::InvalidData("unknown layer".into()));
                }
                if b.function[0] == 0x0C && b.function != crate::button::HYPERSHIFT {
                    return Err(Error::InvalidData("only HyperShift while held".into()));
                }
                if b.layer == 1 && b.function == crate::button::HYPERSHIFT {
                    return Err(Error::InvalidData(
                        "HyperShift in the HyperShift layer".into(),
                    ));
                }
            }
        }
        if let Some(light) = &self.backlight {
            let Some(levels) = capabilities.iter().find_map(|c| match c {
                Capability::Backlight { levels } => Some(*levels),
                _ => None,
            }) else {
                return Err(Error::Unsupported);
            };
            if light.level.is_some_and(|l| l >= levels) {
                return Err(Error::InvalidData(format!(
                    "backlight level: the keyboard has {levels} levels"
                )));
            }
        }
        if self.media_keys.is_some() && !capabilities.contains(&Capability::FnLock) {
            return Err(Error::Unsupported);
        }
        if let Some(rgb) = &self.rgb {
            let Some((effects, max)) = capabilities.iter().find_map(|c| match c {
                Capability::RgbMatrix {
                    effects,
                    max_brightness,
                } => Some((effects.len(), *max_brightness)),
                _ => None,
            }) else {
                return Err(Error::Unsupported);
            };
            if usize::from(rgb.effect) >= effects {
                return Err(Error::InvalidData(format!(
                    "lighting effect {}: the keyboard has {effects}",
                    rgb.effect
                )));
            }
            if rgb.brightness > max {
                return Err(Error::InvalidData(format!(
                    "brightness {}: the keyboard takes 0 to {max}",
                    rgb.brightness
                )));
            }
        }
        if !self.keymap.is_empty() {
            let Some(size) = capabilities.iter().find_map(|c| match c {
                Capability::Keymap {
                    rows, cols, layers, ..
                } => Some(usize::from(*rows) * usize::from(*cols) * layers.len()),
                _ => None,
            }) else {
                return Err(Error::Unsupported);
            };
            if self.keymap.len() != size {
                return Err(Error::InvalidData(format!(
                    "{} keycodes, the keymap has {size}",
                    self.keymap.len()
                )));
            }
        }
        if let Some(hz) = self.polling_hz {
            let ok = capabilities.iter().any(
                |c| matches!(c, Capability::PollingRate { rates_hz } if rates_hz.contains(&hz)),
            );
            if !ok {
                return Err(Error::InvalidData(format!(
                    "{hz} Hz is not a rate of this device"
                )));
            }
        }
        Ok(())
    }
}

/// Where a change ends up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Storage {
    /// Lost when the device is switched off.
    Volatile,
    /// Kept by the device across power cycles (its settings memory).
    Persistent,
    /// Rewrites a flash sector, e.g. an onboard profile.
    Flash,
}

/// One report that will be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteStep {
    /// What the report does, e.g. "set DPI stages (Razer 04:06)".
    pub label: String,
    /// The exact report, including the report ID.
    pub report: Vec<u8>,
}

impl WriteStep {
    /// The report as hex for the dialog: every byte is accounted for, but
    /// runs of 8 or more zero bytes are written as "(n × 00)".
    pub fn short_hex(&self) -> String {
        const MIN_RUN: usize = 8;
        let mut parts: Vec<String> = Vec::new();
        let mut i = 0;
        while i < self.report.len() {
            let run = self.report[i..].iter().take_while(|&&b| b == 0).count();
            if run >= MIN_RUN {
                parts.push(format!("({run} × 00)"));
                i += run;
            } else {
                parts.push(format!("{:02X}", self.report[i]));
                i += 1;
            }
        }
        parts.join(" ")
    }
}

static NEXT_PLAN: AtomicU64 = AtomicU64::new(1);

/// Everything a write will do, built by the device before anything is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WritePlan {
    id: u64,
    /// Settings when the plan was made.
    pub before: DeviceSettings,
    /// Settings after the write.
    pub after: DeviceSettings,
    pub steps: Vec<WriteStep>,
    pub storage: Storage,
    /// Notes for the dialog, e.g. "the mouse reloads its profile".
    pub notes: Vec<String>,
}

impl WritePlan {
    pub fn new(
        before: DeviceSettings,
        after: DeviceSettings,
        steps: Vec<WriteStep>,
        storage: Storage,
    ) -> Self {
        WritePlan {
            id: NEXT_PLAN.fetch_add(1, Ordering::Relaxed),
            before,
            after,
            steps,
            storage,
            notes: Vec::new(),
        }
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    /// Nothing to write.
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
}

/// Proof that the user confirmed one specific [`WritePlan`].
///
/// Only the confirmation dialog of the configuration window creates it.
/// It is not `Clone`, so one confirmation is used for one write.
#[derive(Debug)]
pub struct WriteConsent {
    plan: u64,
}

impl WriteConsent {
    /// Called when the user confirmed `plan` in the dialog that showed it.
    pub fn confirmed_by_user(plan: &WritePlan) -> Self {
        WriteConsent { plan: plan.id }
    }

    pub fn covers(&self, plan: &WritePlan) -> bool {
        self.plan == plan.id
    }
}

/// Saved state of a device, written before every change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    /// Device database ID (or the device name if it has none).
    pub device: String,
    pub name: String,
    /// UTC, RFC 3339.
    pub created: String,
    pub settings: DeviceSettings,
    /// Raw device memory needed for an exact restore (e.g. a whole onboard
    /// profile sector), as hex, keyed by what it is.
    #[serde(default)]
    pub raw: BTreeMap<String, String>,
}

impl Backup {
    pub fn new(info: &DeviceInfo, settings: DeviceSettings) -> Self {
        Backup {
            device: info.db_id.unwrap_or(&info.name).to_owned(),
            name: info.name.clone(),
            created: utc_timestamp(SystemTime::now()),
            settings,
            raw: BTreeMap::new(),
        }
    }

    pub fn to_toml(&self) -> Result<String> {
        toml::to_string(self).map_err(|e| Error::InvalidData(e.to_string()))
    }

    pub fn from_toml(text: &str) -> Result<Self> {
        toml::from_str(text).map_err(|e| Error::InvalidData(e.to_string()))
    }

    /// Writes the backup to `<dir>/<device>/<time>-<n>.toml` and returns the
    /// path. `n` counts backups within the same second, so names sort by age.
    pub fn save(&self, dir: &Path) -> Result<PathBuf> {
        let folder = dir.join(file_safe(&self.device));
        std::fs::create_dir_all(&folder)?;
        let stamp = file_safe(&self.created);
        let path = (1..)
            .map(|n| folder.join(format!("{stamp}-{n}.toml")))
            .find(|p| !p.exists())
            .expect("an unused file name");
        std::fs::write(&path, self.to_toml()?)?;
        Ok(path)
    }

    /// All backups of `device` in `dir`, oldest first.
    pub fn list(dir: &Path, device: &str) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(dir.join(file_safe(device))) else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        paths.sort();
        paths
    }

    pub fn load(path: &Path) -> Result<Self> {
        Self::from_toml(&std::fs::read_to_string(path)?)
    }
}

fn file_safe(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// A device the configuration window can change.
pub trait ConfigDevice: Send + fmt::Debug {
    fn info(&self) -> &DeviceInfo;
    fn capabilities(&self) -> &[Capability];
    /// Current battery, if the device has one.
    fn battery(&mut self) -> Option<Battery> {
        None
    }
    /// `true` for a known device that is asleep or switched off. The window
    /// lists it without settings until [`ConfigDevice::woke_up`] says it
    /// answers again.
    fn asleep(&self) -> bool {
        false
    }
    /// For a sleeping device: `true` once it answers again.
    fn woke_up(&mut self) -> bool {
        false
    }
    /// For keyboards that take a VIA definition file: where the layout
    /// comes from.
    fn layout(&self) -> Option<LayoutInfo> {
        None
    }
    fn read_settings(&mut self) -> Result<DeviceSettings>;
    /// Everything needed to restore the current state exactly.
    fn backup(&mut self) -> Result<Backup>;
    /// Plans the change from the current settings to `wanted`.
    fn plan(&mut self, wanted: &DeviceSettings) -> Result<WritePlan>;
    /// Plans writing `backup` back.
    fn plan_restore(&mut self, backup: &Backup) -> Result<WritePlan>;
    /// Sends the planned reports and returns the settings read back
    /// afterwards. Only [`apply`] calls this.
    fn execute(&mut self, plan: &WritePlan, consent: &WriteConsent) -> Result<DeviceSettings>;
}

/// Result of [`apply`].
#[derive(Debug)]
pub struct Applied {
    /// Where the backup taken before the write was saved.
    pub backup: PathBuf,
    /// Settings read back after the write, or why the write failed.
    pub outcome: Result<DeviceSettings>,
}

impl Applied {
    /// The write went through and the device reports the planned values.
    pub fn verified(&self, plan: &WritePlan) -> bool {
        matches!(&self.outcome, Ok(s) if s.matches(&plan.after))
    }
}

/// Runs a confirmed plan: check consent, back up, write, read back.
///
/// Fails without touching the device if the consent is for another plan, the
/// backup cannot be saved, or the device changed since the plan was made.
pub fn apply(
    device: &mut dyn ConfigDevice,
    plan: &WritePlan,
    consent: WriteConsent,
    backup_dir: &Path,
) -> Result<Applied> {
    if !consent.covers(plan) {
        return Err(Error::Refused(
            "the confirmation is for another plan".into(),
        ));
    }
    let backup = device.backup()?;
    if backup.settings != plan.before {
        return Err(Error::Refused(
            "the device changed since the plan was made; plan again".into(),
        ));
    }
    let path = backup.save(backup_dir)?;
    log::info!(
        "writing {} ({} reports, {:?}); backup {}",
        device.info().name,
        plan.steps.len(),
        plan.storage,
        path.display()
    );
    let outcome = device.execute(plan, &consent);
    match &outcome {
        Ok(read) if read.matches(&plan.after) => log::info!("write verified"),
        Ok(read) => log::warn!("read back differs: {read:?}, planned {:?}", plan.after),
        Err(e) => log::warn!("write failed: {e}"),
    }
    Ok(Applied {
        backup: path,
        outcome,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Connection, DeviceId, DeviceKind, Family};

    fn caps() -> Vec<Capability> {
        vec![
            Capability::Dpi {
                min: 100,
                max: 6400,
                step: 50,
                max_stages: 5,
            },
            Capability::PollingRate {
                rates_hz: vec![125, 500, 1000],
            },
        ]
    }

    fn settings(stages: &[u32], active: usize, hz: u16) -> DeviceSettings {
        DeviceSettings {
            dpi: Some(DpiConfig {
                stages: stages.to_vec(),
                active,
            }),
            polling_hz: Some(hz),
            ..DeviceSettings::default()
        }
    }

    #[test]
    fn keyboard_validation() {
        let caps = vec![Capability::Backlight { levels: 8 }, Capability::FnLock];
        let mut s = DeviceSettings {
            backlight: Some(KeyBacklight {
                on: true,
                level: Some(7),
            }),
            media_keys: Some(false),
            ..DeviceSettings::default()
        };
        assert!(s.validate(&caps).is_ok());
        s.backlight = Some(KeyBacklight {
            on: true,
            level: Some(8),
        });
        assert!(s.validate(&caps).is_err(), "level 8 of 0-7");
        s.backlight = None;
        assert!(s.validate(&caps[..1]).is_err(), "no F-key mode");
        assert!(!s.matches(&DeviceSettings {
            media_keys: Some(true),
            ..DeviceSettings::default()
        }));
    }

    #[test]
    fn rgb_validation() {
        let caps = vec![Capability::RgbMatrix {
            effects: vec!["Off".into(), "Solid color".into()],
            max_brightness: 200,
        }];
        let light = RgbLight {
            effect: 1,
            brightness: 200,
            speed: 255,
            hue: 0,
            saturation: 255,
        };
        let mut s = DeviceSettings {
            rgb: Some(light),
            ..DeviceSettings::default()
        };
        assert!(s.validate(&caps).is_ok());
        assert!(s.validate(&[]).is_err(), "no lighting");
        s.rgb = Some(RgbLight {
            brightness: 201,
            ..light
        });
        assert!(s.validate(&caps).is_err(), "above the maximum");
        s.rgb = Some(RgbLight { effect: 2, ..light });
        assert!(s.validate(&caps).is_err(), "unknown effect");
        assert!(!s.matches(&DeviceSettings::default()));
    }

    #[test]
    fn keymap_validation() {
        let caps = vec![Capability::Keymap {
            rows: 2,
            cols: 3,
            layers: vec!["Base".into(), "Fn".into()],
            keys: Vec::new(),
            keycodes: 12,
            custom: Vec::new(),
        }];
        let mut s = DeviceSettings {
            keymap: vec![4; 12],
            ..DeviceSettings::default()
        };
        assert!(s.validate(&caps).is_ok());
        assert!(s.validate(&[]).is_err(), "no keymap");
        s.keymap.pop();
        assert!(s.validate(&caps).is_err(), "11 of 12 keycodes");
        assert!(!s.matches(&DeviceSettings::default()));
    }

    #[test]
    fn validation() {
        let c = caps();
        assert!(settings(&[400, 800, 1600], 2, 1000).validate(&c).is_ok());
        assert!(settings(&[400, 820], 0, 1000).validate(&c).is_err(), "step");
        assert!(settings(&[50], 0, 1000).validate(&c).is_err(), "min");
        assert!(
            settings(&[400, 800], 2, 1000).validate(&c).is_err(),
            "active"
        );
        assert!(settings(&[400; 6], 0, 1000).validate(&c).is_err(), "count");
        assert!(settings(&[400], 0, 250).validate(&c).is_err(), "rate");
        assert!(settings(&[], 0, 1000).validate(&c).is_err(), "empty");
    }

    #[test]
    fn consent_is_bound_to_one_plan() {
        let a = WritePlan::new(
            Default::default(),
            Default::default(),
            vec![],
            Storage::Volatile,
        );
        let b = WritePlan::new(
            Default::default(),
            Default::default(),
            vec![],
            Storage::Volatile,
        );
        let consent = WriteConsent::confirmed_by_user(&a);
        assert!(consent.covers(&a));
        assert!(!consent.covers(&b));
    }

    #[test]
    fn backup_round_trip_and_files() {
        let info = DeviceInfo {
            id: DeviceId::new("razer:test"),
            name: "Test Mouse".into(),
            short_name: "Test".into(),
            kind: DeviceKind::Mouse,
            family: Family::Razer,
            connection: Connection::Usb,
            db_id: Some("razer-test"),
        };
        let mut backup = Backup::new(&info, settings(&[400, 800], 1, 500));
        backup.raw.insert("sector 0001".into(), "00 11 22".into());
        let text = backup.to_toml().unwrap();
        assert_eq!(Backup::from_toml(&text).unwrap(), backup);

        let dir = std::env::temp_dir().join(format!("feder-backup-test-{}", std::process::id()));
        let first = backup.save(&dir).unwrap();
        let second = backup.save(&dir).unwrap();
        assert_ne!(first, second);
        assert_eq!(
            Backup::list(&dir, "razer-test"),
            vec![first.clone(), second]
        );
        assert_eq!(Backup::load(&first).unwrap(), backup);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn short_hex_trims_padding() {
        let mut report = vec![0x00, 0x1F, 0x04, 0x00, 0x00];
        report.extend([0; 10]);
        report.extend([0x26, 0x00]);
        let step = WriteStep {
            label: "x".into(),
            report,
        };
        assert_eq!(step.short_hex(), "00 1F 04 (12 × 00) 26 00");
    }
}
