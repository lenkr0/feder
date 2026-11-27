use std::collections::BTreeMap;
use std::time::Instant;

use crate::{
    BackendEvent, Battery, Capability, Device, DeviceBackend, DeviceId, DeviceInfo, Family,
};

/// A change the UI should react to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryEvent {
    Added(DeviceId),
    Removed(DeviceId),
    BatteryChanged(DeviceId),
}

/// Read-only view of one device and its last known battery state.
#[derive(Clone, Copy, Debug)]
pub struct DeviceView<'a> {
    pub info: &'a DeviceInfo,
    pub battery: Option<Battery>,
    pub capabilities: &'a [Capability],
}

#[derive(Debug)]
struct Slot {
    backend: Box<dyn DeviceBackend>,
    next_tick: Option<Instant>,
}

#[derive(Debug)]
struct Entry {
    device: Box<dyn Device>,
    battery: Option<Battery>,
    next_poll: Option<Instant>,
}

/// Keeps all backends and the devices they found.
///
/// The registry never sleeps or spawns threads. The caller drives it:
/// [`Registry::rescan`] when Windows reports a device change, and
/// [`Registry::tick`] when [`Registry::next_deadline`] is reached. Without
/// devices that need polling there is no deadline, so the daemon can sleep.
#[derive(Debug, Default)]
pub struct Registry {
    backends: Vec<Slot>,
    devices: BTreeMap<DeviceId, Entry>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a backend. Call [`Registry::rescan`] afterwards to find its devices.
    pub fn add_backend(&mut self, backend: Box<dyn DeviceBackend>, now: Instant) {
        let next_tick = backend.tick_interval().map(|i| now + i);
        self.backends.push(Slot { backend, next_tick });
    }

    /// Asks every backend for a full scan.
    pub fn rescan(&mut self, now: Instant) -> Vec<RegistryEvent> {
        let mut out = Vec::new();
        for i in 0..self.backends.len() {
            match self.backends[i].backend.rescan() {
                Ok(events) => self.apply(events, now, &mut out),
                Err(e) => log::warn!(
                    "rescan of {:?} backend failed: {e}",
                    self.backends[i].backend.family()
                ),
            }
        }
        out
    }

    /// Runs everything that is due at `now`: backend ticks and battery polls.
    pub fn tick(&mut self, now: Instant) -> Vec<RegistryEvent> {
        let mut out = Vec::new();

        for i in 0..self.backends.len() {
            let slot = &mut self.backends[i];
            if !slot.next_tick.is_some_and(|t| t <= now) {
                continue;
            }
            let events = slot.backend.tick(now);
            slot.next_tick = slot.backend.tick_interval().map(|iv| now + iv);
            self.apply(events, now, &mut out);
        }

        for (id, entry) in &mut self.devices {
            if !entry.next_poll.is_some_and(|t| t <= now) {
                continue;
            }
            if refresh(entry) {
                out.push(RegistryEvent::BatteryChanged(id.clone()));
            }
            entry.next_poll = entry.device.poll_interval().map(|iv| now + iv);
        }

        out
    }

    /// Re-reads the battery of every device of `family` right now, e.g. after
    /// Windows reported a change. Restarts their poll intervals.
    pub fn refresh(&mut self, family: Family, now: Instant) -> Vec<RegistryEvent> {
        let mut out = Vec::new();
        for (id, entry) in &mut self.devices {
            if entry.device.info().family != family {
                continue;
            }
            if refresh(entry) {
                out.push(RegistryEvent::BatteryChanged(id.clone()));
            }
            entry.next_poll = entry.device.poll_interval().map(|iv| now + iv);
        }
        out
    }

    /// The earliest moment at which [`Registry::tick`] has work to do.
    pub fn next_deadline(&self) -> Option<Instant> {
        let ticks = self.backends.iter().filter_map(|s| s.next_tick);
        let polls = self.devices.values().filter_map(|e| e.next_poll);
        ticks.chain(polls).min()
    }

    /// All devices, ordered by ID.
    pub fn devices(&self) -> impl Iterator<Item = DeviceView<'_>> {
        self.devices.values().map(view)
    }

    /// One device by ID.
    pub fn get(&self, id: &DeviceId) -> Option<DeviceView<'_>> {
        self.devices.get(id).map(view)
    }

    pub fn len(&self) -> usize {
        self.devices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    fn apply(&mut self, events: Vec<BackendEvent>, now: Instant, out: &mut Vec<RegistryEvent>) {
        for event in events {
            match event {
                BackendEvent::Added(device) => {
                    let id = device.info().id.clone();
                    let next_poll = device.poll_interval().map(|i| now + i);
                    let mut entry = Entry {
                        device,
                        battery: None,
                        next_poll,
                    };
                    refresh(&mut entry);
                    log::info!("device added: {id} ({})", entry.device.info().name);
                    self.devices.insert(id.clone(), entry);
                    out.push(RegistryEvent::Added(id));
                }
                BackendEvent::Removed(id) => {
                    if self.devices.remove(&id).is_some() {
                        log::info!("device removed: {id}");
                        out.push(RegistryEvent::Removed(id));
                    }
                }
            }
        }
    }
}

fn view(entry: &Entry) -> DeviceView<'_> {
    DeviceView {
        info: entry.device.info(),
        battery: entry.battery,
        capabilities: entry.device.capabilities(),
    }
}

/// Reads the battery and returns `true` if the value changed. On errors the
/// last known value is kept and marked stale.
fn refresh(entry: &mut Entry) -> bool {
    let new = match entry.device.read_battery() {
        Ok(battery) => battery,
        Err(e) => {
            log::debug!("battery read of {} failed: {e}", entry.device.info().id);
            entry.battery.map(Battery::into_stale)
        }
    };
    let changed = new != entry.battery;
    if changed && let Some(b) = new {
        log::info!(
            "battery of {}: {:?} %, {:?}{}",
            entry.device.info().id,
            b.percent,
            b.charge,
            if b.stale { ", stale" } else { "" }
        );
    }
    entry.battery = new;
    changed
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::mock::{MockBackend, MockBattery, MockSpec};
    use crate::{ChargeState, Connection, DeviceKind};

    fn spec(key: &'static str, battery: Option<MockBattery>, group: Option<u8>) -> MockSpec {
        MockSpec {
            key,
            name: key,
            short_name: key,
            kind: DeviceKind::Mouse,
            connection: Connection::Virtual,
            capabilities: vec![],
            battery,
            group,
        }
    }

    fn discharging(start: u8) -> Option<MockBattery> {
        Some(MockBattery {
            start,
            charging: false,
            step: 1,
            interval: Duration::from_secs(10),
        })
    }

    #[test]
    fn rescan_adds_devices_with_initial_battery() {
        let now = Instant::now();
        let mut reg = Registry::new();
        reg.add_backend(
            Box::new(MockBackend::new(
                vec![spec("a", discharging(50), None), spec("b", None, None)],
                None,
            )),
            now,
        );
        let events = reg.rescan(now);
        assert_eq!(events.len(), 2);
        let a = reg.get(&DeviceId::new("mock:a")).unwrap();
        assert_eq!(a.battery, Some(Battery::new(50, ChargeState::Discharging)));
        let b = reg.get(&DeviceId::new("mock:b")).unwrap();
        assert_eq!(b.battery, None);
    }

    #[test]
    fn no_deadline_without_polling() {
        let now = Instant::now();
        let mut reg = Registry::new();
        reg.add_backend(
            Box::new(MockBackend::new(vec![spec("b", None, None)], None)),
            now,
        );
        reg.rescan(now);
        assert_eq!(reg.next_deadline(), None);
    }

    #[test]
    fn tick_polls_due_devices_only() {
        let now = Instant::now();
        let mut reg = Registry::new();
        reg.add_backend(
            Box::new(MockBackend::new(
                vec![spec("a", discharging(50), None)],
                None,
            )),
            now,
        );
        reg.rescan(now);
        assert!(reg.tick(now + Duration::from_secs(5)).is_empty());

        let deadline = reg.next_deadline().unwrap();
        assert_eq!(deadline, now + Duration::from_secs(10));
        let events = reg.tick(deadline);
        assert_eq!(
            events,
            vec![RegistryEvent::BatteryChanged(DeviceId::new("mock:a"))]
        );
        let a = reg.get(&DeviceId::new("mock:a")).unwrap();
        assert_eq!(a.battery.unwrap().percent, Some(49));
    }

    #[test]
    fn grouped_devices_switch_on_tick() {
        let now = Instant::now();
        let mut reg = Registry::new();
        let every = Duration::from_secs(30);
        reg.add_backend(
            Box::new(MockBackend::new(
                vec![
                    spec("m4", discharging(40), Some(1)),
                    spec("fp3", discharging(60), Some(1)),
                ],
                Some(every),
            )),
            now,
        );
        reg.rescan(now);
        assert_eq!(reg.len(), 1);
        assert!(reg.get(&DeviceId::new("mock:m4")).is_some());

        let events = reg.tick(now + every);
        assert!(events.contains(&RegistryEvent::Removed(DeviceId::new("mock:m4"))));
        assert!(events.contains(&RegistryEvent::Added(DeviceId::new("mock:fp3"))));
        assert_eq!(reg.len(), 1);
    }
}
