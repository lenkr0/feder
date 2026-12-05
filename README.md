# Feder

**English** · [Deutsch](README.de.md)

A featherweight peripheral manager for Windows. Feder shows the battery level
of your mice, keyboards and headphones in the notification area and configures
them, as a lean alternative to Logitech G HUB, Logi Options+ and Razer Synapse.

- **Tiny:** the background process uses about 1 MB of RAM and no CPU while idle.
- **No admin rights:** a small setup installs Feder for your user only (Start
  menu, *Installed apps*), or unpack the portable ZIP anywhere.
- **English and German:** chosen in the setup or the settings.
- **Honest:** reads freely, but never writes to a device without showing you
  exactly what will change, and keeps a backup so you can go back.

> **Status:** early development. The tray and the configuration window work
> with simulated devices (`--demo`); real device support arrives phase by
> phase (see [docs/PLAN.md](docs/PLAN.md), German).

## Download

On the [releases page](https://github.com/lenkr0/feder/releases/latest) you
find two ways to get Feder:

- **`Feder-Setup-<version>.exe` (recommended):** installs Feder for your user
  to `%LOCALAPPDATA%\Programs\Feder` (folder can be changed), without admin
  rights. Feder then shows up in the Start menu (it opens the configuration
  window and starts the battery display if it is not running) and under
  *Settings → Apps → Installed apps*, where you can remove it again. Optional:
  start with Windows (on by default) and a desktop shortcut. Removing it keeps
  your settings and backups unless you tick the box to delete them.
- **`feder-<version>-windows-x64.zip` (portable):** unpack it anywhere and
  start `feder-tray.exe`. Nothing is registered.

GitHub shows the SHA-256 of each file on the release page if you want to
check your download. `update.txt` there is only for Feder's built-in updater.

**Windows SmartScreen:** the builds are not code-signed yet, so Windows may
show "Windows protected your PC". Click *More info* → *Run anyway*.

**Close vendor software first:** G HUB, Logi Options+ and Razer Synapse talk
to the same devices and may overwrite settings. Feder warns you if one of
them is running.

**Updates:** Feder looks for a new version once a day (switch it off in the
settings). An update shows up in the tray menu and the configuration window
and installs only when you click it: Feder checks the release signature,
lets the new setup replace its files and restarts. This works for the
installed and the portable version alike (a portable copy stays portable).
Feder 0.1.0 cannot find newer updates by itself: install the new version once
by hand.

**Tray icons on Windows 11:** new icons land in the overflow menu. Drag them
onto the taskbar or enable them under *Settings → Personalization → Taskbar →
Other system tray icons*.

## Supported devices

| Device | Battery in tray | Settings | Status |
|---|---|---|---|
| Logitech PRO X SUPERLIGHT | yes | DPI, polling rate | battery in tray; DPI stages and polling rate configurable (onboard profile) |
| Logitech PRO X SUPERLIGHT 2 | yes | DPI, polling rate | battery in tray; DPI stages and polling rate configurable (onboard profile) |
| Logitech MX Keys S | yes | backlight, Fn lock | battery in the tray (Bolt); backlight (automatic or fixed level) and F-key mode configurable |
| Other Logitech devices (LIGHTSPEED, Bolt, Unifying) | yes, if they report their battery | - | expected to work, untested |
| Razer Naga V2 HyperSpeed | yes | DPI, polling rate, 12 side buttons | battery in the tray; DPI stages and polling rate configurable; button editor (first assignment tested) |
| Razer Naga X | – (wired) | DPI, polling rate, lighting, 12 side buttons | DPI stages, polling rate and lighting configurable; button editor (first test on the device pending) |
| Razer DeathAdder Essential (incl. 2021) | – (wired) | DPI, polling rate, lighting | 2021 model: DPI stages, polling rate and lighting configurable |
| MCHOSE GX87 (VIA) | planned (phase 10) | keymap, lighting | keymap of all four layers and lighting (effect, colour, brightness, speed) configurable over the USB cable |
| Other VIA keyboards | – | keymap, lighting | after importing the maker's VIA definition (JSON) in the configuration window; untested |
| Sennheiser MOMENTUM 4 | yes | noise cancelling | battery in tray works; settings in phase 9 |
| EarFun Free Pro 3 | yes | EQ, gestures, battery left/right/case | battery in tray works; settings in phase 9 |
| Other Bluetooth headsets | yes, if they report their battery to Windows | – | works without a database entry |

Your device is missing? Run `feder-probe.exe report` (only reading requests,
serial numbers removed) and attach the report to a new issue.

## Try it

```powershell
feder-tray.exe --demo
```

shows simulated devices, including a low-battery warning and switching
headphones. Left-click an icon to open the configuration window.

## Building from source

Requirements: Windows 10/11, [Rust](https://rustup.rs) (the toolchain version is
pinned in `rust-toolchain.toml`) and the MSVC build tools.

```powershell
cargo build --release
cargo test --workspace
```

The binaries end up in `target\release\`.

## License

Feder is free software under the [GNU GPL v3 or later](LICENSE). The
configuration window uses [Slint](https://slint.dev) under GPL-3.0. Protocol
knowledge comes from documentation, own captures and the projects listed in
[THIRD_PARTY.md](THIRD_PARTY.md).

Feder is not affiliated with Logitech, Razer, Sennheiser, EarFun or MCHOSE.
