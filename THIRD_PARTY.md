# Third-party code and references

Feder is licensed under GPL-3.0-or-later. This file lists code taken from
other projects and the references used for protocol facts.

## Code taken from other projects

Every adoption from a permissively licensed project is recorded here with
source, license and the files it went into.

| Source | License | Taken into |
|---|---|---|
| [Hora](https://github.com/lenkr0/hora) (same author) | MIT | `crates/feder-config/ui/window-controls.slint` (window buttons, drag area, resize edges) and the frameless-window wiring in `crates/feder-config/src/main.rs` |
| [Hora](https://github.com/lenkr0/hora) (same author) | MIT | the setup: payload format (`crates/feder-setup/src/payload.rs`, deflate instead of xz), per-user installation and uninstallation (`install.rs`), shortcuts, known folders and the folder dialog (`win.rs`) |

## Fonts

| Font | License | Used in |
|---|---|---|
| [Inter](https://github.com/rsms/inter) 4.1 (Regular, Medium, SemiBold; cut down to Latin characters, family names unified) | SIL Open Font License 1.1 (`crates/feder-config/ui/fonts/OFL.txt`) | `feder-config` |
| [Inter](https://github.com/rsms/inter) 4.1 Bold, digits and "?" only, tabular figures frozen, renamed "Feder Digits" (`scripts/make-digits.py`) | SIL Open Font License 1.1 (`crates/feder-tray/assets/OFL.txt`) | `feder-tray` (battery digits in the tray icons) |

## Libraries in the release binaries

| Library | License | Used in |
|---|---|---|
| [Slint](https://slint.dev) | GPL-3.0-only (one of Slint's license options) | `feder-config` |
| [windows-sys](https://github.com/microsoft/windows-rs) | MIT OR Apache-2.0 | all binaries |
| [serde](https://serde.rs), [toml](https://github.com/toml-rs/toml) | MIT OR Apache-2.0 | all binaries |
| [log](https://github.com/rust-lang/log) | MIT OR Apache-2.0 | all binaries |
| [windows](https://github.com/microsoft/windows-rs) | MIT OR Apache-2.0 | `Feder-Setup.exe` |
| [miniz_oxide](https://github.com/Frommi/miniz_oxide), [adler2](https://github.com/oyvindln/adler2), [simd-adler32](https://github.com/mcountryman/simd-adler32) | MIT OR Zlib OR Apache-2.0; 0BSD OR MIT OR Apache-2.0; MIT | `Feder-Setup.exe` (deflate for the packed program files) |
| [Slint](https://slint.dev) | GPL-3.0-only (one of Slint's license options) | `Feder-Setup.exe` (and its copy `uninstall.exe`) |

Because Slint is used under GPL-3.0-only, the `feder-config.exe` binary as a
whole is distributed under GPL-3.0. Feder's own source files stay
GPL-3.0-or-later.

## Protocol references (facts only, no code)

| Project | License | Used for |
|---|---|---|
| [Solaar](https://github.com/pwr-Solaar/Solaar) | GPL-2.0-or-later | Logitech HID++ facts, incl. the field order of the backlight (0x1982) and Fn-inversion (0x40A3) set requests (facts, no code) |
| [libratbag](https://github.com/libratbag/libratbag) | MIT | Logitech HID++ facts, onboard-profile layout and CRC (facts, no code) |
| [OpenLogi](https://crates.io/crates/openlogi-hidpp) | MIT OR Apache-2.0 / 0BSD | Logitech HID++ facts |
| Linux `hid-logitech-hidpp` | GPL-2.0-only | Logitech HID++ facts |
| [OpenRazer](https://github.com/openrazer/openrazer) | GPL-2.0-or-later | Razer protocol facts |
| [OpenNaga](https://github.com/Zer0codestuff/OpenNaga) | MIT | Razer Naga side buttons: assignment commands, banks, write order; DPI and polling-rate command layout (facts, no code) |
| [secbird](https://github.com/infinityInfinite/secbird) | MIT OR Apache-2.0 | Razer on Windows; DPI-stage write layout (facts, no code) |
| [momentumctl](https://codeberg.org/galen/momentumctl) | MIT | Sennheiser protocol facts |
| [sennheiser-desktop-client PROTOCOL.md](https://github.com/Oein/sennheiser-desktop-client) | no license | Sennheiser protocol facts |
| [Gadgetbridge](https://codeberg.org/Freeyourgadget/Gadgetbridge) | AGPL-3.0-or-later | EarFun protocol facts |
| [QMK](https://github.com/qmk/qmk_firmware), [VIA](https://github.com/the-via/app) | GPL-2.0+ / GPL-3.0 | VIA protocol, keycode numbers and the definition file format incl. KLE layouts (facts, no code) |
| [GX87-VIA-JSON-file](https://github.com/Ericbai0808/GX87-VIA-JSON-file) | no license | GX87 matrix size, the names of its connection keycodes, its lighting effect numbers and brightness range (facts only; no file used, Feder's GX87 layout is its own) |

Details and confidence levels: `docs/research/`.
