//! Validates the device database (`devices/*.toml`) and generates static
//! Rust tables from it. Any error fails the build with a clear message.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

use serde::Deserialize;

const KINDS: &[(&str, &str)] = &[
    ("mouse", "Mouse"),
    ("keyboard", "Keyboard"),
    ("headset", "Headset"),
    ("other", "Other"),
];
const FAMILIES: &[(&str, &str)] = &[
    ("hidpp20", "HidPp"),
    ("razer", "Razer"),
    ("via", "Via"),
    ("bluetooth", "Bluetooth"),
];
const STATUSES: &[(&str, &str)] = &[("verified", "Verified"), ("research", "Research")];
const RECEIVER_KINDS: &[(&str, &str)] = &[
    ("lightspeed", "Lightspeed"),
    ("bolt", "Bolt"),
    ("unifying", "Unifying"),
];
// Must match `CapabilityKind` in src/capability.rs; a mismatch fails compilation.
const CAPABILITIES: &[&str] = &[
    "battery",
    "dpi",
    "polling_rate",
    "lighting",
    "button_remap",
    "onboard_profiles",
    "keymap",
    "backlight",
    "fn_lock",
    "noise_control",
    "equalizer",
    "gestures",
];
const MAX_SHORT_NAME: usize = 24;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DbFile {
    #[serde(default)]
    receiver: Vec<RawReceiver>,
    #[serde(default)]
    device: Vec<RawDevice>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReceiver {
    usb: String,
    name: String,
    kind: String,
    slots: u8,
    status: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDevice {
    id: String,
    name: String,
    short_name: Option<String>,
    vendor: String,
    kind: String,
    family: String,
    status: String,
    #[serde(rename = "match")]
    matches: Vec<RawMatch>,
    #[serde(default)]
    expect: Vec<String>,
    #[serde(default)]
    quirks: Vec<String>,
    /// Free text for humans; not part of the generated tables.
    #[serde(default)]
    #[allow(dead_code)]
    notes: Option<String>,
    /// Razer protocol parameters.
    razer: Option<RawRazer>,
    /// VIA keyboard parameters.
    via: Option<RawVia>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRazer {
    txid: u8,
    delay_ms: u8,
    max_dpi: u32,
    #[serde(default)]
    leds: Vec<RawLed>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVia {
    rows: u8,
    cols: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLed {
    id: u8,
    name: String,
    /// `false` for single-colour LEDs.
    rgb: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMatch {
    usb: Option<String>,
    interface: Option<u8>,
    usage_page: Option<u16>,
    product: Option<String>,
    wpid: Option<u16>,
    bt: Option<String>,
    bt_name: Option<String>,
}

fn main() {
    let dir =
        Path::new(&env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR")).join("devices");
    println!("cargo:rerun-if-changed={}", dir.display());

    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();

    let mut errors = Vec::new();
    let mut devices = Vec::new();
    let mut receivers = Vec::new();
    for path in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{name}: {e}"));
        match toml::from_str::<DbFile>(&text) {
            Ok(db) => {
                devices.extend(db.device.into_iter().map(|d| (name.clone(), d)));
                receivers.extend(db.receiver.into_iter().map(|r| (name.clone(), r)));
            }
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }

    let code = generate(&devices, &receivers, &mut errors);
    if !errors.is_empty() {
        panic!("device database is invalid:\n  {}", errors.join("\n  "));
    }
    let out = Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("devices.rs");
    fs::write(&out, code).unwrap_or_else(|e| panic!("cannot write {}: {e}", out.display()));
}

fn generate(
    devices: &[(String, RawDevice)],
    receivers: &[(String, RawReceiver)],
    errors: &mut Vec<String>,
) -> String {
    let mut code = String::new();
    let mut ids = HashSet::new();
    let mut match_keys = HashSet::new();

    code.push_str("pub static DEVICES: &[DeviceDef] = &[\n");
    for (file, d) in devices {
        let ctx = format!("{file}: device `{}`", d.id);
        if d.id.is_empty()
            || !d
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            errors.push(format!(
                "{ctx}: id must be lowercase letters, digits and `-`"
            ));
        }
        if !ids.insert(d.id.clone()) {
            errors.push(format!("{ctx}: duplicate id"));
        }
        if d.name.trim().is_empty() || d.vendor.trim().is_empty() {
            errors.push(format!("{ctx}: name and vendor must not be empty"));
        }
        let short = d.short_name.clone().unwrap_or_else(|| d.name.clone());
        if short.chars().count() > MAX_SHORT_NAME {
            errors.push(format!(
                "{ctx}: short_name longer than {MAX_SHORT_NAME} characters"
            ));
        }
        let kind = lookup(KINDS, &d.kind, "kind", &ctx, errors);
        let family = lookup(FAMILIES, &d.family, "family", &ctx, errors);
        let status = lookup(STATUSES, &d.status, "status", &ctx, errors);
        if d.matches.is_empty() {
            errors.push(format!("{ctx}: needs at least one `match`"));
        }

        let mut matches = Vec::new();
        for m in &d.matches {
            match match_code(m) {
                Ok((key, rust)) => {
                    if !match_keys.insert(key.clone()) {
                        errors.push(format!("{ctx}: match {key} is used by another device"));
                    }
                    matches.push(rust);
                }
                Err(e) => errors.push(format!("{ctx}: {e}")),
            }
        }

        let mut expect = Vec::new();
        let mut seen = HashSet::new();
        for cap in &d.expect {
            if !CAPABILITIES.contains(&cap.as_str()) {
                errors.push(format!("{ctx}: unknown capability `{cap}`"));
            } else if !seen.insert(cap) {
                errors.push(format!("{ctx}: capability `{cap}` listed twice"));
            } else {
                expect.push(format!("CapabilityKind::{}", camel(cap)));
            }
        }

        let quirks: Vec<String> = d.quirks.iter().map(|q| format!("{q:?}")).collect();
        if d.razer.is_some() != (d.family == "razer") {
            errors.push(format!(
                "{ctx}: `razer` parameters are required for and only allowed on family razer"
            ));
        }
        let razer = d.razer.as_ref().map_or_else(
            || "None".to_owned(),
            |r| {
                let leds: Vec<String> = r
                    .leds
                    .iter()
                    .map(|l| {
                        format!(
                            "Led {{ id: {:#04X}, name: {:?}, rgb: {} }}",
                            l.id, l.name, l.rgb
                        )
                    })
                    .collect();
                format!(
                    "Some(RazerParams {{ txid: {:#04X}, delay_ms: {}, max_dpi: {}, leds: &[{}] }})",
                    r.txid,
                    r.delay_ms,
                    r.max_dpi,
                    leds.join(", ")
                )
            },
        );
        if let Some(v) = &d.via {
            if d.family != "via" {
                errors.push(format!(
                    "{ctx}: `via` parameters are only allowed on family via"
                ));
            }
            if v.rows == 0 || v.cols == 0 {
                errors.push(format!("{ctx}: the key matrix needs rows and columns"));
            }
        }
        let via = d.via.as_ref().map_or_else(
            || "None".to_owned(),
            |v| format!("Some(ViaParams {{ rows: {}, cols: {} }})", v.rows, v.cols),
        );
        let _ = writeln!(
            code,
            "    DeviceDef {{ id: {:?}, name: {:?}, short_name: {:?}, vendor: {:?}, \
             kind: DeviceKind::{kind}, family: Family::{family}, status: Status::{status}, \
             matches: &[{}], expect: &[{}], quirks: &[{}], razer: {razer}, via: {via} }},",
            d.id,
            d.name,
            short,
            d.vendor,
            matches.join(", "),
            expect.join(", "),
            quirks.join(", "),
        );
    }
    code.push_str("];\n\n");

    let mut receiver_keys = HashSet::new();
    code.push_str("pub static RECEIVERS: &[ReceiverDef] = &[\n");
    for (file, r) in receivers {
        let ctx = format!("{file}: receiver `{}`", r.usb);
        let kind = lookup(RECEIVER_KINDS, &r.kind, "kind", &ctx, errors);
        let status = lookup(STATUSES, &r.status, "status", &ctx, errors);
        match parse_vid_pid(&r.usb) {
            Ok((vid, pid)) => {
                if !receiver_keys.insert((vid, pid)) {
                    errors.push(format!("{ctx}: duplicate receiver"));
                }
                if r.slots == 0 || r.slots > 6 {
                    errors.push(format!("{ctx}: slots must be 1..=6"));
                }
                let _ = writeln!(
                    code,
                    "    ReceiverDef {{ vid: {vid:#06X}, pid: {pid:#06X}, name: {:?}, \
                     kind: ReceiverKind::{kind}, slots: {}, status: Status::{status} }},",
                    r.name, r.slots,
                );
            }
            Err(e) => errors.push(format!("{ctx}: {e}")),
        }
    }
    code.push_str("];\n");
    code
}

/// Returns a uniqueness key and the Rust expression for one match rule.
fn match_code(m: &RawMatch) -> Result<(String, String), String> {
    let set = [
        m.usb.is_some(),
        m.wpid.is_some(),
        m.bt.is_some(),
        m.bt_name.is_some(),
    ];
    if set.iter().filter(|&&s| s).count() != 1 {
        return Err("each match needs exactly one of usb, wpid, bt, bt_name".into());
    }
    if m.usb.is_none() && (m.interface.is_some() || m.usage_page.is_some() || m.product.is_some()) {
        return Err("interface, usage_page and product only work with `usb`".into());
    }
    if let Some(usb) = &m.usb {
        let (vid, pid) = parse_vid_pid(usb)?;
        let key = format!(
            "usb {vid:04X}:{pid:04X} if={:?} up={:?} product={:?}",
            m.interface, m.usage_page, m.product
        );
        let rust = format!(
            "Match::Usb {{ vid: {vid:#06X}, pid: {pid:#06X}, interface: {:?}, usage_page: {}, product: {:?} }}",
            m.interface,
            m.usage_page
                .map_or_else(|| "None".to_owned(), |u| format!("Some({u:#06X})")),
            m.product,
        );
        return Ok((key, rust));
    }
    if let Some(wpid) = m.wpid {
        return Ok((
            format!("wpid {wpid:04X}"),
            format!("Match::Wireless {{ wpid: {wpid:#06X} }}"),
        ));
    }
    if let Some(bt) = &m.bt {
        let (vid, pid) = parse_vid_pid(bt)?;
        return Ok((
            format!("bt {vid:04X}:{pid:04X}"),
            format!("Match::Bluetooth {{ vid: {vid:#06X}, pid: {pid:#06X} }}"),
        ));
    }
    let name = m.bt_name.as_deref().unwrap_or_default();
    if name.trim().is_empty() {
        return Err("bt_name must not be empty".into());
    }
    Ok((
        format!("bt_name {}", name.to_lowercase()),
        format!("Match::BluetoothName {{ prefix: {name:?} }}"),
    ))
}

fn parse_vid_pid(s: &str) -> Result<(u16, u16), String> {
    let (v, p) = s
        .split_once(':')
        .ok_or_else(|| format!("`{s}` is not VID:PID"))?;
    let parse = |x: &str| {
        if x.len() != 4 {
            return Err(format!("`{s}`: VID and PID need 4 hex digits"));
        }
        u16::from_str_radix(x, 16).map_err(|_| format!("`{s}` is not hexadecimal"))
    };
    Ok((parse(v)?, parse(p)?))
}

fn lookup(
    table: &[(&str, &'static str)],
    value: &str,
    field: &str,
    ctx: &str,
    errors: &mut Vec<String>,
) -> &'static str {
    match table.iter().find(|(k, _)| *k == value) {
        Some((_, rust)) => rust,
        None => {
            let allowed: Vec<&str> = table.iter().map(|(k, _)| *k).collect();
            errors.push(format!(
                "{ctx}: unknown {field} `{value}` (allowed: {})",
                allowed.join(", ")
            ));
            table[0].1
        }
    }
}

fn camel(snake: &str) -> String {
    snake
        .split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect()
}
