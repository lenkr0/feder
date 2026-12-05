//! Bluetooth headphones in the configuration window.
//!
//! For now they are listed with their battery level only, read from Windows
//! like in the tray; nothing is ever written. Settings (noise cancelling,
//! EQ) follow with the vendor protocols in phase 9.

use std::sync::Arc;

use feder_core::write::{Backup, ConfigDevice, DeviceSettings, WriteConsent, WritePlan};
use feder_core::{Battery, Capability, ChargeState, DeviceInfo, Error, Result};

use crate::{BtSource, Headset, WindowsSource, shown_as};

/// Connected headphones as the tray shows them.
pub fn find() -> Vec<Box<dyn ConfigDevice>> {
    find_in(Arc::new(WindowsSource))
}

fn find_in(source: Arc<dyn BtSource>) -> Vec<Box<dyn ConfigDevice>> {
    let snapshot = match source.snapshot() {
        Ok(s) => s,
        Err(e) => {
            log::warn!("cannot list Bluetooth devices: {e}");
            return Vec::new();
        }
    };
    snapshot
        .iter()
        .filter_map(|s| {
            let def = shown_as(s)?;
            let headset = Headset::new(s, def, Arc::clone(&source));
            Some(Box::new(HeadsetConfig {
                battery: s
                    .battery
                    .map(|level| Battery::new(level, ChargeState::Unknown)),
                info: headset.info,
                capabilities: headset.capabilities,
            }) as Box<dyn ConfigDevice>)
        })
        .collect()
}

/// A headset without settings (yet).
#[derive(Debug)]
struct HeadsetConfig {
    info: DeviceInfo,
    capabilities: Vec<Capability>,
    battery: Option<Battery>,
}

fn no_settings() -> Error {
    Error::Refused("Feder has no settings for headphones yet".into())
}

impl ConfigDevice for HeadsetConfig {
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
        Ok(DeviceSettings::default())
    }

    fn backup(&mut self) -> Result<Backup> {
        Err(no_settings())
    }

    fn plan(&mut self, _wanted: &DeviceSettings) -> Result<WritePlan> {
        Err(no_settings())
    }

    fn plan_restore(&mut self, _backup: &Backup) -> Result<WritePlan> {
        Err(no_settings())
    }

    fn execute(&mut self, _plan: &WritePlan, _consent: &WriteConsent) -> Result<DeviceSettings> {
        Err(no_settings())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::BtSnapshot;

    #[derive(Debug)]
    struct Fake(Mutex<Vec<BtSnapshot>>);

    impl BtSource for Fake {
        fn snapshot(&self) -> Result<Vec<BtSnapshot>> {
            Ok(self.0.lock().unwrap().clone())
        }
    }

    #[test]
    fn lists_the_connected_headsets_with_their_battery() {
        let device = |id: &str, name: &str, connected, battery| BtSnapshot {
            id: id.into(),
            name: name.into(),
            low_energy: false,
            connected,
            battery,
        };
        let fake = Arc::new(Fake(Mutex::new(vec![
            device("a", "EarFun Free Pro 3", true, Some(90)),
            device("b", "MOMENTUM 4", false, Some(70)),
            device("c", "Some Phone", true, None),
        ])));
        let mut found = find_in(fake);
        assert_eq!(found.len(), 1);
        let earfun = found[0].as_mut();
        assert_eq!(earfun.info().name, "EarFun Free Pro 3");
        assert_eq!(earfun.battery().and_then(|b| b.percent), Some(90));
        assert_eq!(earfun.capabilities(), &[Capability::Battery]);
        assert!(earfun.read_settings().is_ok());
        assert!(earfun.backup().is_err(), "nothing to write");
    }
}
