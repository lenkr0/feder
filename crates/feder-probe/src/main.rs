//! `feder-probe`: diagnostics for Feder.
//!
//! Lists HID devices, records read-only captures and creates device reports
//! for GitHub issues. It only ever sends requests that the protocol's
//! read-only policy classifies as reads, and it removes serial numbers from
//! everything it writes.

mod report;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::SystemTime;

use feder_core::capture::{Capture, Replay};
use feder_core::db;
use feder_core::guard::ReadOnly;
use feder_core::logging::utc_timestamp;
use feder_core::transport::HidTransport;
use feder_hidpp::probe::{self, ProbeResult};
use feder_hidpp::{HidppPolicy, SWID_PROBE, Session};
use feder_win::hid::{self, HidDevice, OpenMode};
use feder_win::watch::{HidChange, HidWatcher};

const HELP: &str = "\
feder-probe - diagnostics for Feder (read-only)

USAGE:
    feder-probe list                     List HID interfaces
    feder-probe bluetooth                List paired Bluetooth devices as Feder sees them
    feder-probe capture [DEVICE] [-o F]  Record a read-only capture (.fcap)
    feder-probe report [DEVICE] [-o F]   Capture plus a Markdown report for GitHub issues
    feder-probe replay FILE              Run the probe against a capture (no hardware)
    feder-probe listen [SECONDS]         Show HID++ notifications without sending anything
    feder-probe redact FILE              Remove unique IDs from an existing capture
    feder-probe watch                    Show devices being plugged in or removed

DEVICE is VID:PID or VID:PID:INTERFACE, e.g. 046D:C547 or 046D:C547:2.
Without DEVICE, all Logitech HID++, Razer and VIA interfaces are used.

Only reading requests are sent. Serial numbers are never queried and unique
IDs are removed from captures and reports.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("list") => list(),
        Some("bluetooth" | "bt") => bluetooth(),
        Some("capture") => capture(&args[1..], false),
        Some("report") => capture(&args[1..], true),
        Some("replay") => replay(&args[1..]),
        Some("listen") => listen(&args[1..]),
        Some("redact") => redact(&args[1..]),
        Some("watch") => watch(),
        Some("-h" | "--help" | "help") | None => {
            println!("{HELP}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{HELP}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn list() -> Result<(), String> {
    let devices = hid::enumerate().map_err(|e| e.to_string())?;
    println!("HID interfaces (serial numbers and device paths are not shown):\n");
    for d in &devices {
        println!("{}", report::interface_line(&d.info));
        for c in &d.info.collections {
            println!(
                "    {:04X}:{:04X}  input {:>3}  output {:>3}  feature {:>3}",
                c.usage_page, c.usage, c.input_len, c.output_len, c.feature_len
            );
        }
    }
    println!("\n{} interfaces", devices.len());
    Ok(())
}

fn bluetooth() -> Result<(), String> {
    let devices = feder_win::bt::enumerate().map_err(|e| e.to_string())?;
    println!(
        "Paired Bluetooth devices (addresses are not shown):
"
    );
    for d in &devices {
        let battery = d
            .battery
            .map_or_else(|| "-".to_owned(), |b| format!("{b} %"));
        let updated = d
            .battery_updated
            .map(|t| format!(" (updated {})", utc_timestamp(t)))
            .unwrap_or_default();
        let db = db::find_bluetooth_name(&d.name)
            .map(|def| format!("  database: {}", def.name))
            .unwrap_or_default();
        println!(
            "{:<32} {:<9} {:<12} battery {battery}{updated}{db}",
            d.name,
            if d.low_energy { "LE" } else { "Classic" },
            if d.connected {
                "connected"
            } else {
                "not connected"
            },
        );
    }
    println!(
        "
{} devices",
        devices.len()
    );
    Ok(())
}

/// Parses `VID:PID[:INTERFACE]`.
fn parse_selector(s: &str) -> Result<(u16, u16, Option<u8>), String> {
    let parts: Vec<&str> = s.split(':').collect();
    let hex = |p: &str| u16::from_str_radix(p, 16).map_err(|_| format!("`{s}` is not VID:PID"));
    match parts[..] {
        [v, p] => Ok((hex(v)?, hex(p)?, None)),
        [v, p, i] => Ok((
            hex(v)?,
            hex(p)?,
            Some(
                i.parse()
                    .map_err(|_| format!("`{i}` is not an interface number"))?,
            ),
        )),
        _ => Err(format!("`{s}` is not VID:PID or VID:PID:INTERFACE")),
    }
}

struct Options {
    selector: Option<(u16, u16, Option<u8>)>,
    output: Option<PathBuf>,
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        selector: None,
        output: None,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-o" | "--output" => {
                let path = it.next().ok_or("-o needs a file name")?;
                options.output = Some(PathBuf::from(path));
            }
            s => options.selector = Some(parse_selector(s)?),
        }
    }
    Ok(options)
}

fn selected(options: &Options) -> Result<Vec<HidDevice>, String> {
    let devices = hid::enumerate().map_err(|e| e.to_string())?;
    let chosen: Vec<HidDevice> = devices
        .into_iter()
        .filter(|d| match options.selector {
            Some((vid, pid, iface)) => {
                d.info.vid == vid
                    && d.info.pid == pid
                    && iface.is_none_or(|i| d.info.interface == Some(i))
            }
            None => {
                feder_hidpp::is_hidpp(&d.info)
                    || feder_razer::is_razer(&d.info)
                    || feder_via::is_via(&d.info)
            }
        })
        .collect();
    if chosen.is_empty() {
        return Err("no matching device found (see `feder-probe list`)".into());
    }
    Ok(chosen)
}

fn capture(args: &[String], with_report: bool) -> Result<(), String> {
    let options = parse_options(args)?;
    let devices = selected(&options)?;
    let stamp = utc_timestamp(SystemTime::now());
    let mut markdown = String::new();

    for (n, device) in devices.iter().enumerate() {
        if feder_razer::is_razer(&device.info) {
            let transport = device
                .open(OpenMode::FeatureOnly, feder_razer::is_control_collection)
                .map_err(|e| e.to_string())?;
            let guarded = ReadOnly::new(transport, Box::new(feder_razer::RazerPolicy));
            let (result, recorder) =
                feder_razer::probe::run(feder_core::capture::Recorder::new(guarded), None);
            let (_, mut capture) = recorder.finish();
            capture.set_header("tool", concat!("feder-probe ", env!("CARGO_PKG_VERSION")));
            capture.set_header("recorded", &stamp);
            if let Some(def) = result.db_id.and_then(db::by_id) {
                capture.set_header("devices", def.name);
            }
            let path = output_path(&options, &device.info, &stamp, n, devices.len());
            std::fs::write(&path, capture.to_text())
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            println!("{}", report::razer_summary(&device.info, &result));
            println!("Capture written to {}\n", path.display());
            if with_report {
                markdown.push_str(&report::razer_markdown(&device.info, &result, &capture));
            }
            continue;
        }
        if feder_via::is_via(&device.info) {
            let transport = device
                .open(OpenMode::ReadWrite, feder_via::is_via_collection)
                .map_err(|e| e.to_string())?;
            let guarded = ReadOnly::new(transport, Box::new(feder_via::ViaPolicy));
            let mut via = feder_via::Via::new(feder_core::capture::Recorder::new(guarded));
            let result = feder_via::probe::run(&mut via, feder_via::matrix(&device.info));
            let (_, mut capture) = via.into_inner().finish();
            capture.set_header("tool", concat!("feder-probe ", env!("CARGO_PKG_VERSION")));
            capture.set_header("recorded", &stamp);
            if let Some(def) = feder_via::device_def(&device.info) {
                capture.set_header("devices", def.name);
            }
            let path = output_path(&options, &device.info, &stamp, n, devices.len());
            std::fs::write(&path, capture.to_text())
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            println!("{}", report::via_summary(&device.info, &result));
            println!("Capture written to {}\n", path.display());
            if with_report {
                markdown.push_str(&report::via_markdown(&device.info, &result, &capture));
            }
            continue;
        }
        if !feder_hidpp::is_hidpp(&device.info) {
            // Other interfaces of the same device (mouse, keyboard collections).
            continue;
        }
        let transport = device
            .open(OpenMode::ReadWrite, feder_hidpp::is_hidpp_collection)
            .map_err(|e| e.to_string())?;
        let guarded = ReadOnly::new(transport, Box::new(HidppPolicy::new(SWID_PROBE)));
        let recorder = feder_core::capture::Recorder::new(guarded);
        let mut session = Session::new(recorder, SWID_PROBE);
        let result = probe::run(&mut session);
        let (_, mut capture) = session.into_inner().finish();
        feder_hidpp::redact_capture(&mut capture);
        capture.set_header("tool", concat!("feder-probe ", env!("CARGO_PKG_VERSION")));
        capture.set_header("recorded", &stamp);
        describe_in_header(&mut capture, &result);

        let path = output_path(&options, &device.info, &stamp, n, devices.len());
        std::fs::write(&path, capture.to_text())
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;

        println!("{}", report::summary(&device.info, &result));
        println!("Capture written to {}\n", path.display());
        if with_report {
            markdown.push_str(&report::markdown(&device.info, &result, &capture));
        }
    }

    if with_report {
        let path = options
            .output
            .as_ref()
            .map(|p| p.with_extension("md"))
            .unwrap_or_else(|| PathBuf::from(format!("feder-report-{}.md", file_stamp(&stamp))));
        let text = report::document(&markdown);
        std::fs::write(&path, &text)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        println!(
            "Report written to {} - paste it into a GitHub issue.",
            path.display()
        );
    }
    Ok(())
}

fn describe_in_header(capture: &mut Capture, result: &ProbeResult) {
    if let Some(r) = &result.receiver
        && let Some(name) = r.name
    {
        capture.set_header("receiver", name);
    }
    let names: Vec<String> = result
        .devices
        .iter()
        .map(|d| {
            let name = d
                .db_id
                .and_then(db::by_id)
                .map(|def| def.name.to_owned())
                .or_else(|| d.name.clone())
                .unwrap_or_else(|| "unknown".into());
            format!("{}@{:02X}", name, d.index)
        })
        .collect();
    if !names.is_empty() {
        capture.set_header("devices", names.join(", "));
    }
}

fn output_path(
    options: &Options,
    info: &feder_core::transport::HidInfo,
    stamp: &str,
    n: usize,
    total: usize,
) -> PathBuf {
    match &options.output {
        Some(p) if total == 1 => p.with_extension("fcap"),
        Some(p) => {
            let stem = p.file_stem().unwrap_or_default().to_string_lossy();
            p.with_file_name(format!("{stem}-{n}.fcap"))
        }
        None => PathBuf::from(format!(
            "{:04x}-{:04x}{}-{}.fcap",
            info.vid,
            info.pid,
            info.interface
                .map(|i| format!("-mi{i:02}"))
                .unwrap_or_default(),
            file_stamp(stamp)
        )),
    }
}

fn file_stamp(stamp: &str) -> String {
    stamp
        .replace(['-', ':'], "")
        .replace('T', "-")
        .trim_end_matches('Z')
        .to_owned()
}

fn replay(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("replay needs a capture file")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let capture = Capture::parse(&text).map_err(|e| e.to_string())?;
    let replay = Replay::new(&capture).map_err(|e| e.to_string())?;
    let info = replay.info().clone();
    if feder_via::is_via(&info) {
        let mut via = feder_via::Via::new(replay);
        let result = feder_via::probe::run(&mut via, feder_via::matrix(&info));
        println!("{}", report::via_summary(&info, &result));
        println!(
            "Replay finished, {} recorded events left unused.",
            via.into_inner().remaining()
        );
        return Ok(());
    }
    if info.vid == 0x1532 {
        // Captures from before 2026-11-27 hold no lighting reads.
        let lighting = capture.to_text().contains(" 0F 84 ");
        let (result, replay) =
            feder_razer::probe::run_with(replay, Some(std::time::Duration::ZERO), lighting);
        println!("{}", report::razer_summary(&info, &result));
        println!(
            "Replay finished, {} recorded events left unused.",
            replay.remaining()
        );
        return Ok(());
    }
    let mut session = Session::new(replay, SWID_PROBE);
    let result = probe::run(&mut session);
    println!("{}", report::summary(&info, &result));
    let left = session.into_inner().remaining();
    println!("Replay finished, {left} recorded events left unused.");
    Ok(())
}

/// Listens on all HID++ interfaces and prints notifications. Feature tables
/// are read first (read-only) so that events can be named.
fn listen(args: &[String]) -> Result<(), String> {
    let seconds: u64 = args
        .first()
        .map_or(Ok(60), |s| s.parse())
        .map_err(|_| "SECONDS must be a number")?;
    let devices: Vec<HidDevice> = hid::enumerate()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|d| feder_hidpp::is_hidpp(&d.info))
        .collect();
    if devices.is_empty() {
        return Err("no HID++ interface found".into());
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    let mut threads = Vec::new();
    for device in devices {
        let label = format!("{:04X}:{:04X}", device.info.vid, device.info.pid);
        threads.push(std::thread::spawn(move || {
            let transport = match device.open(OpenMode::ReadWrite, feder_hidpp::is_hidpp_collection)
            {
                Ok(t) => t,
                Err(e) => return eprintln!("{label}: {e}"),
            };
            let guarded = ReadOnly::new(transport, Box::new(HidppPolicy::new(SWID_PROBE)));
            let mut session = Session::new(guarded, SWID_PROBE);
            let result = probe::run_with(
                &mut session,
                probe::Options {
                    settings: false,
                    onboard: false,
                    keyboard: false,
                },
            );
            let tables: Vec<(u8, Vec<feder_hidpp::FeatureEntry>)> = result
                .devices
                .iter()
                .map(|d| (d.index, d.features.clone()))
                .collect();
            println!("{label}: listening ({} devices known)", tables.len());
            let mut buf = [0u8; 64];
            loop {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    break;
                }
                match session.transport().read_input(&mut buf, left) {
                    Ok(Some(n)) => println!(
                        "{}  {label}  {}  {}",
                        utc_timestamp(SystemTime::now()),
                        feder_core::guard::hex(&buf[..n]),
                        report::describe_event(&buf[..n], &tables)
                    ),
                    Ok(None) => {}
                    Err(e) => {
                        println!("{label}: {e}");
                        break;
                    }
                }
            }
        }));
    }
    for t in threads {
        let _ = t.join();
    }
    Ok(())
}

fn redact(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("redact needs a capture file")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let mut capture = Capture::parse(&text).map_err(|e| e.to_string())?;
    feder_hidpp::redact_capture(&mut capture);
    std::fs::write(path, capture.to_text()).map_err(|e| format!("cannot write {path}: {e}"))?;
    println!("{path}: unique IDs removed.");
    Ok(())
}

fn watch() -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    let _watcher = HidWatcher::new(move |change| {
        let _ = tx.send(change);
    })
    .map_err(|e| e.to_string())?;
    println!("Watching HID devices. Plug something in or out; Ctrl+C stops.\n");
    for change in rx {
        let what = match change {
            HidChange::Arrived => "arrived",
            HidChange::Removed => "removed",
        };
        println!("{}  HID interface {what}", utc_timestamp(SystemTime::now()));
    }
    Ok(())
}
