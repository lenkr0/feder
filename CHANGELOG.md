# Changelog

All notable changes to Feder are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Workspace with `feder-core`, `feder-win`, `feder-tray` and `feder-config`.
- Device model, capabilities, registry and a mock backend with demo devices.
- Device database as TOML, validated and embedded at build time.
- Tray daemon: one icon per battery-powered device with the level drawn into
  the icon, tooltip with all devices, low-battery warning, menu with
  "Start with Windows", single instance, light/dark taskbar and DPI support.
  `feder-tray.exe --demo` shows simulated devices.
- Design probe of the configuration window (Slint, Fluent style), generated
  from device capabilities. Values are simulated; nothing is written to devices.
- CI on Windows: `cargo fmt`, `cargo clippy -D warnings`, `cargo test`.
- `feder-win`: own HID layer (enumeration grouped per USB interface,
  overlapped I/O for all collections in one thread, feature reports) and
  plug/unplug notifications without polling.
- Capture files (`.fcap`): recorder, replay for tests without hardware, and a
  read-only guard that refuses every request the protocol policy does not
  classify as a read.
- `feder-hidpp`: HID++ sessions (2.0 feature calls, 1.0 receiver registers),
  read-only policy that learns feature indices, receiver pairing, feature
  table, device name and battery (0x1004, 0x1000, 0x1001); redaction of
  serial numbers and unit IDs in captures.
- `feder-probe.exe`: `list`, `capture`, `report` (Markdown for GitHub issues),
  `replay`, `redact`, `watch`.
- First real fixtures: PRO X SUPERLIGHT on LIGHTSPEED receiver C547, awake and
  asleep (`docs/protocols/hidpp.md`).
- Bluetooth headphones in the tray: battery level of the connected headset
  (EarFun Free Pro 3, MOMENTUM 4 and any other hands-free headset), read from
  Windows without talking to the headset. Connecting, disconnecting and
  switching headphones and battery changes update the tray immediately
  through a Windows device query; the battery is re-read every 3 minutes as a
  fallback. Earbuds that report left and right alternately show the lower
  level of the last 2 minutes instead of flickering.
- The tray rescans devices after waking from sleep.
- `feder-probe bluetooth` lists paired Bluetooth devices as Feder sees them.
