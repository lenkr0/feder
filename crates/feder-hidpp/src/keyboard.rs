//! Logitech keyboards in the configuration window: the backlight (feature
//! 0x1982) and the F-key mode (0x40A3, "Fn inversion").
//!
//! Reply layouts as read from an MX Keys S (2026-11-27, see
//! `docs/protocols/hidpp.md`):
//!
//! - 0x1982 fn 0 → `enabled, options, supported, effects (u16 LE), level`,
//!   then three durations (u16 LE, units of 5 s): light off after the hands
//!   left, with hands on the keys, on USB power. Option bits 3-4 are the mode
//!   (1 automatic from the light sensor, 3 fixed level); Feder keeps the
//!   other bits as they are.
//! - 0x1982 fn 2 → `[0]` number of levels.
//! - 0x40A3 fn 0 (host) → `host, state, default, capabilities`. State 1 =
//!   the special functions (media, brightness, ...) on F1-F12 without Fn,
//!   the factory setting. Fn+Esc on the keyboard toggles it for the current
//!   host only.
//!
//! The set requests (0x1982 fn 1: `enabled, options, effect, level,
//! durations` with effect 0xFF = keep; 0x40A3 fn 1: `host, state`) follow
//! the field order documented by Solaar (GPL-2.0-or-later, facts only, no
//! code taken). Both were confirmed on the MX Keys S by writing, reading back
//! and switching the keyboard off and on (2026-11-27).

use std::sync::MutexGuard;
use std::time::Duration;

use feder_core::db;
use feder_core::guard::{WriteGate, hex};
use feder_core::transport::HidTransport;
use feder_core::write::{
    Backup, ConfigDevice, DeviceSettings, KeyBacklight, Storage, WriteConsent, WritePlan, WriteStep,
};
use feder_core::{
    Battery, Capability, Connection, DeviceId, DeviceInfo, DeviceKind, Error, Family, Result,
};

use crate::config::{Shared, err, parse_hex};
use crate::features::{BACKLIGHT2, FN_INVERSION_WITH_DEFAULT};
use crate::onboard::request;
use crate::probe::DeviceReport;
use crate::{HidppError, INDEX_SELF, SWID_CONFIG, Session};

/// Backlight mode: brightness from the ambient light sensor.
pub const MODE_AUTOMATIC: u8 = 1;
/// Backlight mode: a fixed level.
pub const MODE_FIXED: u8 = 3;
const MODE_SHIFT: u8 = 3;
const MODE_MASK: u8 = 0x18;
/// Effect byte of a set request that keeps the current effect.
pub const KEEP_EFFECT: u8 = 0xFF;
/// Length of the 0x1982 fn 0 reply Feder uses.
pub const CONFIG_LEN: usize = 12;
/// Key of the raw backlight configuration in a backup.
const RAW_BACKLIGHT: &str = "backlight";
/// Reply timeout for keyboard requests. After a few idle seconds the radio
/// link of a keyboard behind a receiver sleeps even while the keyboard is in
/// use: the first reply then took 620 ms instead of 40 ms (MX Keys S on a
/// Bolt receiver, 2026-11-27), longer than the session default.
const TIMEOUT: Duration = Duration::from_secs(2);

type GateSession = Session<WriteGate<Box<dyn HidTransport>>>;

/// A read with [`TIMEOUT`] and one retry if the first request got no reply.
fn read_call(
    session: &mut GateSession,
    dev: u8,
    index: u8,
    function: u8,
    params: &[u8],
) -> std::result::Result<Vec<u8>, HidppError> {
    session.set_timeout(TIMEOUT);
    match session.call(dev, index, function, params) {
        Err(HidppError::Timeout) => {
            log::info!("no reply from keyboard feature {index:#04X}; asking again");
            session.call(dev, index, function, params)
        }
        result => result,
    }
}

/// The backlight configuration (0x1982 fn 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BacklightConfig {
    pub enabled: bool,
    /// Option bits; bits 3-4 are the mode.
    pub options: u8,
    /// Supported option bits (0x08 << (mode - 1) for the modes).
    pub supported: u8,
    pub effects: u16,
    pub level: u8,
    /// Units of 5 s: hands away, hands on the keys, on USB power.
    pub durations: [u16; 3],
}

impl BacklightConfig {
    pub fn parse(p: &[u8]) -> std::result::Result<Self, String> {
        if p.len() < CONFIG_LEN {
            return Err(format!("backlight reply of {} bytes", p.len()));
        }
        if p[0] > 1 {
            return Err(format!("backlight state {:#04X}", p[0]));
        }
        let le = |i: usize| u16::from_le_bytes([p[i], p[i + 1]]);
        Ok(BacklightConfig {
            enabled: p[0] == 1,
            options: p[1],
            supported: p[2],
            effects: le(3),
            level: p[5],
            durations: [le(6), le(8), le(10)],
        })
    }

    /// The reply bytes this configuration was parsed from.
    pub fn bytes(&self) -> [u8; CONFIG_LEN] {
        let e = self.effects.to_le_bytes();
        let [d0, d1, d2] = self.durations.map(u16::to_le_bytes);
        [
            u8::from(self.enabled),
            self.options,
            self.supported,
            e[0],
            e[1],
            self.level,
            d0[0],
            d0[1],
            d1[0],
            d1[1],
            d2[0],
            d2[1],
        ]
    }

    pub fn mode(&self) -> u8 {
        (self.options & MODE_MASK) >> MODE_SHIFT
    }

    /// `true` if the keyboard offers `mode` (1-3).
    pub fn supports(&self, mode: u8) -> bool {
        (1..=3).contains(&mode) && self.supported & (0x08 << (mode - 1)) != 0
    }

    /// As the window shows it.
    pub fn settings(&self) -> KeyBacklight {
        KeyBacklight {
            on: self.enabled,
            level: (self.mode() != MODE_AUTOMATIC).then_some(self.level),
        }
    }

    /// This configuration changed to show `wanted`; durations and the other
    /// option bits stay.
    pub fn with(&self, wanted: KeyBacklight) -> Self {
        let mut c = *self;
        c.enabled = wanted.on;
        if wanted.level != self.settings().level {
            let mode = match wanted.level {
                None => MODE_AUTOMATIC,
                Some(level) => {
                    c.level = level;
                    MODE_FIXED
                }
            };
            c.options = (c.options & !MODE_MASK) | (mode << MODE_SHIFT);
        }
        c
    }

    /// Parameters of the set request (fn 1).
    pub fn set_params(&self) -> [u8; 10] {
        let [d0, d1, d2] = self.durations.map(u16::to_le_bytes);
        [
            u8::from(self.enabled),
            self.options,
            KEEP_EFFECT,
            self.level,
            d0[0],
            d0[1],
            d1[0],
            d1[1],
            d2[0],
            d2[1],
        ]
    }

    /// `true` if a set request with `other` would write exactly this (the
    /// level counts only for a fixed level).
    pub fn same_as(&self, other: &BacklightConfig) -> bool {
        self.enabled == other.enabled
            && self.options == other.options
            && self.durations == other.durations
            && (self.mode() == MODE_AUTOMATIC || self.level == other.level)
    }
}

/// The F-key mode of one host (0x40A3 fn 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FnInversion {
    pub host: u8,
    /// 1: special functions first.
    pub state: u8,
    pub default: u8,
    pub capabilities: u8,
}

impl FnInversion {
    pub fn parse(host: u8, p: &[u8]) -> std::result::Result<Self, String> {
        match p {
            [h, state @ (0 | 1), default, caps, ..] if *h == host => Ok(FnInversion {
                host,
                state: *state,
                default: *default,
                capabilities: *caps,
            }),
            _ => Err(format!("unexpected Fn inversion reply for host {host}")),
        }
    }
}

/// The only backlight writes the policy lets through: enabled 0/1, no
/// unknown option bits, the effect kept, a level below 16, nothing after
/// the durations.
pub(crate) fn backlight_write_allowed(p: &[u8]) -> bool {
    p.len() >= 10
        && p[0] <= 1
        && p[1] & 0xE0 == 0
        && p[2] == KEEP_EFFECT
        && p[3] < 16
        && p[10..].iter().all(|&b| b == 0)
}

/// The only F-key writes the policy lets through: host 0-3, state 0/1.
pub(crate) fn fn_write_allowed(p: &[u8]) -> bool {
    p.len() >= 2 && p[0] < 4 && p[1] <= 1 && p[2..].iter().all(|&b| b == 0)
}

/// The current host (Easy-Switch channel, 0-based) from 0x1815 fn 0 `[3]`,
/// or 0x1814 fn 0 `[1]`.
pub fn current_host(report: &DeviceReport) -> Option<u8> {
    let k = report.keyboard.as_ref()?;
    k.hosts_info
        .as_ref()
        .and_then(|r| r.get(3).copied())
        .or_else(|| k.change_host.as_ref().and_then(|r| r.get(1).copied()))
}

/// What a keyboard reports now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Current {
    backlight: Option<BacklightConfig>,
    fn_keys: Option<FnInversion>,
}

/// A Logitech keyboard with a backlight or F-key mode Feder can change.
pub struct KeyboardConfig {
    info: DeviceInfo,
    capabilities: Vec<Capability>,
    battery: Option<Battery>,
    dev: u8,
    /// Feature index of 0x1982.
    backlight: Option<u8>,
    /// Feature index of 0x40A3 and the current host.
    fn_keys: Option<(u8, u8)>,
    session: Shared,
}

impl std::fmt::Debug for KeyboardConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyboardConfig")
            .field("info", &self.info)
            .field("backlight", &self.backlight)
            .field("fn_keys", &self.fn_keys)
            .finish_non_exhaustive()
    }
}

impl KeyboardConfig {
    /// Builds the keyboard from a probe report, or `None` if it has neither
    /// a readable backlight nor F-key mode.
    pub(crate) fn new(
        key: &str,
        receiver: bool,
        report: &DeviceReport,
        session: Shared,
    ) -> Option<Self> {
        let k = report.keyboard.as_ref()?;
        let find = |id| Session::<Box<dyn HidTransport>>::find(&report.features, id);
        let mut capabilities = Vec::new();
        let backlight = find(BACKLIGHT2).filter(|_| {
            let config = k.backlight.as_deref().map(BacklightConfig::parse);
            let levels = k.backlight_levels.as_ref().and_then(|r| r.first().copied());
            match (config, levels) {
                (Some(Ok(_)), Some(levels)) if levels > 0 => {
                    capabilities.push(Capability::Backlight { levels });
                    true
                }
                _ => false,
            }
        });
        let fn_keys = find(FN_INVERSION_WITH_DEFAULT).and_then(|index| {
            let host = current_host(report)?;
            let (_, reply) = k.fn_inversion.iter().find(|(h, _)| *h == host)?;
            FnInversion::parse(host, reply).ok()?;
            capabilities.push(Capability::FnLock);
            Some((index, host))
        });
        if capabilities.is_empty() {
            return None;
        }
        let def = report
            .wpid
            .and_then(db::find_wireless)
            .or_else(|| report.db_id.and_then(db::by_id));
        let name = def
            .map(|d| d.name.to_owned())
            .or_else(|| report.name.clone())?;
        Some(KeyboardConfig {
            info: DeviceInfo {
                id: DeviceId::new(format!("hidpp:{key}:{:02X}", report.index)),
                short_name: def.map_or_else(|| name.clone(), |d| d.short_name.to_owned()),
                name,
                kind: def.map_or(DeviceKind::Keyboard, |d| d.kind),
                family: Family::HidPp,
                connection: if receiver && report.index != INDEX_SELF {
                    Connection::Receiver
                } else {
                    Connection::Usb
                },
                db_id: def.map(|d| d.id),
            },
            capabilities,
            battery: report.battery,
            dev: report.index,
            backlight,
            fn_keys,
            session,
        })
    }

    fn session(&self) -> MutexGuard<'_, GateSession> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn read(&self) -> Result<Current> {
        let mut session = self.session();
        let backlight = match self.backlight {
            Some(index) => {
                let reply = read_call(&mut session, self.dev, index, 0, &[]).map_err(err)?;
                Some(BacklightConfig::parse(&reply).map_err(Error::InvalidData)?)
            }
            None => None,
        };
        let fn_keys = match self.fn_keys {
            Some((index, host)) => {
                let reply = read_call(&mut session, self.dev, index, 0, &[host]).map_err(err)?;
                Some(FnInversion::parse(host, &reply).map_err(Error::InvalidData)?)
            }
            None => None,
        };
        Ok(Current { backlight, fn_keys })
    }

    fn settings_of(current: &Current) -> DeviceSettings {
        DeviceSettings {
            backlight: current.backlight.map(|c| c.settings()),
            media_keys: current.fn_keys.map(|f| f.state == 1),
            ..DeviceSettings::default()
        }
    }

    fn plan_target(&self, current: &Current, target: &Current) -> WritePlan {
        let mut steps = Vec::new();
        if let (Some(index), Some(now), Some(new)) =
            (self.backlight, current.backlight, target.backlight)
            && !now.same_as(&new)
        {
            steps.push(WriteStep {
                label: "Beleuchtung setzen (0x1982 fn 1)".into(),
                report: request(self.dev, index, 1, SWID_CONFIG, &new.set_params()),
            });
        }
        if let (Some((index, host)), Some(now), Some(new)) =
            (self.fn_keys, current.fn_keys, target.fn_keys)
            && now.state != new.state
        {
            steps.push(WriteStep {
                label: format!("F-Tasten setzen (0x40A3 fn 1, Kanal {})", host + 1),
                report: request(self.dev, index, 1, SWID_CONFIG, &[host, new.state]),
            });
        }
        let mut plan = WritePlan::new(
            Self::settings_of(current),
            Self::settings_of(target),
            steps,
            Storage::Persistent,
        );
        if let Some((_, host)) = self.fn_keys {
            plan = plan.with_note(format!(
                "Die F-Tasten-Einstellung gilt nur für Easy-Switch-Kanal {}; Fn+Esc schaltet sie an der Tastatur jederzeit um.",
                host + 1
            ));
        }
        plan
    }

    fn backup_of(&self, current: &Current) -> Backup {
        let mut backup = Backup::new(&self.info, Self::settings_of(current));
        if let Some(c) = current.backlight {
            backup.raw.insert(RAW_BACKLIGHT.into(), hex(&c.bytes()));
        }
        backup
    }
}

impl ConfigDevice for KeyboardConfig {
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
        Ok(Self::settings_of(&self.read()?))
    }

    fn backup(&mut self) -> Result<Backup> {
        Ok(self.backup_of(&self.read()?))
    }

    fn plan(&mut self, wanted: &DeviceSettings) -> Result<WritePlan> {
        wanted.validate(&self.capabilities)?;
        let current = self.read()?;
        let mut target = current;
        if let (Some(c), Some(w)) = (current.backlight, wanted.backlight) {
            if w.level.is_some() && !c.supports(MODE_FIXED) {
                return Err(Error::Unsupported);
            }
            target.backlight = Some(c.with(w));
        }
        if let (Some(f), Some(w)) = (current.fn_keys, wanted.media_keys) {
            target.fn_keys = Some(FnInversion {
                state: u8::from(w),
                ..f
            });
        }
        Ok(self.plan_target(&current, &target))
    }

    fn plan_restore(&mut self, backup: &Backup) -> Result<WritePlan> {
        if Some(backup.device.as_str()) != self.info.db_id {
            return Err(Error::InvalidData(format!(
                "backup of {} does not fit {}",
                backup.name, self.info.name
            )));
        }
        let current = self.read()?;
        let mut target = current;
        if let Some(c) = current.backlight {
            let saved = backup
                .raw
                .get(RAW_BACKLIGHT)
                .map(|h| parse_hex(h))
                .transpose()?
                .map(|b| BacklightConfig::parse(&b).map_err(Error::InvalidData))
                .transpose()?;
            target.backlight = match (saved, backup.settings.backlight) {
                // The exact bytes: mode, level, durations, option bits.
                (Some(s), _) => Some(BacklightConfig {
                    supported: c.supported,
                    effects: c.effects,
                    ..s
                }),
                (None, Some(w)) => Some(c.with(w)),
                (None, None) => Some(c),
            };
        }
        if let (Some(f), Some(w)) = (current.fn_keys, backup.settings.media_keys) {
            target.fn_keys = Some(FnInversion {
                state: u8::from(w),
                ..f
            });
        }
        Ok(self.plan_target(&current, &target).with_note(format!(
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
        let result = {
            let mut session = self.session();
            session.set_timeout(TIMEOUT);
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
        let read = self.read()?;
        // Compare the backlight bytes too, not only what the window shows.
        let sent = plan
            .steps
            .iter()
            .find(|s| Some(s.report[2]) == self.backlight)
            .map(|s| &s.report[4..14]);
        if let (Some(sent), Some(c)) = (sent, read.backlight) {
            let (mut sent, mut read) = (sent.to_vec(), c.set_params());
            if c.mode() == MODE_AUTOMATIC {
                // The keyboard picks the level itself (it reads 0 right after
                // switching to automatic).
                sent[3] = 0;
                read[3] = 0;
            }
            if sent != read {
                log::warn!(
                    "backlight read back as {} after writing {}",
                    hex(&read),
                    hex(&sent)
                );
            }
        }
        Ok(Self::settings_of(&read))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use feder_core::capture::{Capture, Replay};
    use feder_core::write;

    use super::*;
    use crate::FeatureEntry;
    use crate::HidppPolicy;
    use crate::probe::KeyboardReport;

    /// 0x1982 fn 0 of the MX Keys S: on, automatic, level 2, 15 s / 30 s / 300 s.
    const MX_KEYS_S: [u8; 12] = [
        0x01, 0x0D, 0x3D, 0x03, 0x00, 0x02, 0x03, 0x00, 0x06, 0x00, 0x3C, 0x00,
    ];

    #[test]
    fn backlight_of_the_mx_keys_s() {
        let c = BacklightConfig::parse(&MX_KEYS_S).unwrap();
        assert!(c.enabled);
        assert_eq!(c.mode(), MODE_AUTOMATIC);
        assert_eq!(c.level, 2);
        assert_eq!(c.durations, [3, 6, 60]);
        assert!(c.supports(MODE_AUTOMATIC) && c.supports(2) && c.supports(MODE_FIXED));
        assert_eq!(c.bytes(), MX_KEYS_S);
        assert_eq!(
            c.settings(),
            KeyBacklight {
                on: true,
                level: None
            }
        );
    }

    #[test]
    fn a_fixed_level_keeps_durations_and_option_bits() {
        let c = BacklightConfig::parse(&MX_KEYS_S).unwrap();
        let fixed = c.with(KeyBacklight {
            on: true,
            level: Some(7),
        });
        assert_eq!(fixed.mode(), MODE_FIXED);
        assert_eq!(fixed.options, 0x1D);
        assert_eq!(
            fixed.set_params(),
            [0x01, 0x1D, 0xFF, 0x07, 0x03, 0x00, 0x06, 0x00, 0x3C, 0x00]
        );
        assert!(backlight_write_allowed(&fixed.set_params()));
        // Back to automatic: the original options byte again.
        let auto = fixed.with(c.settings());
        assert_eq!(auto.options, 0x0D);
        assert!(auto.same_as(&c));
        // Switching off touches nothing else.
        let off = c.with(KeyBacklight {
            on: false,
            level: None,
        });
        assert_eq!(off.set_params()[..2], [0x00, 0x0D]);
    }

    #[test]
    fn the_automatic_level_does_not_count() {
        let a = BacklightConfig::parse(&MX_KEYS_S).unwrap();
        let b = BacklightConfig { level: 5, ..a };
        assert!(a.same_as(&b));
        assert_eq!(a.settings(), b.settings());
    }

    #[test]
    fn fn_inversion_reply() {
        let f = FnInversion::parse(0, &[0x00, 0x01, 0x01, 0x01]).unwrap();
        assert_eq!((f.state, f.default, f.capabilities), (1, 1, 1));
        assert!(FnInversion::parse(1, &[0x00, 0x01, 0x01, 0x01]).is_err());
        assert!(FnInversion::parse(0, &[0x00, 0x02, 0x01, 0x01]).is_err());
    }

    const DEV: u8 = 1;
    /// Feature indices of 0x1982 and 0x40A3 on the MX Keys S.
    const BL: u8 = 0x0C;
    const FN: u8 = 0x0D;
    /// The configuration after switching to fixed level 8, as the MX Keys S
    /// reported it after a power cycle.
    const FIXED: [u8; 12] = [
        0x01, 0x1D, 0x3D, 0x03, 0x00, 0x07, 0x03, 0x00, 0x06, 0x00, 0x3C, 0x00,
    ];

    /// Requests and replies of a scripted MX Keys S behind a Bolt receiver.
    struct Script(String);

    impl Script {
        fn new() -> Self {
            let mut s = Script(
                "feder-capture 1\nvid = \"046D\"\npid = \"C548\"\ninterface = \"2\"\n\
                 product = \"USB Receiver\"\ncollections = \"FF00:0001/7/7/0 FF00:0002/20/20/0\"\n---\n"
                    .into(),
            );
            s.call(0, 0, &[0x19, 0x82], &[BL, 0, 3]);
            s.call(0, 0, &[0x40, 0xA3], &[FN, 0, 0]);
            s
        }

        /// The keyboard answers `function` of feature `index` with `reply`.
        fn call(&mut self, index: u8, function: u8, params: &[u8], reply: &[u8]) -> &mut Self {
            let req = request(DEV, index, function, SWID_CONFIG, params);
            let mut r = vec![0u8; 20];
            r[..4].copy_from_slice(&[0x11, DEV, index, (function << 4) | SWID_CONFIG]);
            r[4..4 + reply.len()].copy_from_slice(reply);
            self.0
                .push_str(&format!("w  {}\nr  {}\n", hex(&req), hex(&r)));
            self
        }

        /// Backlight configuration and the F-key mode of host 0.
        fn read(&mut self, config: &[u8; 12], state: u8) -> &mut Self {
            self.call(BL, 0, &[], config)
                .call(FN, 0, &[0], &[0, state, 1, 1])
        }

        fn device(&self) -> KeyboardConfig {
            let replay = Replay::new(&Capture::parse(&self.0).unwrap()).unwrap();
            let transport: Box<dyn HidTransport> = Box::new(replay);
            let gate = WriteGate::new(transport, Box::new(HidppPolicy::new(SWID_CONFIG)));
            let mut session = Session::new(gate, SWID_CONFIG);
            session.get_feature(DEV, BACKLIGHT2).unwrap();
            session.get_feature(DEV, FN_INVERSION_WITH_DEFAULT).unwrap();
            let feature = |index, id, version| FeatureEntry {
                index,
                id,
                flags: 0,
                version,
            };
            let report = DeviceReport {
                index: DEV,
                wpid: Some(0xB378),
                db_id: Some("logitech-mx-keys-s"),
                ping: None,
                name: Some("MX Keys S".into()),
                kind: Some(0),
                features: vec![
                    feature(BL, BACKLIGHT2, 3),
                    feature(FN, FN_INVERSION_WITH_DEFAULT, 0),
                ],
                battery: None,
                dpi: None,
                rate: None,
                profile_mode: None,
                onboard: None,
                keyboard: Some(KeyboardReport {
                    change_host: Some(vec![3, 0]),
                    hosts_info: Some(vec![0x13, 0x08, 3, 0]),
                    backlight: Some(MX_KEYS_S.to_vec()),
                    backlight_levels: Some(vec![8, 2, 2]),
                    fn_inversion: vec![(0, vec![0, 1, 1, 1])],
                }),
                errors: Vec::new(),
            };
            KeyboardConfig::new("test", true, &report, Arc::new(Mutex::new(session))).unwrap()
        }
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("feder-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn fixed_level_and_f_keys_are_planned_written_and_read_back() {
        let fixed_params = [0x01, 0x1D, 0xFF, 0x07, 0x03, 0x00, 0x06, 0x00, 0x3C, 0x00];
        let mut script = Script::new();
        script
            .read(&MX_KEYS_S, 1) // plan
            .read(&MX_KEYS_S, 1) // backup before writing
            .call(BL, 1, &fixed_params, &fixed_params)
            .call(FN, 1, &[0, 0], &[0, 0])
            .read(&FIXED, 0); // read back
        let mut keyboard = script.device();
        assert_eq!(
            keyboard.capabilities(),
            [Capability::Backlight { levels: 8 }, Capability::FnLock]
        );

        let wanted = DeviceSettings {
            backlight: Some(KeyBacklight {
                on: true,
                level: Some(7),
            }),
            media_keys: Some(false),
            ..DeviceSettings::default()
        };
        let plan = keyboard.plan(&wanted).unwrap();
        assert_eq!(plan.storage, Storage::Persistent);
        assert_eq!(
            plan.steps
                .iter()
                .map(|s| hex(&s.report))
                .collect::<Vec<_>>(),
            [
                "11 01 0C 1C 01 1D FF 07 03 00 06 00 3C 00 00 00 00 00 00 00",
                "10 01 0D 1C 00 00 00",
            ]
        );
        assert_eq!(
            plan.before.backlight,
            Some(KeyBacklight {
                on: true,
                level: None
            })
        );
        assert_eq!(plan.before.media_keys, Some(true));

        let dir = temp_dir("keyboard-write");
        let consent = WriteConsent::confirmed_by_user(&plan);
        let applied = write::apply(&mut keyboard, &plan, consent, &dir).unwrap();
        assert!(applied.verified(&plan), "{:?}", applied.outcome);
        let backup = Backup::load(&applied.backup).unwrap();
        assert_eq!(backup.raw.get("backlight"), Some(&hex(&MX_KEYS_S)));
        assert_eq!(backup.settings, plan.before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restoring_writes_the_saved_bytes_back() {
        let original = [0x01, 0x0D, 0xFF, 0x02, 0x03, 0x00, 0x06, 0x00, 0x3C, 0x00];
        let mut script = Script::new();
        script.read(&FIXED, 0);
        let mut keyboard = script.device();
        let mut backup = Backup::new(
            keyboard.info(),
            DeviceSettings {
                backlight: Some(KeyBacklight {
                    on: true,
                    level: None,
                }),
                media_keys: Some(true),
                ..DeviceSettings::default()
            },
        );
        backup.raw.insert("backlight".into(), hex(&MX_KEYS_S));
        let plan = keyboard.plan_restore(&backup).unwrap();
        assert_eq!(plan.steps.len(), 2);
        assert_eq!(&plan.steps[0].report[4..14], &original);
        assert_eq!(&plan.steps[1].report[4..6], &[0, 1]);
        assert_eq!(plan.after, backup.settings);
    }

    #[test]
    fn nothing_is_planned_when_only_the_automatic_level_moved() {
        let mut moved = MX_KEYS_S;
        moved[5] = 5;
        let mut script = Script::new();
        script.read(&moved, 1);
        let mut keyboard = script.device();
        let wanted = DeviceSettings {
            backlight: Some(KeyBacklight {
                on: true,
                level: None,
            }),
            media_keys: Some(true),
            ..DeviceSettings::default()
        };
        assert!(keyboard.plan(&wanted).unwrap().is_empty());
    }

    #[test]
    fn writes_without_consent_are_refused() {
        let mut script = Script::new();
        script.read(&MX_KEYS_S, 1);
        let mut keyboard = script.device();
        let plan = keyboard
            .plan(&DeviceSettings {
                media_keys: Some(false),
                ..DeviceSettings::default()
            })
            .unwrap();
        let wrong = WritePlan::new(
            plan.before.clone(),
            plan.after.clone(),
            plan.steps.clone(),
            Storage::Persistent,
        );
        let consent = WriteConsent::confirmed_by_user(&wrong);
        assert!(matches!(
            keyboard.execute(&plan, &consent),
            Err(Error::Refused(_))
        ));
    }

    #[test]
    fn only_known_writes_pass() {
        assert!(fn_write_allowed(&[0, 1]));
        assert!(fn_write_allowed(&[2, 0, 0]));
        assert!(!fn_write_allowed(&[0, 2]));
        assert!(!fn_write_allowed(&[0xFF, 1]), "0xFF as host");
        let mut p = [0x01, 0x0D, 0xFF, 0x02, 0x03, 0x00, 0x06, 0x00, 0x3C, 0x00];
        assert!(backlight_write_allowed(&p));
        p[2] = 0x01;
        assert!(!backlight_write_allowed(&p), "changing the effect");
        p[2] = 0xFF;
        p[1] = 0x2D;
        assert!(!backlight_write_allowed(&p), "unknown option bit");
    }
}
