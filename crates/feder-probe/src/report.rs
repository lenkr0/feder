//! Human-readable output: console summaries and Markdown reports.

use std::fmt::Write as _;

use feder_core::capture::Capture;
use feder_core::db;
use feder_core::transport::HidInfo;
use feder_core::{Battery, ChargeState};
use feder_hidpp::probe::{DeviceReport, ProbeResult};
use feder_hidpp::receiver::kind_name;
use feder_hidpp::{Ping, features};

/// One line per interface, e.g. `046D:C547 mi_02  "USB Receiver"  [HID++] …`.
pub fn interface_line(info: &HidInfo) -> String {
    let mut line = format!("{:04X}:{:04X}", info.vid, info.pid);
    if let Some(i) = info.interface {
        let _ = write!(line, " mi_{i:02}");
    }
    if let Some(p) = &info.product {
        let _ = write!(line, "  \"{p}\"");
    }
    if feder_hidpp::is_hidpp(info) {
        line.push_str("  [HID++]");
    }
    if feder_razer::is_razer(info) {
        line.push_str("  [Razer]");
    }
    if let Some(name) = database_name(info) {
        let _ = write!(line, "  database: {name}");
    }
    line
}

fn database_name(info: &HidInfo) -> Option<&'static str> {
    db::receiver(info.vid, info.pid)
        .map(|r| r.name)
        .or_else(|| {
            db::find_usb(
                info.vid,
                info.pid,
                info.interface,
                None,
                info.product.as_deref(),
            )
            .map(|d| d.name)
        })
}

fn battery_text(b: &Battery) -> String {
    let level = b
        .percent
        .map_or_else(|| "unknown level".to_owned(), |p| format!("{p} %"));
    let state = match b.charge {
        ChargeState::Discharging => "discharging",
        ChargeState::Charging => "charging",
        ChargeState::Full => "full",
        ChargeState::Unknown => "state unknown",
    };
    format!("{level} ({state})")
}

fn ping_text(p: Option<Ping>) -> String {
    match p {
        Some(Ping::V2 { major, minor }) => format!("HID++ {major}.{minor}, online"),
        Some(Ping::V1) => "HID++ 1.0".into(),
        Some(Ping::Offline) => "offline (switched off, asleep or out of range)".into(),
        None => "no answer".into(),
    }
}

fn device_title(d: &DeviceReport) -> String {
    d.db_id
        .and_then(db::by_id)
        .map(|def| def.name.to_owned())
        .or_else(|| d.name.clone())
        .unwrap_or_else(|| "unknown device".into())
}

/// Feature name plus flags (0x80 obsolete, 0x40 hidden, 0x20 internal).
fn feature_label(id: u16, flags: u8) -> String {
    let name = features::name(id).unwrap_or("?");
    let marks: Vec<&str> = [(0x80, "obsolete"), (0x40, "hidden"), (0x20, "internal")]
        .into_iter()
        .filter(|(bit, _)| flags & bit != 0)
        .map(|(_, mark)| mark)
        .collect();
    if marks.is_empty() {
        name.to_owned()
    } else {
        format!("{name} ({})", marks.join(", "))
    }
}

/// Plain-text summary for the console.
pub fn summary(info: &HidInfo, result: &ProbeResult) -> String {
    let mut s = interface_line(info);
    s.push('\n');
    if let Some(r) = &result.receiver {
        let _ = writeln!(
            s,
            "  Receiver ({:?}), connected devices: {}, notification flags: {}",
            r.kind,
            r.connected.map_or_else(|| "?".into(), |c| c.to_string()),
            r.notification_flags
                .map_or_else(|| "?".into(), |f| format!("0x{f:06X}")),
        );
        if r.pairings.is_empty() {
            s.push_str("  No paired devices.\n");
        }
    }
    for d in &result.devices {
        let slot = if d.index == feder_hidpp::INDEX_SELF {
            "Device".to_owned()
        } else {
            format!("Slot {}", d.index)
        };
        let wpid = d.wpid.map(|w| format!(" WPID {w:04X}")).unwrap_or_default();
        let _ = writeln!(s, "  {slot}:{wpid} {}", device_title(d));
        let _ = writeln!(s, "    {}", ping_text(d.ping));
        if let Some(name) = &d.name {
            let kind = d.kind.map(device_kind).unwrap_or("?");
            let _ = writeln!(s, "    Name: {name} ({kind})");
        }
        if let Some(b) = &d.battery {
            let _ = writeln!(s, "    Battery: {}", battery_text(b));
        }
        for line in settings_lines(d) {
            let _ = writeln!(s, "    {line}");
        }
        if !d.features.is_empty() {
            let _ = writeln!(s, "    Features ({}):", d.features.len());
            for f in &d.features {
                let _ = writeln!(
                    s,
                    "      [{:02}] {:04X} v{} {}",
                    f.index,
                    f.id,
                    f.version,
                    feature_label(f.id, f.flags)
                );
            }
        }
        for e in &d.errors {
            let _ = writeln!(s, "    ! {e}");
        }
    }
    s
}

/// Names a HID++ notification for `feder-probe listen`.
pub fn describe_event(r: &[u8], tables: &[(u8, Vec<feder_hidpp::FeatureEntry>)]) -> String {
    if r.len() < 7 {
        return String::new();
    }
    let (index, b2, b3) = (r[1], r[2], r[3]);
    match b2 {
        0x41 => format!(
            "connection: slot {index}, WPID {:02X}{:02X}, link {}",
            r[6],
            r[5],
            if r[4] & 0x40 != 0 { "down" } else { "up" }
        ),
        0x40 => format!("device {index} disconnected/unpaired"),
        f if f < 0x80 => {
            let feature = tables
                .iter()
                .find(|(i, _)| *i == index)
                .and_then(|(_, t)| t.iter().find(|e| e.index == f))
                .map(|e| feature_label(e.id, e.flags))
                .unwrap_or_else(|| format!("feature index {f}"));
            format!("event {} of {feature} (device {index})", b3 >> 4)
        }
        _ => String::new(),
    }
}

/// DPI, report rate and profile mode as text lines.
fn settings_lines(d: &DeviceReport) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(dpi) = &d.dpi {
        let mut parts: Vec<String> = dpi
            .ranges
            .iter()
            .map(|r| format!("{}-{}/{}", r.from, r.to, r.step))
            .collect();
        parts.extend(dpi.values.iter().map(u16::to_string));
        let range = format!("{}-{}: {}", dpi.min, dpi.max, parts.join(", "));
        let default = dpi
            .default
            .map(|d| format!(", default {d}"))
            .unwrap_or_default();
        lines.push(format!("DPI: {} (supported {range}{default})", dpi.current));
    }
    if let Some(rate) = &d.rate {
        let current = rate
            .current_hz
            .map_or_else(|| "?".to_owned(), |hz| format!("{hz} Hz"));
        lines.push(format!(
            "Report rate: {current} (supported {:?} Hz)",
            rate.supported_hz
        ));
    }
    if let Some(mode) = d.profile_mode {
        lines.push(format!("Profile mode: {mode:?}"));
    }
    if let Some(o) = &d.onboard {
        lines.extend(onboard_lines(o));
    }
    if let Some(k) = &d.keyboard {
        lines.extend(keyboard_lines(k));
    }
    lines
}

fn hex(bytes: &[u8]) -> String {
    let end = bytes.iter().rposition(|&b| b != 0).map_or(1, |i| i + 1);
    let shown: Vec<String> = bytes[..end].iter().map(|b| format!("{b:02X}")).collect();
    shown.join(" ")
}

/// Text lines about host index, backlight and Fn inversion (raw bytes).
fn keyboard_lines(k: &feder_hidpp::probe::KeyboardReport) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(r) = &k.change_host {
        lines.push(format!("Change host (0x1814 fn 0): {}", hex(r)));
    }
    if let Some(r) = &k.hosts_info {
        lines.push(format!("Hosts info (0x1815 fn 0): {}", hex(r)));
    }
    if let Some(r) = &k.backlight {
        lines.push(format!("Backlight (0x1982 fn 0): {}", hex(r)));
        if let Ok(c) = feder_hidpp::keyboard::BacklightConfig::parse(r) {
            let mode = match c.mode() {
                feder_hidpp::keyboard::MODE_AUTOMATIC => "automatic".to_owned(),
                feder_hidpp::keyboard::MODE_FIXED => "fixed level".to_owned(),
                m => format!("mode {m}"),
            };
            let [away, near, powered] = c.durations.map(|d| u32::from(d) * 5);
            lines.push(format!(
                "Backlight: {}, {mode}, level {}, off after {away} s (hands away) / {near} s (hands near) / {powered} s (USB power)",
                if c.enabled { "on" } else { "off" },
                c.level
            ));
        }
    }
    if let Some(r) = &k.backlight_levels {
        lines.push(format!("Backlight (0x1982 fn 2): {}", hex(r)));
    }
    for (host, r) in &k.fn_inversion {
        let state = match r.get(1) {
            Some(1) => " = special functions first",
            Some(0) => " = standard F1-F12 first",
            _ => "",
        };
        lines.push(format!(
            "Fn inversion (0x40A3 fn 0, host {host}): {}{state}",
            hex(r)
        ));
    }
    lines
}

fn crc_text(sector: &[u8]) -> &'static str {
    if feder_hidpp::onboard::crc_ok(sector) {
        "CRC ok"
    } else {
        "CRC invalid"
    }
}

/// Text lines about the onboard-profile memory.
fn onboard_lines(o: &feder_hidpp::probe::OnboardReport) -> Vec<String> {
    let i = &o.info;
    let mut lines = vec![format!(
        "Onboard profiles: format {}, {} profiles + {} ROM, {} sectors of {} bytes",
        i.format, i.profiles, i.rom_profiles, i.sectors, i.sector_size
    )];
    let entries: Vec<String> = o
        .directory
        .as_chunks::<4>()
        .0
        .iter()
        .take_while(|e| e[0..2] != [0xFF, 0xFF])
        .map(|e| format!("{:02X}{:02X}:{:02X}{:02X}", e[0], e[1], e[2], e[3]))
        .collect();
    lines.push(format!(
        "Profile directory: {} ({})",
        if entries.is_empty() {
            "empty".to_owned()
        } else {
            entries.join(" ")
        },
        crc_text(&o.directory)
    ));
    let kind = if i.is_user_profile(o.active) {
        "user profile"
    } else if o.active >= feder_hidpp::onboard::ROM_FIRST {
        "ROM profile"
    } else {
        "unknown"
    };
    lines.push(format!(
        "Active profile: sector {:#06X} ({kind}, {})",
        o.active,
        crc_text(&o.profile)
    ));
    match &o.values {
        Ok(v) => {
            let stages: Vec<String> = v.dpi_stages.iter().map(u16::to_string).collect();
            lines.push(format!(
                "Profile values: DPI stages {} (default stage {}), {} Hz",
                stages.join(", "),
                v.default_stage + 1,
                v.rate_hz
            ));
        }
        Err(e) => lines.push(format!("Profile values: not decoded ({e})")),
    }
    lines
}

/// Text lines describing what the Razer probe found.
fn razer_lines(r: &feder_razer::probe::RazerReport) -> Vec<String> {
    let mut lines = Vec::new();
    match r.txid {
        Some(t) => lines.push(format!("Transaction ID: 0x{t:02X}")),
        None => lines.push("No answer to any transaction ID".into()),
    }
    if let Some((major, minor)) = r.firmware {
        lines.push(format!("Firmware: {major}.{minor}"));
    }
    if let Some(mode) = r.device_mode {
        let name = match mode {
            0x00 => "normal",
            0x03 => "driver",
            _ => "other",
        };
        lines.push(format!("Device mode: {name} (0x{mode:02X})"));
    }
    if let (Some(b), Some(raw)) = (&r.battery, r.battery_raw) {
        lines.push(format!("Battery: {} (raw {raw})", battery_text(b)));
    }
    if let Some(c) = r.charging {
        lines.push(format!("Charging: {}", if c { "yes" } else { "no" }));
    }
    if let Some((x, y)) = r.dpi {
        lines.push(format!("DPI: {x} x {y}"));
    }
    if let Some((active, stages)) = &r.dpi_stages {
        let list: Vec<String> = stages
            .iter()
            .map(|(x, y)| {
                if x == y {
                    x.to_string()
                } else {
                    format!("{x}x{y}")
                }
            })
            .collect();
        lines.push(format!(
            "DPI stages: {} (active: {active})",
            list.join(", ")
        ));
    }
    if let Some(hz) = r.polling_hz {
        lines.push(format!("Polling rate: {hz} Hz"));
    }
    if let Some(s) = r.idle_seconds {
        lines.push(format!("Sleep after: {s} s"));
    }
    if let Some(raw) = r.low_battery_raw {
        // Known settable range 0x0C..=0x3F (about 5-25 %); 0xFF seen as "not set".
        let meaning = if (0x0C..=0x3F).contains(&raw) {
            format!(" (~{} %)", feder_razer::battery_percent(raw))
        } else {
            " (not set)".to_owned()
        };
        lines.push(format!("Low-battery threshold: raw {raw}{meaning}"));
    }
    for led in &r.leds {
        let state = match (led.txid, led.brightness) {
            (Some(t), Some(b)) => format!("brightness {b}/255 (txid 0x{t:02X})"),
            _ => "no answer".to_owned(),
        };
        let effect = match &led.effect {
            Ok(bytes) => feder_core::guard::hex(bytes),
            Err(e) => e.clone(),
        };
        lines.push(format!(
            "LED 0x{:02X} {}: {state}; effect: {effect}",
            led.id, led.name
        ));
    }
    match &r.buttons {
        Some(Ok(b)) => {
            lines.push(format!("Buttons ({}):", b.ids.len()));
            for (id, f) in b.ids.iter().zip(&b.functions) {
                let hex7 = |x: &[u8; 7]| feder_core::guard::hex(x);
                let mirror = if f[0] == f[1] {
                    ""
                } else {
                    "  (bank 0 differs)"
                };
                lines.push(format!(
                    "  0x{id:02X}: normal {} | HyperShift {}{mirror}",
                    hex7(&f[1][0]),
                    hex7(&f[1][1])
                ));
            }
        }
        Some(Err(e)) => lines.push(format!("Buttons: {e}")),
        None => {}
    }
    if !r.unsupported.is_empty() {
        lines.push(format!("Not supported: {}", r.unsupported.join(", ")));
    }
    lines
}

/// Plain-text summary of a Razer device.
pub fn razer_summary(info: &HidInfo, r: &feder_razer::probe::RazerReport) -> String {
    let mut s = interface_line(info);
    s.push('\n');
    for line in razer_lines(r) {
        let _ = writeln!(s, "  {line}");
    }
    for e in &r.errors {
        let _ = writeln!(s, "  ! {e}");
    }
    s
}

/// Markdown section of a Razer device.
pub fn razer_markdown(
    info: &HidInfo,
    r: &feder_razer::probe::RazerReport,
    capture: &Capture,
) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "### `{}`\n", info.describe());
    if let Some(p) = &info.product {
        let _ = writeln!(s, "- Product string: {p}");
    }
    if let Some(name) = r.db_id.and_then(db::by_id).map(|d| d.name) {
        let _ = writeln!(s, "- In Feder's database: {name}");
    }
    for line in razer_lines(r) {
        let _ = writeln!(s, "- {line}");
    }
    for e in &r.errors {
        let _ = writeln!(s, "- Error: {e}");
    }
    s.push_str("\n<details><summary>Capture (read-only)</summary>\n\n```text\n");
    s.push_str(&capture.to_text());
    s.push_str("```\n\n</details>\n\n");
    s
}

/// Device type of HID++ feature 0x0005.
fn device_kind(kind: u8) -> &'static str {
    match kind {
        0 => "keyboard",
        1 => "remote control",
        2 => "numpad",
        3 => "mouse",
        4 => "touchpad",
        5 => "trackball",
        6 => "presenter",
        7 => "receiver",
        8 => "headset",
        _ => "other",
    }
}

/// Markdown section for one interface.
pub fn markdown(info: &HidInfo, result: &ProbeResult, capture: &Capture) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "### `{}`\n", info.describe());
    if let Some(p) = &info.product {
        let _ = writeln!(s, "- Product string: {p}");
    }
    if let Some(name) = database_name(info) {
        let _ = writeln!(s, "- In Feder's database: {name}");
    }
    if let Some(r) = &result.receiver {
        let _ = writeln!(s, "- Receiver type: {:?}", r.kind);
        s.push_str("\n| Slot | WPID | Kind | Device | In database |\n|---|---|---|---|---|\n");
        for p in &r.pairings {
            let d = result.devices.iter().find(|d| d.index == p.slot);
            let _ = writeln!(
                s,
                "| {} | {:04X} | {} | {} | {} |",
                p.slot,
                p.wpid,
                kind_name(p.kind),
                d.map(device_title).unwrap_or_default(),
                if d.and_then(|d| d.db_id).is_some() {
                    "yes"
                } else {
                    "no"
                }
            );
        }
    }
    for d in &result.devices {
        let _ = writeln!(s, "\n#### {} (index 0x{:02X})\n", device_title(d), d.index);
        let _ = writeln!(s, "- Status: {}", ping_text(d.ping));
        if let Some(name) = &d.name {
            let _ = writeln!(s, "- Name reported by the device: {name}");
        }
        if let Some(b) = &d.battery {
            let _ = writeln!(s, "- Battery: {}", battery_text(b));
        }
        for line in settings_lines(d) {
            let _ = writeln!(s, "- {line}");
        }
        for e in &d.errors {
            let _ = writeln!(s, "- Error: {e}");
        }
        if !d.features.is_empty() {
            s.push_str("\n| Index | Feature | Name | Version |\n|---|---|---|---|\n");
            for f in &d.features {
                let _ = writeln!(
                    s,
                    "| {} | 0x{:04X} | {} | {} |",
                    f.index,
                    f.id,
                    feature_label(f.id, f.flags),
                    f.version
                );
            }
        }
    }
    s.push_str(
        "\n<details><summary>Capture (read-only, unique IDs removed)</summary>\n\n```text\n",
    );
    s.push_str(&capture.to_text());
    s.push_str("```\n\n</details>\n\n");
    s
}

/// Complete report with a short system header.
pub fn document(body: &str) -> String {
    let windows = feder_win::registry::windows_version().unwrap_or_else(|| "Windows ?".into());
    format!(
        "## Feder device report\n\n- Feder: {}\n- System: {windows}\n\n{body}",
        env!("CARGO_PKG_VERSION")
    )
}

fn via_lines(r: &feder_via::probe::ViaReport) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(p) = r.protocol {
        lines.push(format!("VIA protocol version: {p}"));
    }
    if let Some(v) = r.firmware {
        lines.push(format!("Firmware version: {v:#010X}"));
    }
    if let Some(v) = r.keycodes_version {
        lines.push(format!("Keycodes version: {}", hex(&v)));
    }
    if let Some(v) = r.layout_options {
        lines.push(format!("Layout options: {v:#010X}"));
    }
    if let Some(n) = r.layers {
        lines.push(format!("Layers: {n}"));
    }
    if let (Some(n), Some(size)) = (r.macro_count, r.macro_buffer) {
        lines.push(format!("Macros: {n} (buffer {size} bytes, not read)"));
    }
    if let Some(rgb) = r.rgb {
        lines.push(format!(
            "RGB matrix: brightness {}, effect {}, speed {}, hue {}, saturation {}",
            rgb.brightness, rgb.effect, rgb.speed, rgb.hue, rgb.saturation
        ));
    }
    if !r.unsupported.is_empty() {
        lines.push(format!("Not supported: {}", r.unsupported.join(", ")));
    }
    lines
}

/// The keymap as hex keycodes, one line per matrix row.
fn via_keymap(r: &feder_via::probe::ViaReport) -> String {
    let mut s = String::new();
    let Some((rows, cols)) = r.matrix else {
        return s;
    };
    for layer in 0..r.layers.unwrap_or(0) {
        let _ = writeln!(s, "Layer {layer}:");
        for row in 0..rows {
            let codes: Vec<String> = (0..cols)
                .filter_map(|col| r.keycode(layer, row, col))
                .map(|k| format!("{k:04X}"))
                .collect();
            let _ = writeln!(s, "  {}", codes.join(" "));
        }
    }
    s
}

/// Plain-text summary of a VIA keyboard.
pub fn via_summary(info: &HidInfo, r: &feder_via::probe::ViaReport) -> String {
    let mut s = interface_line(info);
    s.push('\n');
    for line in via_lines(r) {
        let _ = writeln!(s, "  {line}");
    }
    for e in &r.errors {
        let _ = writeln!(s, "  ! {e}");
    }
    for line in via_keymap(r).lines() {
        let _ = writeln!(s, "  {line}");
    }
    s
}

/// Markdown section of a VIA keyboard.
pub fn via_markdown(info: &HidInfo, r: &feder_via::probe::ViaReport, capture: &Capture) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "### `{}`\n", info.describe());
    if let Some(p) = &info.product {
        let _ = writeln!(s, "- Product string: {p}");
    }
    if let Some(def) = feder_via::device_def(info) {
        let _ = writeln!(s, "- In Feder's database: {}", def.name);
    }
    for line in via_lines(r) {
        let _ = writeln!(s, "- {line}");
    }
    for e in &r.errors {
        let _ = writeln!(s, "- Error: {e}");
    }
    let keymap = via_keymap(r);
    if !keymap.is_empty() {
        let _ = write!(s, "\n```text\n{keymap}```\n");
    }
    s.push_str("\n<details><summary>Capture (read-only)</summary>\n\n```text\n");
    s.push_str(&capture.to_text());
    s.push_str("```\n\n</details>\n\n");
    s
}
