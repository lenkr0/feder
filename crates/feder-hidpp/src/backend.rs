//! HID++ devices for the tray.
//!
//! One worker thread per HID++ interface (receiver or directly connected
//! device) owns the connection. It reads pairing, name and battery once and
//! then sleeps until the device reports something:
//!
//! - battery events (0x1004 / 0x1000 / 0x1001 event 0) update the level,
//! - receiver connection notifications (0x41) mark a device as gone (its
//!   last level is shown faded) or trigger a fresh read when it is back,
//! - every [`POLL_INTERVAL`] it asks once more, for receivers that do not
//!   send connection notifications.
//!
//! Everything goes through the read-only guard with the daemon's software ID.
//! Observed behaviour: `docs/protocols/hidpp.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use feder_core::db::{self, ReceiverDef};
use feder_core::guard::ReadOnly;
use feder_core::transport::{HidCandidate, HidInfo, HidProvider, HidTransport, OpenMode};
use feder_core::{
    BackendEvent, Battery, Capability, Connection, Device, DeviceBackend, DeviceId, DeviceInfo,
    DeviceKind, Family, Result,
};

use crate::features::{BATTERY_STATUS, BATTERY_VOLTAGE, DEVICE_NAME, UNIFIED_BATTERY};
use crate::{
    HidppError, HidppPolicy, INDEX_SELF, Ping, SWID_DAEMON, Session, battery, is_hidpp,
    is_hidpp_collection, receiver,
};

/// Fallback: how often a worker asks again without being told.
pub const POLL_INTERVAL: Duration = Duration::from_secs(300);

/// How often paired devices that never answered yet are asked again. A
/// LIGHTSPEED mouse waking from sleep sends no connection notification, so
/// a mouse that slept when Feder started would otherwise stay hidden until
/// the next regular poll. The receiver answers these requests itself.
pub const WAKE_CHECK_INTERVAL: Duration = Duration::from_secs(120);

/// Called (from a worker thread) when something visible changed.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// What the tray needs to know about one device.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SlotState {
    index: u8,
    name: String,
    short_name: String,
    kind: DeviceKind,
    connection: Connection,
    db_id: Option<&'static str>,
    online: bool,
    battery: Option<Battery>,
}

#[derive(Debug)]
struct Shared {
    alive: bool,
    slots: Vec<SlotState>,
}

type SharedState = Arc<Mutex<Shared>>;

/// Finds HID++ interfaces and runs a worker for each.
pub struct HidppBackend {
    provider: Arc<dyn HidProvider>,
    notify: Notify,
    workers: BTreeMap<String, SharedState>,
    shown: BTreeSet<DeviceId>,
}

impl std::fmt::Debug for HidppBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HidppBackend")
            .field("workers", &self.workers.len())
            .field("shown", &self.shown)
            .finish_non_exhaustive()
    }
}

impl HidppBackend {
    pub fn new(provider: Arc<dyn HidProvider>, notify: Notify) -> Self {
        HidppBackend {
            provider,
            notify,
            workers: BTreeMap::new(),
            shown: BTreeSet::new(),
        }
    }

    fn spawn(&mut self, candidate: HidCandidate) {
        let shared: SharedState = Arc::new(Mutex::new(Shared {
            alive: true,
            slots: Vec::new(),
        }));
        let (provider, notify, state) = (
            Arc::clone(&self.provider),
            Arc::clone(&self.notify),
            Arc::clone(&shared),
        );
        let key = candidate.key.clone();
        let spawned = std::thread::Builder::new()
            .name("feder-hidpp".into())
            .stack_size(256 * 1024)
            .spawn(move || run_worker(&*provider, candidate, &state, &*notify));
        match spawned {
            Ok(_) => {
                self.workers.insert(key, shared);
            }
            Err(e) => log::warn!("cannot start HID++ worker: {e}"),
        }
    }
}

fn device_id(key: &str, index: u8) -> DeviceId {
    DeviceId::new(format!("hidpp:{key}:{index:02x}"))
}

impl DeviceBackend for HidppBackend {
    fn family(&self) -> Family {
        Family::HidPp
    }

    fn rescan(&mut self) -> Result<Vec<BackendEvent>> {
        let candidates: Vec<HidCandidate> = self
            .provider
            .list()?
            .into_iter()
            .filter(|c| is_hidpp(&c.info))
            .collect();
        let present: BTreeSet<String> = candidates.iter().map(|c| c.key.clone()).collect();
        self.workers.retain(|key, shared| {
            present.contains(key) && shared.lock().map(|s| s.alive).unwrap_or(false)
        });
        for candidate in candidates {
            if !self.workers.contains_key(&candidate.key) {
                self.spawn(candidate);
            }
        }

        let mut events = Vec::new();
        let mut now_shown = BTreeSet::new();
        for (key, shared) in &self.workers {
            let Ok(state) = shared.lock() else {
                continue;
            };
            for slot in state.slots.iter().filter(|s| s.battery.is_some()) {
                let id = device_id(key, slot.index);
                if !self.shown.contains(&id) {
                    events.push(BackendEvent::Added(Box::new(HidppDevice::new(
                        id.clone(),
                        slot,
                        Arc::clone(shared),
                    ))));
                }
                now_shown.insert(id);
            }
        }
        for gone in self.shown.difference(&now_shown) {
            events.push(BackendEvent::Removed(gone.clone()));
        }
        self.shown = now_shown;
        Ok(events)
    }
}

/// A device as seen by the registry. Reads the state the worker keeps.
#[derive(Debug)]
struct HidppDevice {
    info: DeviceInfo,
    index: u8,
    shared: SharedState,
    capabilities: Vec<Capability>,
}

impl HidppDevice {
    fn new(id: DeviceId, slot: &SlotState, shared: SharedState) -> Self {
        HidppDevice {
            info: DeviceInfo {
                id,
                name: slot.name.clone(),
                short_name: slot.short_name.clone(),
                kind: slot.kind,
                family: Family::HidPp,
                connection: slot.connection,
                db_id: slot.db_id,
            },
            index: slot.index,
            shared,
            capabilities: vec![Capability::Battery],
        }
    }
}

impl Device for HidppDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    fn read_battery(&mut self) -> Result<Option<Battery>> {
        let state = self
            .shared
            .lock()
            .map_err(|_| feder_core::Error::Protocol("worker state poisoned".into()))?;
        Ok(state
            .slots
            .iter()
            .find(|s| s.index == self.index)
            .and_then(|s| s.battery))
    }
}

fn run_worker(
    provider: &dyn HidProvider,
    candidate: HidCandidate,
    shared: &SharedState,
    notify: &dyn Fn(),
) {
    let label = candidate.info.describe();
    let publish = |worker: &Worker<_>, alive: bool| {
        if let Ok(mut s) = shared.lock() {
            s.slots = worker.slots();
            s.alive = alive;
        }
    };
    let transport = match provider.open(&candidate.key, OpenMode::ReadWrite, &is_hidpp_collection) {
        Ok(t) => t,
        Err(e) => {
            log::warn!("cannot open {label}: {e}");
            if let Ok(mut s) = shared.lock() {
                s.alive = false;
            }
            return notify();
        }
    };
    let guarded = ReadOnly::new(transport, Box::new(HidppPolicy::new(SWID_DAEMON)));
    let mut worker = Worker::new(Session::new(guarded, SWID_DAEMON), &candidate.info);
    log::info!("HID++ worker started for {label}");
    if let Err(e) = worker.init() {
        log::warn!("{label}: {e}");
    }
    publish(&worker, true);
    notify();
    loop {
        match worker.wait_and_handle() {
            Ok(true) => {
                publish(&worker, true);
                notify();
            }
            Ok(false) => {}
            Err(e) => {
                log::info!("HID++ worker for {label} stopped: {e}");
                break;
            }
        }
    }
    publish(&worker, false);
    notify();
}

/// Battery feature of a device and its capability bytes.
#[derive(Clone, Debug)]
struct BatteryFeature {
    id: u16,
    index: u8,
    caps: Option<Vec<u8>>,
}

#[derive(Clone, Debug)]
struct Tracked {
    state: SlotState,
    battery_feature: Option<BatteryFeature>,
    named: bool,
}

/// The per-interface logic, independent of threads (tested with replays).
struct Worker<T> {
    session: Session<T>,
    receiver: Option<&'static ReceiverDef>,
    devices: BTreeMap<u8, Tracked>,
    next_poll: Instant,
    next_wake_check: Instant,
}

impl<T: HidTransport> Worker<T> {
    fn new(session: Session<T>, info: &HidInfo) -> Self {
        Worker {
            session,
            receiver: db::receiver(info.vid, info.pid),
            devices: BTreeMap::new(),
            next_poll: Instant::now() + POLL_INTERVAL,
            next_wake_check: Instant::now() + WAKE_CHECK_INTERVAL,
        }
        .with_direct_device(info)
    }

    /// A directly connected device (cable or Bluetooth) lives at index 0xFF.
    fn with_direct_device(mut self, info: &HidInfo) -> Self {
        if self.receiver.is_none() {
            let def = db::find_usb(info.vid, info.pid, info.interface, None, None)
                .or_else(|| db::find_bluetooth(info.vid, info.pid));
            let connection = if info.has_usage(0xFF43, 0x0202) {
                Connection::Bluetooth
            } else {
                Connection::Usb
            };
            self.devices.insert(
                INDEX_SELF,
                tracked(
                    INDEX_SELF,
                    None,
                    def,
                    info.product.as_deref(),
                    connection,
                    0,
                ),
            );
        }
        self
    }

    /// Reads pairings (receivers) and connects to every device once.
    fn init(&mut self) -> std::result::Result<(), HidppError> {
        if let Some(def) = self.receiver {
            for slot in 1..=def.slots {
                match receiver::pairing(&mut self.session, def.kind, slot) {
                    Ok(Some(p)) => {
                        let device = db::find_wireless(p.wpid);
                        self.devices.insert(
                            slot,
                            tracked(
                                slot,
                                Some(p.wpid),
                                device,
                                None,
                                Connection::Receiver,
                                p.kind,
                            ),
                        );
                    }
                    Ok(None) => {}
                    Err(HidppError::Transport(e)) => return Err(HidppError::Transport(e)),
                    Err(_) => {}
                }
            }
        }
        let indices: Vec<u8> = self.devices.keys().copied().collect();
        for index in indices {
            self.connect(index)?;
        }
        Ok(())
    }

    /// Pings a device and, if it answers, reads its battery.
    fn connect(&mut self, index: u8) -> std::result::Result<bool, HidppError> {
        let before = self.devices.get(&index).map(|d| d.state.clone());
        let online = match self.session.ping(index) {
            Ok(Ping::V2 { .. }) => true,
            Ok(_) => false,
            Err(HidppError::Transport(e)) => return Err(HidppError::Transport(e)),
            Err(_) => false,
        };
        if !online {
            self.mark_offline(index);
            return Ok(before != self.devices.get(&index).map(|d| d.state.clone()));
        }
        self.discover(index)?;
        let level = self.read_battery(index)?;
        if let Some(device) = self.devices.get_mut(&index) {
            device.state.online = true;
            if level.is_some() {
                device.state.battery = level;
            }
        }
        Ok(before != self.devices.get(&index).map(|d| d.state.clone()))
    }

    /// Finds the battery feature and, if needed, the name.
    fn discover(&mut self, index: u8) -> std::result::Result<(), HidppError> {
        let Some(device) = self.devices.get(&index) else {
            return Ok(());
        };
        let (needs_feature, needs_name) = (device.battery_feature.is_none(), !device.named);
        if needs_feature {
            for id in [UNIFIED_BATTERY, BATTERY_STATUS, BATTERY_VOLTAGE] {
                match self.session.get_feature(index, id) {
                    Ok(Some(f)) => {
                        let caps = if id == UNIFIED_BATTERY {
                            self.session.call(index, f.index, 0, &[]).ok()
                        } else {
                            None
                        };
                        if let Some(d) = self.devices.get_mut(&index) {
                            d.battery_feature = Some(BatteryFeature {
                                id,
                                index: f.index,
                                caps,
                            });
                        }
                        break;
                    }
                    Ok(None) => {}
                    Err(HidppError::Transport(e)) => return Err(HidppError::Transport(e)),
                    Err(_) => break,
                }
            }
        }
        if needs_name
            && let Ok(Some(f)) = self.session.get_feature(index, DEVICE_NAME)
            && let Ok((name, _)) = self.session.device_name(index, f.index)
            && let Some(d) = self.devices.get_mut(&index)
            && !name.is_empty()
        {
            d.state.short_name = name.chars().take(24).collect();
            d.state.name = name;
            d.named = true;
        }
        Ok(())
    }

    fn read_battery(&mut self, index: u8) -> std::result::Result<Option<Battery>, HidppError> {
        let Some(feature) = self
            .devices
            .get(&index)
            .and_then(|d| d.battery_feature.clone())
        else {
            return Ok(None);
        };
        let function = if feature.id == UNIFIED_BATTERY { 1 } else { 0 };
        match self.session.call(index, feature.index, function, &[]) {
            Ok(p) => Ok(parse(&feature, &p)),
            Err(HidppError::Transport(e)) => Err(HidppError::Transport(e)),
            Err(_) => Ok(None),
        }
    }

    fn mark_offline(&mut self, index: u8) {
        if let Some(d) = self.devices.get_mut(&index) {
            d.state.online = false;
            d.state.battery = d.state.battery.map(Battery::into_stale);
        }
    }

    /// Handles one unsolicited report. Returns `true` if a state changed.
    fn handle(&mut self, r: &[u8]) -> std::result::Result<bool, HidppError> {
        if r.len() < 7 {
            return Ok(false);
        }
        let index = r[1];
        if r[2] == 0x41 && self.receiver.is_some() && self.devices.contains_key(&index) {
            let before = self.devices.get(&index).map(|d| d.state.clone());
            if r[4] & 0x40 != 0 {
                self.mark_offline(index);
                return Ok(before != self.devices.get(&index).map(|d| d.state.clone()));
            }
            return self.connect(index);
        }
        let Some(device) = self.devices.get_mut(&index) else {
            return Ok(false);
        };
        let is_event = r[2] < 0x80 && r[3] & 0x0F == 0;
        if let Some(feature) = &device.battery_feature
            && is_event
            && r[2] == feature.index
            && r[3] >> 4 == 0
            && let Some(level) = parse(feature, &r[4..])
        {
            let changed = device.state.battery != Some(level) || !device.state.online;
            device.state.battery = Some(level);
            device.state.online = true;
            return Ok(changed);
        }
        Ok(false)
    }

    /// Devices that are paired but never delivered a battery level.
    fn unseen(&self) -> Vec<u8> {
        self.devices
            .iter()
            .filter(|(_, d)| d.state.battery.is_none())
            .map(|(i, _)| *i)
            .collect()
    }

    /// Waits for the next event (or the next poll) and handles it.
    fn wait_and_handle(&mut self) -> std::result::Result<bool, HidppError> {
        let wake_check = !self.unseen().is_empty();
        let deadline = if wake_check {
            self.next_poll.min(self.next_wake_check)
        } else {
            self.next_poll
        };
        let timeout = deadline.saturating_duration_since(Instant::now());
        let mut changed = false;
        if let Some(report) = self.session.next_event(timeout)? {
            changed |= self.handle(&report)?;
        }
        let now = Instant::now();
        if now >= self.next_poll {
            self.next_poll = now + POLL_INTERVAL;
            self.next_wake_check = now + WAKE_CHECK_INTERVAL;
            let indices: Vec<u8> = self.devices.keys().copied().collect();
            for index in indices {
                changed |= self.connect(index)?;
            }
        } else if wake_check && now >= self.next_wake_check {
            self.next_wake_check = now + WAKE_CHECK_INTERVAL;
            for index in self.unseen() {
                changed |= self.connect(index)?;
            }
        }
        Ok(changed)
    }

    fn slots(&self) -> Vec<SlotState> {
        self.devices.values().map(|d| d.state.clone()).collect()
    }
}

fn parse(feature: &BatteryFeature, data: &[u8]) -> Option<Battery> {
    match feature.id {
        UNIFIED_BATTERY => battery::parse_unified(feature.caps.as_deref(), data),
        BATTERY_STATUS => battery::parse_status(data),
        _ => battery::parse_voltage(data),
    }
}

fn tracked(
    index: u8,
    wpid: Option<u16>,
    def: Option<&'static db::DeviceDef>,
    product: Option<&str>,
    connection: Connection,
    pairing_kind: u8,
) -> Tracked {
    let kind = def.map(|d| d.kind).unwrap_or(match pairing_kind {
        1 => DeviceKind::Keyboard,
        2 => DeviceKind::Mouse,
        _ => DeviceKind::Other,
    });
    let name = def
        .map(|d| d.name.to_owned())
        .or_else(|| product.map(str::to_owned))
        .unwrap_or_else(|| match wpid {
            Some(w) => format!("Logitech device {w:04X}"),
            None => "Logitech device".to_owned(),
        });
    Tracked {
        state: SlotState {
            index,
            short_name: def
                .map(|d| d.short_name.to_owned())
                .unwrap_or_else(|| name.chars().take(24).collect()),
            name,
            kind,
            connection,
            db_id: def.map(|d| d.id),
            online: false,
            battery: None,
        },
        battery_feature: None,
        named: def.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use feder_core::capture::{Capture, Replay};
    use feder_core::{ChargeState, guard::ReadOnly};

    use super::*;

    /// Startup of the PRO X SUPERLIGHT 2 receiver, then events as observed on
    /// 2026-11-27 (software ID 0xE of the daemon).
    const SCRIPT: &str = "feder-capture 1\nvid = \"046D\"\npid = \"C54D\"\n\
        collections = \"FF00:0001/7/7/0 FF00:0002/20/20/0\"\n---\n\
        w 10 FF 83 B5 20 00 00\n\
        r 11 FF 83 B5 20 09 08 40 A9 11 00 02 00 00 00 00 00 00 00 00\n\
        w 10 FF 83 B5 21 00 00\n\
        r 10 FF 8F 83 B5 09 00\n\
        w 10 01 00 1E 00 00 5B\n\
        r 11 01 00 1E 04 02 5B 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
        w 10 01 00 0E 10 04 00\n\
        r 11 01 00 0E 06 00 05 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
        w 10 01 06 0E 00 00 00\n\
        r 11 01 06 0E 0F 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
        w 10 01 06 1E 00 00 00\n\
        r 11 01 06 1E 10 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
        r 11 01 06 00 0E 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
        r 10 01 41 11 62 A9 40\n";

    fn worker() -> Worker<ReadOnly<Replay>> {
        let capture = Capture::parse(SCRIPT).unwrap();
        let replay = Replay::new(&capture).unwrap();
        let info = replay.info().clone();
        let guarded = ReadOnly::new(replay, Box::new(HidppPolicy::new(SWID_DAEMON)));
        Worker::new(Session::new(guarded, SWID_DAEMON), &info)
    }

    #[test]
    fn startup_battery_event_and_disconnect() {
        let mut w = worker();
        w.init().unwrap();
        let slots = w.slots();
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].short_name, "Superlight 2");
        assert_eq!(slots[0].kind, DeviceKind::Mouse);
        assert_eq!(
            slots[0].battery,
            Some(Battery::new(16, ChargeState::Discharging))
        );

        // Battery event: 14 %, level critical.
        let event = w.session.next_event(Duration::ZERO).unwrap().unwrap();
        assert!(w.handle(&event).unwrap());
        assert_eq!(w.slots()[0].battery.unwrap().percent, Some(14));

        // Mouse switched off: last value stays, faded.
        let event = w.session.next_event(Duration::ZERO).unwrap().unwrap();
        assert!(w.handle(&event).unwrap());
        let slot = &w.slots()[0];
        assert!(!slot.online);
        assert!(slot.battery.unwrap().stale);
    }

    #[test]
    fn unrelated_events_change_nothing() {
        let mut w = worker();
        w.init().unwrap();
        // Backlight event of the MX Keys S style: feature index 0x0C, event 0.
        let backlight = [0x11, 0x01, 0x0C, 0x00, 0x08, 0x07, 0x04, 0, 0, 0];
        assert!(!w.handle(&backlight).unwrap());
    }
}
