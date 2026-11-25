/// Charging state as reported by a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargeState {
    /// Running on battery.
    Discharging,
    /// Connected to power and charging.
    Charging,
    /// Connected to power and fully charged.
    Full,
    /// The device does not report its charging state (e.g. AA batteries).
    Unknown,
}

/// One battery reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// Level in percent (0–100). `None` if the device cannot tell right now.
    pub percent: Option<u8>,
    /// Charging state.
    pub charge: ChargeState,
    /// `true` if this is the last known value and the device did not answer
    /// recently (for example because it is asleep).
    pub stale: bool,
}

impl Battery {
    /// A fresh reading with a known level. Values above 100 are clamped.
    pub fn new(percent: u8, charge: ChargeState) -> Self {
        Battery {
            percent: Some(percent.min(100)),
            charge,
            stale: false,
        }
    }

    /// A reading whose level is unknown.
    pub fn unknown() -> Self {
        Battery {
            percent: None,
            charge: ChargeState::Unknown,
            stale: false,
        }
    }

    /// The same reading, marked as stale.
    pub fn into_stale(self) -> Self {
        Battery {
            stale: true,
            ..self
        }
    }

    /// `true` while the device is connected to power.
    pub fn is_on_power(&self) -> bool {
        matches!(self.charge, ChargeState::Charging | ChargeState::Full)
    }

    /// `true` if the level is known, at or below `threshold` and the device is
    /// not connected to power.
    pub fn is_low(&self, threshold: u8) -> bool {
        !self.is_on_power() && self.percent.is_some_and(|p| p <= threshold)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_percent() {
        assert_eq!(
            Battery::new(250, ChargeState::Discharging).percent,
            Some(100)
        );
    }

    #[test]
    fn low_only_when_not_charging() {
        assert!(Battery::new(10, ChargeState::Discharging).is_low(15));
        assert!(Battery::new(15, ChargeState::Unknown).is_low(15));
        assert!(!Battery::new(16, ChargeState::Discharging).is_low(15));
        assert!(!Battery::new(10, ChargeState::Charging).is_low(15));
        assert!(!Battery::unknown().is_low(15));
    }
}
