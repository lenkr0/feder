//! Simulated devices for the demo mode and for tests.

use std::time::{Duration, Instant};

use crate::{
    BackendEvent, Battery, Capability, ChargeState, Connection, Device, DeviceBackend, DeviceId,
    DeviceInfo, DeviceKind, Family, NoiseMode, Result,
};

/// Simulated battery behaviour.
#[derive(Clone, Copy, Debug)]
pub struct MockBattery {
    /// Level at the first reading.
    pub start: u8,
    /// Whether the device starts out charging.
    pub charging: bool,
    /// Percentage points per reading (charging goes twice as fast).
    pub step: u8,
    /// Time between readings.
    pub interval: Duration,
}

/// Description of one simulated device.
#[derive(Clone, Debug)]
pub struct MockSpec {
    /// Unique key; the device ID becomes `mock:<key>`.
    pub key: &'static str,
    pub name: &'static str,
    pub short_name: &'static str,
    pub kind: DeviceKind,
    pub connection: Connection,
    pub capabilities: Vec<Capability>,
    /// `None` for devices without battery (wired mice).
    pub battery: Option<MockBattery>,
    /// Devices in the same group are never present at the same time.
    /// Used to simulate switching between headphones.
    pub group: Option<u8>,
}

/// Backend that serves [`MockSpec`] devices.
#[derive(Debug)]
pub struct MockBackend {
    specs: Vec<MockSpec>,
    present: Vec<bool>,
    reported: Vec<bool>,
    switch_every: Option<Duration>,
}

impl MockBackend {
    /// Creates a backend. In every group only the first device is present at
    /// the start; with `switch_every`, presence rotates through the group.
    pub fn new(specs: Vec<MockSpec>, switch_every: Option<Duration>) -> Self {
        let mut seen_groups = Vec::new();
        let present = specs
            .iter()
            .map(|s| match s.group {
                None => true,
                Some(g) if seen_groups.contains(&g) => false,
                Some(g) => {
                    seen_groups.push(g);
                    true
                }
            })
            .collect();
        let reported = vec![false; specs.len()];
        MockBackend {
            specs,
            present,
            reported,
            switch_every,
        }
    }

    /// The device set shown by `feder-tray --demo` and the config design probe.
    pub fn demo() -> Self {
        Self::new(demo_specs(), Some(Duration::from_secs(45)))
    }

    fn diff(&mut self) -> Vec<BackendEvent> {
        let mut events = Vec::new();
        for (i, spec) in self.specs.iter().enumerate() {
            match (self.present[i], self.reported[i]) {
                (true, false) => events.push(BackendEvent::Added(Box::new(MockDevice::new(spec)))),
                (false, true) => events.push(BackendEvent::Removed(mock_id(spec.key))),
                _ => {}
            }
            self.reported[i] = self.present[i];
        }
        events
    }

    fn rotate_groups(&mut self) {
        let mut groups: Vec<u8> = self.specs.iter().filter_map(|s| s.group).collect();
        groups.sort_unstable();
        groups.dedup();
        for group in groups {
            let members: Vec<usize> = (0..self.specs.len())
                .filter(|&i| self.specs[i].group == Some(group))
                .collect();
            let current = members.iter().position(|&i| self.present[i]).unwrap_or(0);
            let next = (current + 1) % members.len();
            for (pos, &i) in members.iter().enumerate() {
                self.present[i] = pos == next;
            }
        }
    }
}

impl DeviceBackend for MockBackend {
    fn family(&self) -> Family {
        Family::Mock
    }

    fn rescan(&mut self) -> Result<Vec<BackendEvent>> {
        Ok(self.diff())
    }

    fn tick(&mut self, _now: Instant) -> Vec<BackendEvent> {
        self.rotate_groups();
        self.diff()
    }

    fn tick_interval(&self) -> Option<Duration> {
        self.switch_every
    }
}

fn mock_id(key: &str) -> DeviceId {
    DeviceId::new(format!("mock:{key}"))
}

#[derive(Debug)]
struct MockDevice {
    info: DeviceInfo,
    capabilities: Vec<Capability>,
    battery: Option<SimBattery>,
}

#[derive(Debug)]
struct SimBattery {
    percent: u8,
    charge: ChargeState,
    step: u8,
    interval: Duration,
    first_read: bool,
    full_hold: u8,
}

impl MockDevice {
    fn new(spec: &MockSpec) -> Self {
        MockDevice {
            info: DeviceInfo {
                id: mock_id(spec.key),
                name: spec.name.to_owned(),
                short_name: spec.short_name.to_owned(),
                kind: spec.kind,
                family: Family::Mock,
                connection: spec.connection,
                db_id: None,
            },
            capabilities: spec.capabilities.clone(),
            battery: spec.battery.map(|b| SimBattery {
                percent: b.start.min(100),
                charge: if b.charging {
                    ChargeState::Charging
                } else {
                    ChargeState::Discharging
                },
                step: b.step.max(1),
                interval: b.interval,
                first_read: true,
                full_hold: 0,
            }),
        }
    }
}

impl SimBattery {
    /// Advances the simulation: discharge until nearly empty, then "plug in",
    /// charge to full, stay full for a while and start over.
    fn advance(&mut self) {
        match self.charge {
            ChargeState::Discharging | ChargeState::Unknown => {
                if self.percent <= self.step + 2 {
                    self.charge = ChargeState::Charging;
                } else {
                    self.percent -= self.step;
                }
            }
            ChargeState::Charging => {
                self.percent = self.percent.saturating_add(self.step * 2).min(100);
                if self.percent == 100 {
                    self.charge = ChargeState::Full;
                    self.full_hold = 3;
                }
            }
            ChargeState::Full => {
                if self.full_hold == 0 {
                    self.charge = ChargeState::Discharging;
                } else {
                    self.full_hold -= 1;
                }
            }
        }
    }
}

impl Device for MockDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    fn read_battery(&mut self) -> Result<Option<Battery>> {
        let Some(sim) = self.battery.as_mut() else {
            return Ok(None);
        };
        if sim.first_read {
            sim.first_read = false;
        } else {
            sim.advance();
        }
        Ok(Some(Battery::new(sim.percent, sim.charge)))
    }

    fn poll_interval(&self) -> Option<Duration> {
        self.battery.as_ref().map(|b| b.interval)
    }
}

/// The simulated devices of the demo mode (all of them, ignoring groups).
pub fn demo_specs() -> Vec<MockSpec> {
    let every = Duration::from_secs(3);
    let battery = |start, charging| {
        Some(MockBattery {
            start,
            charging,
            step: 1,
            interval: every,
        })
    };
    vec![
        MockSpec {
            key: "superlight2",
            name: "PRO X SUPERLIGHT 2",
            short_name: "Superlight 2",
            kind: DeviceKind::Mouse,
            connection: Connection::Receiver,
            capabilities: vec![
                Capability::Battery,
                Capability::Dpi {
                    min: 100,
                    max: 32_000,
                    step: 50,
                    max_stages: 5,
                },
                Capability::PollingRate {
                    rates_hz: vec![125, 250, 500, 1000, 2000, 4000, 8000],
                },
                Capability::OnboardProfiles { count: 5 },
            ],
            battery: battery(87, false),
            group: None,
        },
        MockSpec {
            key: "mxkeys",
            name: "MX Keys S",
            short_name: "MX Keys S",
            kind: DeviceKind::Keyboard,
            connection: Connection::Bluetooth,
            capabilities: vec![
                Capability::Battery,
                Capability::Backlight { levels: 8 },
                Capability::FnLock,
            ],
            battery: battery(42, true),
            group: None,
        },
        MockSpec {
            key: "momentum4",
            name: "MOMENTUM 4",
            short_name: "Momentum 4",
            kind: DeviceKind::Headset,
            connection: Connection::Bluetooth,
            capabilities: vec![
                Capability::Battery,
                Capability::NoiseControl {
                    modes: vec![
                        NoiseMode::Off,
                        NoiseMode::Anc,
                        NoiseMode::AdaptiveAnc,
                        NoiseMode::Transparency,
                        NoiseMode::WindReduction,
                    ],
                },
            ],
            battery: battery(18, false),
            group: Some(1),
        },
        MockSpec {
            key: "freepro3",
            name: "EarFun Free Pro 3",
            short_name: "Free Pro 3",
            kind: DeviceKind::Headset,
            connection: Connection::Bluetooth,
            capabilities: vec![
                Capability::Battery,
                Capability::NoiseControl {
                    modes: vec![NoiseMode::Off, NoiseMode::Anc, NoiseMode::Transparency],
                },
                Capability::Equalizer {
                    bands_hz: vec![31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16_000],
                    min_db: -6,
                    max_db: 6,
                },
                Capability::Gestures,
            ],
            battery: battery(64, false),
            group: Some(1),
        },
        MockSpec {
            key: "nagax",
            name: "Razer Naga X",
            short_name: "Naga X",
            kind: DeviceKind::Mouse,
            connection: Connection::Usb,
            capabilities: vec![
                Capability::Dpi {
                    min: 100,
                    max: 18_000,
                    step: 50,
                    max_stages: 5,
                },
                Capability::PollingRate {
                    rates_hz: vec![125, 500, 1000],
                },
                Capability::Lighting {
                    zones: vec![
                        crate::LightZone {
                            id: 0x01,
                            name: "Scroll wheel".into(),
                            rgb: true,
                        },
                        crate::LightZone {
                            id: 0x11,
                            name: "Side buttons".into(),
                            rgb: true,
                        },
                    ],
                },
                Capability::ButtonRemap {
                    buttons: (0x40..0x4C)
                        .map(|id| crate::button::ButtonInfo {
                            id,
                            name: crate::button::razer_button_name(id),
                            locked: false,
                        })
                        .collect(),
                    layers: 2,
                },
            ],
            battery: None,
            group: None,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulation_cycles_through_states() {
        let mut sim = SimBattery {
            percent: 4,
            charge: ChargeState::Discharging,
            step: 1,
            interval: Duration::from_secs(1),
            first_read: false,
            full_hold: 0,
        };
        sim.advance();
        assert_eq!((sim.percent, sim.charge), (3, ChargeState::Discharging));
        sim.advance();
        assert_eq!((sim.percent, sim.charge), (3, ChargeState::Charging));

        let mut states = Vec::new();
        for _ in 0..100 {
            sim.advance();
            states.push((sim.percent, sim.charge));
        }
        assert!(states.contains(&(100, ChargeState::Full)));
        assert!(states.contains(&(99, ChargeState::Discharging)));
    }

    #[test]
    fn demo_has_one_headset_at_a_time() {
        let mut backend = MockBackend::demo();
        let events = backend.rescan().unwrap();
        let headsets = events
            .iter()
            .filter(|e| match e {
                BackendEvent::Added(d) => d.info().kind == DeviceKind::Headset,
                BackendEvent::Removed(_) => false,
            })
            .count();
        assert_eq!(headsets, 1);
    }
}
