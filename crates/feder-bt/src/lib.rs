//! Bluetooth headphones for Feder.
//!
//! The battery level comes from Windows: hands-free headsets report it over
//! the Bluetooth hands-free profile and Windows keeps it as a device
//! property. Reading it never opens a connection to the headset and never
//! wakes its radio. Vendor control protocols (noise cancelling, EQ) follow in
//! phase 9 and will only run while the configuration window is open.

pub mod config;

use std::collections::{BTreeSet, VecDeque};
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use feder_core::db::{self, DeviceDef};
use feder_core::{
    BackendEvent, Battery, Capability, ChargeState, Connection, Device, DeviceBackend, DeviceId,
    DeviceInfo, DeviceKind, Family, Result,
};

/// How often a connected headset's battery is re-read in case Windows does
/// not report a change. Only Windows' cached value is read.
pub const POLL_INTERVAL: Duration = Duration::from_secs(180);

/// True wireless earbuds report the level of whichever bud is talking to the
/// host, so the value can alternate (e.g. 100 / 90 within seconds). Feder
/// shows the lowest value seen within this window: the weaker bud runs out
/// first, and the icon does not flicker.
pub const SMOOTHING_WINDOW: Duration = Duration::from_secs(120);

/// What the backend needs to know about one paired Bluetooth device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtSnapshot {
    /// Anonymous, stable ID (no Bluetooth address).
    pub id: String,
    pub name: String,
    pub low_energy: bool,
    pub connected: bool,
    pub battery: Option<u8>,
}

/// Where Bluetooth device information comes from (Windows, or a fake in tests).
pub trait BtSource: Send + Sync + fmt::Debug {
    fn snapshot(&self) -> Result<Vec<BtSnapshot>>;
}

/// Reads paired Bluetooth devices from Windows.
#[derive(Debug, Default)]
pub struct WindowsSource;

impl BtSource for WindowsSource {
    fn snapshot(&self) -> Result<Vec<BtSnapshot>> {
        Ok(feder_win::bt::enumerate()?
            .into_iter()
            .map(|d| BtSnapshot {
                id: d.anon_id,
                name: d.name,
                low_energy: d.low_energy,
                connected: d.connected,
                battery: d.battery,
            })
            .collect())
    }
}

/// Shows connected Bluetooth headphones.
#[derive(Debug)]
pub struct BtBackend {
    source: Arc<dyn BtSource>,
    shown: BTreeSet<String>,
}

impl BtBackend {
    pub fn new(source: Arc<dyn BtSource>) -> Self {
        BtBackend {
            source,
            shown: BTreeSet::new(),
        }
    }

    /// Backend reading from Windows.
    pub fn windows() -> Self {
        Self::new(Arc::new(WindowsSource))
    }
}

/// Decides whether Feder shows a device: it must be connected, and either be
/// a Bluetooth device from the database or a Bluetooth Classic device that
/// reports a battery (a hands-free headset). Devices of other families
/// (e.g. a Logitech keyboard over Bluetooth) are handled by their backend.
fn shown_as(s: &BtSnapshot) -> Option<Option<&'static DeviceDef>> {
    if !s.connected {
        return None;
    }
    match db::find_bluetooth_name(&s.name) {
        Some(def) if def.family == Family::Bluetooth => Some(Some(def)),
        Some(_) => None,
        None if !s.low_energy && s.battery.is_some() => Some(None),
        None => None,
    }
}

impl DeviceBackend for BtBackend {
    fn family(&self) -> Family {
        Family::Bluetooth
    }

    fn rescan(&mut self) -> Result<Vec<BackendEvent>> {
        let snapshot = self.source.snapshot()?;
        let mut events = Vec::new();
        let mut now_shown = BTreeSet::new();
        for s in &snapshot {
            let Some(def) = shown_as(s) else {
                continue;
            };
            now_shown.insert(s.id.clone());
            if !self.shown.contains(&s.id) {
                events.push(BackendEvent::Added(Box::new(Headset::new(
                    s,
                    def,
                    Arc::clone(&self.source),
                ))));
            }
        }
        for gone in self.shown.difference(&now_shown) {
            events.push(BackendEvent::Removed(device_id(gone)));
        }
        self.shown = now_shown;
        Ok(events)
    }
}

fn device_id(anon: &str) -> DeviceId {
    DeviceId::new(format!("bt:{anon}"))
}

#[derive(Debug)]
struct Headset {
    info: DeviceInfo,
    anon: String,
    source: Arc<dyn BtSource>,
    capabilities: Vec<Capability>,
    history: VecDeque<(Instant, u8)>,
}

impl Headset {
    fn new(s: &BtSnapshot, def: Option<&'static DeviceDef>, source: Arc<dyn BtSource>) -> Self {
        let (short_name, kind, db_id) = match def {
            Some(d) => (d.short_name.to_owned(), d.kind, Some(d.id)),
            None => (s.name.chars().take(24).collect(), DeviceKind::Headset, None),
        };
        Headset {
            info: DeviceInfo {
                id: device_id(&s.id),
                name: s.name.clone(),
                short_name,
                kind,
                family: Family::Bluetooth,
                connection: Connection::Bluetooth,
                db_id,
            },
            anon: s.id.clone(),
            source,
            capabilities: vec![Capability::Battery],
            history: VecDeque::new(),
        }
    }
}

impl Device for Headset {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    fn read_battery(&mut self) -> Result<Option<Battery>> {
        let level = self
            .source
            .snapshot()?
            .into_iter()
            .find(|s| s.id == self.anon)
            .and_then(|s| s.battery);
        let Some(level) = level else {
            return Ok(Some(Battery::unknown()));
        };
        let shown = smoothed(&mut self.history, Instant::now(), level);
        // The hands-free profile reports no charging state.
        Ok(Some(Battery::new(shown, ChargeState::Unknown)))
    }

    fn poll_interval(&self) -> Option<Duration> {
        Some(POLL_INTERVAL)
    }
}

/// Adds a reading and returns the lowest level within [`SMOOTHING_WINDOW`].
fn smoothed(history: &mut VecDeque<(Instant, u8)>, now: Instant, level: u8) -> u8 {
    history.push_back((now, level));
    while history
        .front()
        .is_some_and(|(t, _)| now.duration_since(*t) > SMOOTHING_WINDOW)
    {
        history.pop_front();
    }
    history.iter().map(|(_, l)| *l).min().unwrap_or(level)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Instant;

    use feder_core::{Registry, RegistryEvent};

    use super::*;

    #[derive(Debug, Default)]
    struct Fake(Mutex<Vec<BtSnapshot>>);

    impl Fake {
        fn set(&self, devices: Vec<BtSnapshot>) {
            *self.0.lock().unwrap() = devices;
        }
    }

    impl BtSource for Fake {
        fn snapshot(&self) -> Result<Vec<BtSnapshot>> {
            Ok(self.0.lock().unwrap().clone())
        }
    }

    fn device(id: &str, name: &str, connected: bool, battery: Option<u8>) -> BtSnapshot {
        BtSnapshot {
            id: id.into(),
            name: name.into(),
            low_energy: false,
            connected,
            battery,
        }
    }

    #[test]
    fn shows_only_connected_headsets_and_follows_switching() {
        let fake = Arc::new(Fake::default());
        fake.set(vec![
            device("a", "EarFun Free Pro 3", true, Some(100)),
            device("b", "MOMENTUM 4", false, Some(70)),
            device("c", "Some Phone", true, None),
        ]);
        let now = Instant::now();
        let mut reg = Registry::new();
        reg.add_backend(Box::new(BtBackend::new(fake.clone())), now);

        assert_eq!(
            reg.rescan(now),
            vec![RegistryEvent::Added(DeviceId::new("bt:a"))]
        );
        let earfun = reg.get(&DeviceId::new("bt:a")).unwrap();
        assert_eq!(earfun.info.short_name, "Free Pro 3");
        assert_eq!(earfun.info.db_id, Some("earfun-free-pro-3"));
        assert_eq!(
            earfun.battery,
            Some(Battery::new(100, ChargeState::Unknown))
        );

        // Switch headphones.
        fake.set(vec![
            device("a", "EarFun Free Pro 3", false, Some(100)),
            device("b", "MOMENTUM 4", true, Some(70)),
        ]);
        let events = reg.rescan(now);
        assert!(events.contains(&RegistryEvent::Removed(DeviceId::new("bt:a"))));
        assert!(events.contains(&RegistryEvent::Added(DeviceId::new("bt:b"))));
        assert_eq!(
            reg.get(&DeviceId::new("bt:b")).unwrap().info.short_name,
            "Momentum 4"
        );
    }

    #[test]
    fn unknown_headsets_with_battery_are_shown_but_not_low_energy_devices() {
        let mut le = device("d", "Some Mouse", true, Some(50));
        le.low_energy = true;
        let fake = Arc::new(Fake::default());
        fake.set(vec![device("e", "Generic Headset", true, Some(40)), le]);
        let mut backend = BtBackend::new(fake);
        let events = backend.rescan().unwrap();
        assert_eq!(events.len(), 1);
        let BackendEvent::Added(dev) = &events[0] else {
            panic!("expected Added");
        };
        assert_eq!(dev.info().kind, DeviceKind::Headset);
        assert_eq!(dev.info().db_id, None);
    }

    #[test]
    fn alternating_earbud_levels_do_not_flicker() {
        let start = Instant::now();
        let mut history = VecDeque::new();
        let at = |s: u64| start + Duration::from_secs(s);
        assert_eq!(smoothed(&mut history, at(0), 100), 100);
        assert_eq!(smoothed(&mut history, at(4), 90), 90);
        assert_eq!(smoothed(&mut history, at(25), 100), 90, "no jump back");
        assert_eq!(smoothed(&mut history, at(26), 90), 90);
        // Two minutes after the last low reading, a higher value shows again.
        assert_eq!(smoothed(&mut history, at(150), 100), 100);
    }

    #[test]
    fn battery_follows_windows() {
        let fake = Arc::new(Fake::default());
        fake.set(vec![device("a", "EarFun Free Pro 3", true, Some(90))]);
        let now = Instant::now();
        let mut reg = Registry::new();
        reg.add_backend(Box::new(BtBackend::new(fake.clone())), now);
        reg.rescan(now);
        fake.set(vec![device("a", "EarFun Free Pro 3", true, Some(80))]);
        let events = reg.refresh(Family::Bluetooth, now);
        assert_eq!(
            events,
            vec![RegistryEvent::BatteryChanged(DeviceId::new("bt:a"))]
        );
        assert_eq!(
            reg.get(&DeviceId::new("bt:a"))
                .unwrap()
                .battery
                .unwrap()
                .percent,
            Some(80)
        );
    }
}
