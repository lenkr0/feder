//! The read-only inspection of a Razer device, used by `feder-probe`.

use std::time::Duration;

use feder_core::db::{self, DeviceDef};
use feder_core::transport::HidTransport;
use feder_core::{Battery, CapabilityKind, ChargeState};

use crate::{Razer, RazerError, battery_percent};

/// Everything the probe found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RazerReport {
    pub db_id: Option<&'static str>,
    /// Transaction ID the device answered to.
    pub txid: Option<u8>,
    pub firmware: Option<(u8, u8)>,
    pub device_mode: Option<u8>,
    pub battery_raw: Option<u8>,
    pub battery: Option<Battery>,
    pub charging: Option<bool>,
    pub dpi: Option<(u16, u16)>,
    pub dpi_stages: Option<(u8, Vec<(u16, u16)>)>,
    pub polling_hz: Option<u16>,
    pub idle_seconds: Option<u16>,
    pub low_battery_raw: Option<u8>,
    /// Commands the device does not support.
    pub unsupported: Vec<&'static str>,
    pub errors: Vec<String>,
}

/// Transaction IDs to try when the database has none or it does not answer.
const FALLBACK_TXIDS: [u8; 3] = [0x1F, 0x3F, 0xFF];

/// Runs the inspection. `delay` overrides the database's request delay
/// (`Some(Duration::ZERO)` for replays).
pub fn run<T: HidTransport>(transport: T, delay: Option<Duration>) -> (RazerReport, T) {
    let info = transport.info().clone();
    let def: Option<&'static DeviceDef> = db::find_usb(
        info.vid,
        info.pid,
        info.interface,
        None,
        info.product.as_deref(),
    )
    .or_else(|| db::find_usb(info.vid, info.pid, None, None, None));
    let params = def.and_then(|d| d.razer);
    let delay = delay
        .unwrap_or_else(|| Duration::from_millis(u64::from(params.map_or(35, |p| p.delay_ms))));
    let mut report = RazerReport {
        db_id: def.map(|d| d.id),
        ..RazerReport::default()
    };
    let mut session = Razer::new(transport, params.map_or(0x1F, |p| p.txid), delay);

    // Find the transaction ID with a harmless firmware request.
    let mut candidates: Vec<u8> = params.map(|p| p.txid).into_iter().collect();
    for txid in FALLBACK_TXIDS {
        if !candidates.contains(&txid) {
            candidates.push(txid);
        }
    }
    for txid in candidates {
        session.set_txid(txid);
        match session.firmware() {
            Ok(fw) => {
                report.txid = Some(txid);
                report.firmware = Some(fw);
                break;
            }
            Err(RazerError::Transport(e)) => {
                report.errors.push(format!("firmware: {e}"));
                return (report, session.into_inner());
            }
            Err(e) => report
                .errors
                .push(format!("firmware with txid {txid:#04X}: {e}")),
        }
    }
    if report.txid.is_none() {
        return (report, session.into_inner());
    }
    report.errors.clear();

    let has_battery = def.is_none_or(|d| d.has(CapabilityKind::Battery));
    macro_rules! read {
        ($field:ident, $call:expr, $name:literal) => {
            match $call {
                Ok(v) => report.$field = Some(v),
                Err(RazerError::Unsupported) => report.unsupported.push($name),
                Err(e) => report.errors.push(format!("{}: {e}", $name)),
            }
        };
    }
    read!(device_mode, session.device_mode(), "device mode");
    if has_battery {
        read!(battery_raw, session.battery_raw(), "battery");
        report.battery = report
            .battery_raw
            .map(|raw| Battery::new(battery_percent(raw), ChargeState::Unknown));
        read!(charging, session.charging(), "charging");
        read!(idle_seconds, session.idle_seconds(), "idle time");
        read!(
            low_battery_raw,
            session.low_battery_raw(),
            "low-battery threshold"
        );
    }
    read!(dpi, session.dpi(), "DPI");
    read!(dpi_stages, session.dpi_stages(), "DPI stages");
    match session.polling_hz() {
        Ok(hz) => report.polling_hz = hz,
        Err(RazerError::Unsupported) => report.unsupported.push("polling rate"),
        Err(e) => report.errors.push(format!("polling rate: {e}")),
    }
    (report, session.into_inner())
}
