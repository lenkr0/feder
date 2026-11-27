//! The standard read-only inspection of a HID++ interface, used by
//! `feder-probe` for captures and "new device" reports.

use feder_core::Battery;
use feder_core::db::{self, ReceiverKind};
use feder_core::transport::HidTransport;

use crate::features::{
    BACKLIGHT2, BATTERY_STATUS, BATTERY_VOLTAGE, CHANGE_HOST, FN_INVERSION_WITH_DEFAULT,
    HOSTS_INFO, ONBOARD_PROFILES, UNIFIED_BATTERY,
};
use crate::onboard::{self, OnboardInfo, ProfileValues};
use crate::receiver::{self, Pairing};
use crate::session::FeatureEntry;
use crate::settings::{self, DpiInfo, ProfileMode, RateInfo};
use crate::{HidppError, INDEX_SELF, Ping, Session, battery};

/// Everything the probe found.
#[derive(Clone, Debug, Default)]
pub struct ProbeResult {
    pub receiver: Option<ReceiverReport>,
    pub devices: Vec<DeviceReport>,
}

/// A wireless receiver and its slots.
#[derive(Clone, Debug)]
pub struct ReceiverReport {
    pub name: Option<&'static str>,
    pub kind: ReceiverKind,
    pub notification_flags: Option<u32>,
    pub connected: Option<u8>,
    pub pairings: Vec<Pairing>,
}

/// One HID++ device (paired or directly connected).
#[derive(Clone, Debug)]
pub struct DeviceReport {
    pub index: u8,
    pub wpid: Option<u16>,
    pub db_id: Option<&'static str>,
    pub ping: Option<Ping>,
    pub name: Option<String>,
    pub kind: Option<u8>,
    pub features: Vec<FeatureEntry>,
    pub battery: Option<Battery>,
    pub dpi: Option<DpiInfo>,
    pub rate: Option<RateInfo>,
    pub profile_mode: Option<ProfileMode>,
    pub onboard: Option<OnboardReport>,
    pub keyboard: Option<KeyboardReport>,
    pub errors: Vec<String>,
}

/// Raw keyboard settings as read by the probe (read-only): host index,
/// backlight (0x1982) and Fn inversion (0x40A3). Kept as reply bytes until
/// the layouts are confirmed on a device.
#[derive(Clone, Debug, Default)]
pub struct KeyboardReport {
    /// 0x1814 fn 0: host count, current host, ...
    pub change_host: Option<Vec<u8>>,
    /// 0x1815 fn 0: capabilities, reserved, host count, current host.
    pub hosts_info: Option<Vec<u8>>,
    /// 0x1982 fn 0: backlight configuration.
    pub backlight: Option<Vec<u8>>,
    /// 0x1982 fn 2.
    pub backlight_levels: Option<Vec<u8>>,
    /// 0x40A3 fn 0 for each host index that answered.
    pub fn_inversion: Vec<(u8, Vec<u8>)>,
}

/// Reads host index, backlight and Fn inversion (all read-only).
fn read_keyboard<T: HidTransport>(
    session: &mut Session<T>,
    device: &mut DeviceReport,
    table: &[FeatureEntry],
) -> Option<KeyboardReport> {
    let index = device.index;
    let backlight = Session::<T>::find(table, BACKLIGHT2);
    let fn_inv = Session::<T>::find(table, FN_INVERSION_WITH_DEFAULT);
    if backlight.is_none() && fn_inv.is_none() {
        return None;
    }
    let mut report = KeyboardReport::default();
    let mut call = |device: &mut DeviceReport, what: &str, i: u8, f: u8, p: &[u8]| match session
        .call(index, i, f, p)
    {
        Ok(reply) => Some(reply),
        Err(e) => {
            device.errors.push(format!("{what}: {e}"));
            None
        }
    };
    if let Some(i) = Session::<T>::find(table, CHANGE_HOST) {
        report.change_host = call(device, "change host info", i, 0, &[]);
    }
    if let Some(i) = Session::<T>::find(table, HOSTS_INFO) {
        report.hosts_info = call(device, "hosts info", i, 0, &[]);
    }
    if let Some(i) = backlight {
        report.backlight = call(device, "backlight", i, 0, &[]);
        report.backlight_levels = call(device, "backlight levels", i, 2, &[]);
    }
    if let Some(i) = fn_inv {
        let hosts = report
            .hosts_info
            .as_ref()
            .and_then(|r| r.get(2).copied())
            .unwrap_or(1)
            .clamp(1, 3);
        for host in 0..hosts {
            if let Some(reply) = call(device, "Fn inversion", i, 0, &[host]) {
                report.fn_inversion.push((host, reply));
            }
        }
    }
    Some(report)
}

/// The onboard-profile memory as read by the probe (read-only).
#[derive(Clone, Debug)]
pub struct OnboardReport {
    pub info: OnboardInfo,
    /// Sector of the active profile.
    pub active: u16,
    /// The profile directory (sector 0).
    pub directory: Vec<u8>,
    /// The active profile sector.
    pub profile: Vec<u8>,
    /// DPI stages and report rate decoded from the active profile.
    pub values: Result<ProfileValues, String>,
}

/// Reads the onboard-profile info, the directory and the active profile.
pub fn read_onboard<T: HidTransport>(
    session: &mut Session<T>,
    dev: u8,
    index: u8,
) -> Result<OnboardReport, HidppError> {
    let info = onboard::read_info(session, dev, index)?;
    let active = onboard::current_profile(session, dev, index)?;
    let directory =
        onboard::read_sector(session, dev, index, onboard::DIRECTORY, info.sector_size)?;
    let profile = onboard::read_sector(session, dev, index, active, info.sector_size)?;
    let values = match info.layout() {
        Some(layout) => onboard::decode(layout, &profile),
        None => Err(format!("unknown profile format {}", info.format)),
    };
    Ok(OnboardReport {
        info,
        active,
        directory,
        profile,
        values,
    })
}

impl DeviceReport {
    fn new(index: u8, wpid: Option<u16>) -> Self {
        DeviceReport {
            index,
            wpid,
            db_id: wpid.and_then(db::find_wireless).map(|d| d.id),
            ping: None,
            name: None,
            kind: None,
            features: Vec::new(),
            battery: None,
            dpi: None,
            rate: None,
            profile_mode: None,
            onboard: None,
            keyboard: None,
            errors: Vec::new(),
        }
    }
}

/// Runs the read-only inspection.
///
/// A known receiver (device database) is asked for its paired devices;
/// everything else is treated as a directly connected device (USB cable,
/// Bluetooth) at index 0xFF.
/// What the probe reads besides identity and battery.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Also read DPI, report rate and profile mode.
    pub settings: bool,
    /// Also read the onboard-profile memory (directory and active profile).
    pub onboard: bool,
    /// Also read keyboard settings (host, backlight, F-key mode).
    pub keyboard: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            settings: true,
            onboard: true,
            keyboard: true,
        }
    }
}

/// Runs the read-only inspection with default options.
pub fn run<T: HidTransport>(session: &mut Session<T>) -> ProbeResult {
    run_with(session, Options::default())
}

/// Runs the read-only inspection.
pub fn run_with<T: HidTransport>(session: &mut Session<T>, options: Options) -> ProbeResult {
    let info = session.transport().info().clone();
    let mut result = ProbeResult::default();

    let Some(def) = db::receiver(info.vid, info.pid) else {
        let mut device = DeviceReport::new(INDEX_SELF, None);
        if let Some(d) = db::find_usb(info.vid, info.pid, info.interface, None, None)
            .or_else(|| db::find_bluetooth(info.vid, info.pid))
        {
            device.db_id = Some(d.id);
        }
        inspect(session, &mut device, options);
        result.devices.push(device);
        return result;
    };

    let mut report = ReceiverReport {
        name: Some(def.name),
        kind: def.kind,
        notification_flags: receiver::notification_flags(session).ok(),
        connected: receiver::connected_count(session).ok(),
        pairings: Vec::new(),
    };
    for slot in 1..=def.slots {
        match receiver::pairing(session, def.kind, slot) {
            Ok(Some(pairing)) => report.pairings.push(pairing),
            Ok(None) => {}
            Err(e) => log::debug!("slot {slot}: {e}"),
        }
    }
    for pairing in &report.pairings {
        let mut device = DeviceReport::new(pairing.slot, Some(pairing.wpid));
        inspect(session, &mut device, options);
        result.devices.push(device);
    }
    result.receiver = Some(report);
    result
}

/// Ping, feature table, name and battery of one device.
fn inspect<T: HidTransport>(session: &mut Session<T>, device: &mut DeviceReport, options: Options) {
    let index = device.index;
    let note = |device: &mut DeviceReport, what: &str, e: HidppError| {
        device.errors.push(format!("{what}: {e}"));
    };
    match session.ping(index) {
        Ok(ping) => device.ping = Some(ping),
        Err(e) => return note(device, "ping", e),
    }
    if !matches!(device.ping, Some(Ping::V2 { .. })) {
        return;
    }
    match session.feature_table(index) {
        Ok(table) => device.features = table,
        Err(e) => return note(device, "feature table", e),
    }
    let table = device.features.clone();
    match session.name_from_table(index, &table) {
        Some(Ok((name, kind))) => {
            device.name = Some(name);
            device.kind = kind;
        }
        Some(Err(e)) => note(device, "name", e),
        None => {}
    }
    let read = if let Some(i) = Session::<T>::find(&table, UNIFIED_BATTERY) {
        session.call(index, i, 0, &[]).and_then(|caps| {
            session
                .call(index, i, 1, &[])
                .map(|status| battery::parse_unified(Some(&caps), &status))
        })
    } else if let Some(i) = Session::<T>::find(&table, BATTERY_STATUS) {
        session
            .call(index, i, 0, &[])
            .map(|p| battery::parse_status(&p))
    } else if let Some(i) = Session::<T>::find(&table, BATTERY_VOLTAGE) {
        session
            .call(index, i, 0, &[])
            .map(|p| battery::parse_voltage(&p))
    } else {
        Ok(None)
    };
    match read {
        Ok(b) => device.battery = b,
        Err(e) => note(device, "battery", e),
    }
    if !options.settings {
        return;
    }
    match settings::read_dpi(session, index, &table) {
        Some(Ok(dpi)) => device.dpi = Some(dpi),
        Some(Err(e)) => note(device, "DPI", e),
        None => {}
    }
    match settings::read_rate(session, index, &table) {
        Some(Ok(rate)) => device.rate = Some(rate),
        Some(Err(e)) => note(device, "report rate", e),
        None => {}
    }
    match settings::read_profile_mode(session, index, &table) {
        Some(Ok(mode)) => device.profile_mode = Some(mode),
        Some(Err(e)) => note(device, "profile mode", e),
        None => {}
    }
    if options.keyboard {
        device.keyboard = read_keyboard(session, device, &table);
    }
    if !options.onboard {
        return;
    }
    if let Some(i) = Session::<T>::find(&table, ONBOARD_PROFILES) {
        match read_onboard(session, index, i) {
            Ok(report) => device.onboard = Some(report),
            Err(e) => note(device, "onboard profiles", e),
        }
    }
}
