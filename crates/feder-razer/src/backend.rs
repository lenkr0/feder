//! Razer devices for the tray.
//!
//! Razer mice send no battery notifications, so wireless ones are polled:
//! every 5 minutes once a level is known, every 2 minutes before that. A
//! sleeping mouse answers "no response"; its last level is then shown faded.
//! Wired mice have no battery and only appear in the device list.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use feder_core::db::{self, DeviceDef};
use feder_core::guard::ReadOnly;
use feder_core::transport::{HidProvider, HidTransport, OpenMode};
use feder_core::{
    BackendEvent, Battery, Capability, CapabilityKind, ChargeState, Connection, Device,
    DeviceBackend, DeviceId, DeviceInfo, Family, Result,
};

use crate::{Razer, RazerError, RazerPolicy, battery_percent, is_control_collection, is_razer};

/// Poll interval once a battery level is known.
pub const POLL_INTERVAL: Duration = Duration::from_secs(300);
/// Poll interval while the level is still unknown (mouse asleep at start).
pub const UNKNOWN_POLL_INTERVAL: Duration = Duration::from_secs(120);

/// Tells battery polls to leave the device alone (e.g. while the
/// configuration window talks to it).
#[derive(Clone)]
pub struct Pause(Arc<dyn Fn() -> bool + Send + Sync>);

impl Pause {
    pub fn new(check: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Pause(Arc::new(check))
    }

    fn active(&self) -> bool {
        (self.0)()
    }
}

impl std::fmt::Debug for Pause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pause(..)")
    }
}

/// Finds Razer mice from the device database.
pub struct RazerBackend {
    provider: Arc<dyn HidProvider>,
    shown: BTreeMap<String, DeviceId>,
    pause: Option<Pause>,
}

impl std::fmt::Debug for RazerBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RazerBackend")
            .field("shown", &self.shown)
            .finish_non_exhaustive()
    }
}

impl RazerBackend {
    pub fn new(provider: Arc<dyn HidProvider>) -> Self {
        RazerBackend {
            provider,
            shown: BTreeMap::new(),
            pause: None,
        }
    }

    /// Skips battery polls (keeping the last level) while `pause` is active.
    pub fn with_pause(mut self, pause: Pause) -> Self {
        self.pause = Some(pause);
        self
    }
}

fn definition(info: &feder_core::transport::HidInfo) -> Option<&'static DeviceDef> {
    db::find_usb(
        info.vid,
        info.pid,
        info.interface,
        None,
        info.product.as_deref(),
    )
    .or_else(|| db::find_usb(info.vid, info.pid, None, None, None))
    .filter(|d| d.family == Family::Razer)
}

impl DeviceBackend for RazerBackend {
    fn family(&self) -> Family {
        Family::Razer
    }

    fn rescan(&mut self) -> Result<Vec<BackendEvent>> {
        let candidates: Vec<_> = self
            .provider
            .list()?
            .into_iter()
            .filter(|c| is_razer(&c.info))
            .filter_map(|c| definition(&c.info).map(|def| (c, def)))
            .collect();
        let mut events = Vec::new();
        let present: Vec<&str> = candidates.iter().map(|(c, _)| c.key.as_str()).collect();
        let gone: Vec<String> = self
            .shown
            .keys()
            .filter(|k| !present.contains(&k.as_str()))
            .cloned()
            .collect();
        for key in gone {
            if let Some(id) = self.shown.remove(&key) {
                events.push(BackendEvent::Removed(id));
            }
        }
        for (candidate, def) in candidates {
            if self.shown.contains_key(&candidate.key) {
                continue;
            }
            let transport = match self.provider.open(
                &candidate.key,
                OpenMode::FeatureOnly,
                &is_control_collection,
            ) {
                Ok(t) => t,
                Err(e) => {
                    log::warn!("cannot open {}: {e}", def.name);
                    continue;
                }
            };
            let id = DeviceId::new(format!("razer:{}", candidate.key));
            self.shown.insert(candidate.key.clone(), id.clone());
            let mut device = RazerDevice::new(id, def, transport);
            device.pause = self.pause.clone();
            events.push(BackendEvent::Added(Box::new(device)));
        }
        Ok(events)
    }
}

type Session = Razer<ReadOnly<Box<dyn HidTransport>>>;

#[derive(Debug)]
struct RazerDevice {
    info: DeviceInfo,
    session: Session,
    has_battery: bool,
    last: Option<Battery>,
    capabilities: Vec<Capability>,
    pause: Option<Pause>,
}

impl RazerDevice {
    fn new(id: DeviceId, def: &'static DeviceDef, transport: Box<dyn HidTransport>) -> Self {
        let params = def.razer.unwrap_or(db::RazerParams {
            txid: 0x1F,
            delay_ms: 35,
            max_dpi: 0,
            leds: &[],
        });
        let has_battery = def.has(CapabilityKind::Battery);
        RazerDevice {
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
                ReadOnly::new(transport, Box::new(RazerPolicy)),
                params.txid,
                Duration::from_millis(u64::from(params.delay_ms)),
            ),
            has_battery,
            last: None,
            pause: None,
            capabilities: if has_battery {
                vec![Capability::Battery]
            } else {
                Vec::new()
            },
        }
    }
}

impl Device for RazerDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    fn read_battery(&mut self) -> Result<Option<Battery>> {
        if !self.has_battery {
            return Ok(None);
        }
        if self.pause.as_ref().is_some_and(Pause::active) {
            log::debug!(
                "{}: poll skipped, configuration window open",
                self.info.name
            );
            return Ok(self.last);
        }
        match self.session.battery_raw() {
            Ok(raw) => {
                // AA battery: the mouse reports no charging state.
                let battery = Battery::new(battery_percent(raw), ChargeState::Unknown);
                self.last = Some(battery);
                Ok(Some(battery))
            }
            Err(RazerError::Transport(e)) => Err(e),
            Err(e) => {
                log::debug!("{}: {e}", self.info.name);
                Ok(self.last.map(Battery::into_stale))
            }
        }
    }

    fn poll_interval(&self) -> Option<Duration> {
        self.has_battery.then_some(if self.last.is_some() {
            POLL_INTERVAL
        } else {
            UNKNOWN_POLL_INTERVAL
        })
    }
}
