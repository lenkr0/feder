//! Battery features: unified battery (0x1004), battery status (0x1000) and
//! battery voltage (0x1001).

use feder_core::{Battery, ChargeState};

/// Parses "get status" (function 1) of UNIFIED_BATTERY. `caps` is the reply
/// of "get capabilities" (function 0); without it, the percentage is trusted.
pub fn parse_unified(caps: Option<&[u8]>, status: &[u8]) -> Option<Battery> {
    let percent_supported = caps.is_none_or(|c| c.get(1).is_some_and(|f| f & 0x02 != 0));
    let (&percent, &level, &charging) = (status.first()?, status.get(1)?, status.get(2)?);
    let charge = match charging {
        0 => ChargeState::Discharging,
        1 | 2 => ChargeState::Charging,
        3 => ChargeState::Full,
        _ => ChargeState::Unknown,
    };
    let percent = if percent_supported && percent <= 100 {
        percent
    } else {
        // Coarse levels only: critical, low, good, full.
        match level {
            l if l & 0x08 != 0 => 95,
            l if l & 0x04 != 0 => 60,
            l if l & 0x02 != 0 => 20,
            l if l & 0x01 != 0 => 5,
            _ => {
                return Some(Battery {
                    charge,
                    ..Battery::unknown()
                });
            }
        }
    };
    Some(Battery::new(percent, charge))
}

/// Parses function 0 of BATTERY_STATUS.
pub fn parse_status(p: &[u8]) -> Option<Battery> {
    let (&percent, &status) = (p.first()?, p.get(2)?);
    let charge = match status {
        0 => ChargeState::Discharging,
        1 | 2 | 4 => ChargeState::Charging,
        3 => ChargeState::Full,
        _ => ChargeState::Unknown,
    };
    if percent == 0 || percent > 100 {
        return Some(Battery {
            charge,
            ..Battery::unknown()
        });
    }
    Some(Battery::new(percent, charge))
}

/// Parses function 0 of BATTERY_VOLTAGE.
pub fn parse_voltage(p: &[u8]) -> Option<Battery> {
    let millivolts = u16::from_be_bytes([*p.first()?, *p.get(1)?]);
    let flags = *p.get(2)?;
    let charge = if flags & 0x80 != 0 {
        match flags & 0x07 {
            0 => ChargeState::Charging,
            1 => ChargeState::Full,
            _ => ChargeState::Unknown,
        }
    } else {
        ChargeState::Discharging
    };
    Some(Battery::new(voltage_to_percent(millivolts), charge))
}

/// Approximate charge of a single Li-ion cell under light load, from a
/// generic discharge curve (own approximation, linear between the points).
pub fn voltage_to_percent(millivolts: u16) -> u8 {
    const CURVE: [(u16, u8); 9] = [
        (3500, 0),
        (3600, 8),
        (3680, 20),
        (3740, 35),
        (3800, 50),
        (3870, 62),
        (3950, 75),
        (4050, 88),
        (4180, 100),
    ];
    if millivolts <= CURVE[0].0 {
        return 0;
    }
    for pair in CURVE.windows(2) {
        let ((v0, p0), (v1, p1)) = (pair[0], pair[1]);
        if millivolts <= v1 {
            let t = f32::from(millivolts - v0) / f32::from(v1 - v0);
            return (f32::from(p0) + t * f32::from(p1 - p0)).round() as u8;
        }
    }
    100
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_battery() {
        let caps = [0x0F, 0x03];
        assert_eq!(
            parse_unified(Some(&caps), &[87, 0x04, 0, 0]),
            Some(Battery::new(87, ChargeState::Discharging))
        );
        assert_eq!(
            parse_unified(Some(&caps), &[100, 0x08, 3, 1]),
            Some(Battery::new(100, ChargeState::Full))
        );
        // Device without percentage support: coarse level "low".
        assert_eq!(
            parse_unified(Some(&[0x0F, 0x01]), &[0, 0x02, 1, 1]),
            Some(Battery::new(20, ChargeState::Charging))
        );
    }

    #[test]
    fn voltage_curve_is_monotonic() {
        assert_eq!(voltage_to_percent(3300), 0);
        assert_eq!(voltage_to_percent(4300), 100);
        let mut last = 0;
        for mv in (3500..=4180).step_by(10) {
            let p = voltage_to_percent(mv);
            assert!(p >= last, "{mv} mV");
            last = p;
        }
    }
}
