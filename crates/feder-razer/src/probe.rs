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
    /// Lighting zones from the device database.
    pub leds: Vec<LedReport>,
    /// Button assignments, if read.
    pub buttons: Option<Result<ButtonsReport, String>>,
    /// Commands the device does not support.
    pub unsupported: Vec<&'static str>,
    pub errors: Vec<String>,
}

/// What the probe found out about one LED.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedReport {
    pub id: u8,
    pub name: &'static str,
    /// Transaction ID the lighting commands answered to.
    pub txid: Option<u8>,
    pub brightness: Option<u8>,
    /// Raw effect record (0F:82), or why it could not be read.
    pub effect: Result<Vec<u8>, String>,
}

/// All button assignments: per control ID the function bytes of bank 0
/// (active) and bank 1 (stored), each for the normal and the HyperShift layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonsReport {
    pub ids: Vec<u8>,
    /// `[bank][layer]` per control, in the order of `ids`.
    pub functions: Vec<[[[u8; 7]; 2]; 2]>,
}

/// Reads the button list and every assignment (4 reads per control).
pub fn read_buttons<T: HidTransport>(session: &mut Razer<T>) -> Result<ButtonsReport, RazerError> {
    let ids = session.button_ids()?;
    let mut functions = Vec::with_capacity(ids.len());
    for &id in &ids {
        let mut f = [[[0u8; 7]; 2]; 2];
        for bank in 0..2u8 {
            for layer in 0..2u8 {
                f[usize::from(bank)][usize::from(layer)] =
                    session.button_function(bank, id, layer)?;
            }
        }
        functions.push(f);
    }
    Ok(ButtonsReport { ids, functions })
}

/// Transaction IDs tried for lighting: the device's own, then 0x3F.
const LED_TXIDS: [u8; 2] = [0, 0x3F];

/// Transaction IDs to try when the database has none or it does not answer.
const FALLBACK_TXIDS: [u8; 3] = [0x1F, 0x3F, 0xFF];

/// Runs the inspection, including the lighting zones. `delay` overrides the
/// database's request delay (`Some(Duration::ZERO)` for replays).
pub fn run<T: HidTransport>(transport: T, delay: Option<Duration>) -> (RazerReport, T) {
    run_with(transport, delay, true)
}

/// Runs the inspection; `lighting` also reads the LEDs (captures from before
/// 2026-11-27 do not contain these reads).
pub fn run_with<T: HidTransport>(
    transport: T,
    delay: Option<Duration>,
    lighting: bool,
) -> (RazerReport, T) {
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
    if lighting {
        let own = session.txid();
        for led in params.map_or(&[][..], |p| p.leds) {
            let mut found = LedReport {
                id: led.id,
                name: led.name,
                txid: None,
                brightness: None,
                effect: Err("not read".into()),
            };
            for txid in LED_TXIDS.map(|t| if t == 0 { own } else { t }) {
                session.set_txid(txid);
                match session.led_brightness(led.id) {
                    Ok(level) => {
                        found.txid = Some(txid);
                        found.brightness = Some(level);
                        found.effect = session.led_effect(led.id).map_err(|e| e.to_string());
                        break;
                    }
                    Err(RazerError::Transport(e)) => {
                        report.errors.push(format!("LED {:#04X}: {e}", led.id));
                        break;
                    }
                    Err(_) => {}
                }
            }
            session.set_txid(own);
            report.leds.push(found);
        }
        if def.is_some_and(|d| d.has(CapabilityKind::ButtonRemap)) {
            report.buttons = Some(read_buttons(&mut session).map_err(|e| e.to_string()));
        }
    }
    (report, session.into_inner())
}
