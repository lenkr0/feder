//! Tooltip texts. Windows limits a tray tooltip to 127 UTF-16 units.

use feder_core::{ChargeState, DeviceView};

use crate::strings::Strings;

/// Maximum tooltip length in UTF-16 units (the field holds 128 including NUL).
pub const MAX_UNITS: usize = 127;

/// One line per device, e.g. "Superlight 2: 87 % (lädt)".
pub fn device_line(view: &DeviceView<'_>, s: &Strings) -> String {
    let name = &view.info.short_name;
    let Some(battery) = view.battery else {
        return format!("{name}: {}", s.no_battery);
    };
    let level = battery
        .percent
        .map_or_else(|| "?".to_owned(), |p| format!("{p}{}%", s.percent_sep));
    let state = if battery.stale {
        Some(s.asleep)
    } else {
        match battery.charge {
            ChargeState::Charging => Some(s.charging),
            ChargeState::Full => Some(s.full),
            ChargeState::Discharging | ChargeState::Unknown => None,
        }
    };
    match state {
        Some(state) => format!("{name}: {level} ({state})"),
        None => format!("{name}: {level}"),
    }
}

/// Joins `first` and `others` line by line, dropping whole lines that would
/// not fit. `first` is always kept (and cut if it alone is too long).
pub fn join(first: &str, others: &[&str]) -> String {
    let mut out: String = first.to_owned();
    let mut units = first.encode_utf16().count();
    for line in others {
        let needed = 1 + line.encode_utf16().count();
        if units + needed > MAX_UNITS {
            break;
        }
        out.push('\n');
        out.push_str(line);
        units += needed;
    }
    out
}

#[cfg(test)]
mod tests {
    use feder_core::{Battery, Connection, DeviceId, DeviceInfo, DeviceKind, Family};

    use super::*;
    use crate::strings::{DE, EN};

    fn info() -> DeviceInfo {
        DeviceInfo {
            id: DeviceId::new("mock:x"),
            name: "PRO X SUPERLIGHT 2".into(),
            short_name: "Superlight 2".into(),
            kind: DeviceKind::Mouse,
            family: Family::Mock,
            connection: Connection::Receiver,
            db_id: None,
        }
    }

    fn line(battery: Option<Battery>, s: &Strings) -> String {
        let info = info();
        device_line(
            &DeviceView {
                info: &info,
                battery,
                capabilities: &[],
            },
            s,
        )
    }

    #[test]
    fn formats_lines() {
        assert_eq!(
            line(Some(Battery::new(87, ChargeState::Discharging)), &DE),
            "Superlight 2: 87 %"
        );
        assert_eq!(
            line(Some(Battery::new(40, ChargeState::Charging)), &DE),
            "Superlight 2: 40 % (lädt)"
        );
        assert_eq!(
            line(Some(Battery::new(40, ChargeState::Full)), &EN),
            "Superlight 2: 40% (full)"
        );
        assert_eq!(
            line(
                Some(Battery::new(55, ChargeState::Discharging).into_stale()),
                &DE
            ),
            "Superlight 2: 55 % (schläft)"
        );
        assert_eq!(line(Some(Battery::unknown()), &EN), "Superlight 2: ?");
    }

    #[test]
    fn join_respects_limit() {
        let long = "x".repeat(60);
        let tip = join(&long, &[&long, &long]);
        assert_eq!(tip.lines().count(), 2);
        assert!(tip.encode_utf16().count() <= MAX_UNITS);
    }
}
