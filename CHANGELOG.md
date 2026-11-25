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
