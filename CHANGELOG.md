# Changelog

All notable changes to Feder are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.2] - 2026-12-05

### Added

- English and German: Feder speaks English by default; German can be
  chosen in the setup and on the settings page (the window switches at once,
  the tray follows). The setting is `language = "en" | "de"` in
  `settings.toml`; the old value `auto` counts as English.
- Bluetooth headphones appear in the configuration window too (battery
  only, read from Windows; their settings follow in phase 9).

### Changed

- New tray icons in the look of the configuration window: Inter digits,
  a rounded level bar and the window's colours; the feather of the window
  when no device is connected.
- The title bar text and the feather have the same height.

## [0.1.1] - 2026-12-05

### Added

- Feder Setup (`Feder-Setup-<version>.exe`) next to the portable ZIP: installs
  Feder for the current user to `%LOCALAPPDATA%\Programs\Feder` (folder can
  be changed) without admin rights, in the look of the configuration window.
  Feder gets a Start menu entry (opens the configuration window and starts
  the tray if it is not running), an entry under "Installed apps" with an
  uninstaller (settings and backups stay unless you choose otherwise), and
  optionally autostart and a desktop shortcut. Running a newer setup updates
  the installation in place; silent mode (`/S`) for scripts.
- Feder's own app icon (`feder.ico`) for the shortcuts and "Installed apps".

### Changed

- Releases carry only three files: the setup, the portable ZIP and
  `update.txt`. The single exes, `update.sig` and `SHA256SUMS.txt` are gone
  (GitHub shows the SHA-256 of every file).
- Updates load the release's setup and let it replace the files: an
  installed copy is updated fully (including the version under "Installed
  apps"), a portable copy only gets its program files replaced. The setup
  shows the progress and any error and starts Feder again.
- `update.txt` (format 2) describes the setup and carries its signature as
  the last line. Feder 0.1.0 cannot read it: update 0.1.0 once by hand.
- CI installs, updates and removes Feder with the setup on every push.

## [0.1.0] - 2026-12-04

### Changed

- New look for the configuration window in the style of shadcn/ui: neutral
  zinc colours, the Inter typeface, tabs, switches, sliders and cards, in
  light and dark mode.
- The configuration window has its own title bar; Windows still moves the
  window, so snapping to the screen edges keeps working.

### Added

- Settings page in the configuration window: colour scheme (as Windows,
  light or dark), stored in `settings.toml`.
- Updates: the tray looks once a day for a new release (switchable in the
  settings), the tray menu, the title bar and the settings page offer it,
  and a click installs it: Feder loads the exes, checks them against the
  release's signed manifest (ECDSA P-256 with Windows' own cryptography,
  WinHTTP for the download, no new dependency), replaces them in their
  folder and restarts. Works once the releases are public; see
  `docs/updates.md`.

- The configuration window changes real devices: DPI stages, the active
  (or default) stage and the polling rate of the Razer Naga V2 HyperSpeed,
  Naga X and DeathAdder Essential (2021) and of the Logitech PRO X
  SUPERLIGHT and PRO X SUPERLIGHT 2 (their onboard profile in flash).
  Writing is enabled only for the profile formats tested on these mice
  (4 and 7).
- Every write shows a confirmation dialog first: the changes, where they
  are stored, the backup location and every report byte for byte. Nothing
  is sent before the user clicks "Schreiben". Feder backs up the current
  state, writes, reads back and reports whether the device holds the new
  values.
- Lighting of the Razer Naga X (scroll wheel, side buttons) and DeathAdder
  Essential (logo): effect (off, static, breathing, spectrum), colour from a
  palette or a colour wheel, and brightness per zone. Colours are
  gamma-corrected for the LEDs; effect and colours are read back, so
  backups restore them exactly.
- Button editor for Razer mice with stored assignments (Naga V2 HyperSpeed,
  Naga X): side-button grid and other controls, Normal and HyperShift layer,
  keys recorded from the keyboard in its current layout, mouse buttons, DPI,
  media keys and HyperShift; "side buttons like Normal, with Ctrl/Shift/Alt"
  for game hotbars. The left button is never changed. A first assignment
  was written and verified on a Naga V2 HyperSpeed; the HyperShift layer is
  not yet tested on a device.
- Keyboard settings of the Logitech MX Keys S: backlight (off, automatic
  from the light sensor, or a fixed level 1-8) and whether F1-F12 send their
  special functions without Fn, for the current Easy-Switch channel. Tested
  on the device over Bolt, including a power cycle and restoring the
  original state. `feder-probe` reports both settings.
- Feder never sends the command that moves a keyboard to another
  Easy-Switch channel.
- The configuration window lists a known Logitech device behind a receiver
  even while it is asleep or switched off ("schläft"), with a hint to wake
  it. While the window is open it pings sleeping devices every 3 seconds and
  reads them as soon as they answer, without reopening the window. Tested
  with the MX Keys S over Bolt.
- VIA keyboards, starting with the MCHOSE GX87 on a USB cable. `feder-probe`
  reads the protocol version, layers, keymap and RGB settings (never the
  macros, which may hold typed text). The configuration window shows the
  keymap of every layer as a keyboard drawing; a key can be set to another
  key (also with Ctrl/Shift/Alt/Win), a modifier, a media, system or
  lighting function, "transparent" or nothing. Layer keys such as Fn stay
  locked; bootloader, reboot and debug keycodes and the keymap, EEPROM and
  macro resets are never sent. Tested on the device: write, unplug and plug
  in, undo.
- RGB lighting of the MCHOSE GX87: effect (19 effects including off),
  colour, brightness and speed. Values take effect at once and are then
  saved in the keyboard. Tested on the device: red, unplug and plug in,
  undo.
- VIA definition files (the JSON a keyboard maker publishes for the VIA
  app) can be imported in the configuration window: for VIA keyboards Feder
  has no layout for, which are now listed with an import button, or to
  replace Feder's own layout. Feder reads key positions, matrix size,
  keyboard-specific keycodes and the RGB matrix menu, keeps a copy in
  `%APPDATA%\Feder\layouts` and can remove it again. Tested with the
  GX87's community definition.
- Key names use the character a key types, so dead keys show `^` and `´`
  instead of their Windows names.
- "Letzte Änderung rückgängig" and "Ursprungszustand" restore the newest
  or the oldest backup (`%APPDATA%\Feder\backups`).
- The window follows plugging and unplugging, cannot close during a write
  and ends cleanly; `--demo` keeps the design probe.
- While the window is open the tray pauses Razer battery polls; after a
  write and when the window closes, the tray reads all devices again.
- `feder-probe` reads Logitech onboard profiles (directory, active profile,
  CRC, decoded values).
- Protection: writes to the Logitech profile directory, ROM profiles and
  partial sectors are refused before they are sent; Razer device-mode and
  unknown commands are never sent.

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
- Logitech devices in the tray: battery of every device on a LIGHTSPEED or
  Bolt receiver (and directly connected HID++ devices). One sleeping worker
  thread per receiver reacts to battery events and connection notifications;
  devices that disconnect keep their last level, shown faded. Fallback: a
  check every 5 minutes, and every 2 minutes for paired devices that have not
  answered yet (a LIGHTSPEED mouse waking up sends no notification).
- Reading DPI (0x2201/0x2202, including staggered step ranges), report rate
  (0x8060/0x8061) and profile mode (0x8100); shown by `feder-probe`.
- `feder-probe listen` prints HID++ notifications without sending anything.
- Detection of Logitech G HUB, Logi Options+ and Razer Synapse: warning once
  and a line in the tray menu.
- Tray icons keep a stable ID per device, so icons pinned to the taskbar stay
  pinned across restarts.
- Release workflow: tag `v*` builds, packages (ZIP with all three programs,
  SHA256 checksums) and publishes a GitHub release with notes from this file.
- Fixtures: PRO X SUPERLIGHT 2 (C54D) and MX Keys S (Bolt C548).
- `feder-razer`: Razer feature reports (checksum, transaction IDs, status
  codes, retries while busy) behind a read-only policy; firmware, device mode,
  battery, sleep timer, DPI, DPI stages and polling rate.
- Razer Naga V2 HyperSpeed in the tray: battery read through the HyperSpeed
  dongle every 5 minutes (every 2 minutes until a first level is known); a
  sleeping mouse keeps its last level, shown faded. Wired Razer mice are
  recognised but get no tray icon.
- `feder-probe` reads Razer mice (`list`, `capture`, `report`, `replay`).
- Fixtures: Naga V2 HyperSpeed (dongle, mouse on and switched off), Naga X
  and DeathAdder Essential (2021) (`docs/protocols/razer.md`).
