# Research notes: VIA Raw HID and MCHOSE GX87

**Status:** unverified desk research (2026-11-25). Facts only, no code copied.
Confidence: **V** = verified in source, **I** = inferred, **U** = unknown.

## Sources and licenses

| Key | Source | License | Use |
|---|---|---|---|
| S1–S3 | qmk_firmware `quantum/via.h`, `via.c`, `docs/features/rawhid.md`, PRs #17734 #18643 #19916 #26001, #11892 | GPL-2.0+ | facts only |
| S4 | the-via/app `keyboard-api.ts`, `key-to-byte/*.ts` | GPL-3.0 | facts only |
| S5 | the-via/keyboards | GPL-3.0 | facts only |
| S6 | Ericbai0808/GX87-VIA-JSON-file | **no license** | do not bundle; facts only |
| S7 | SRGBmods qmk-plugins `MCHOSE_GX87_QMK_ANSI_Keyboard.js` | GPL-2.0 | facts only |
| S8 | evren-oct/vigil-watt `docs/hardware/brands/mchose.md` | **MIT** | reference |
| S9 | qu1ncky/BatteryTray `providers/aula_mchose.rs` | **MIT** | reference (Rust) |
| S10 | BochengYao/MCHOSE-Keyboard-Battery | **MIT** | reference |
| S11 | mchose.store pages (firmware, M HUB, VIA blog) | proprietary | facts |

## VIA protocol

Transport: usage page **0xFF60**, usage **0x61**, exactly 32-byte reports both ways; host writes report ID 0x00 + 32 bytes; response echoes the command bytes; multi-byte values BE. (V)

| ID | Command | Layout | Safety |
|---|---|---|---|
| 0x01 | protocol version | resp `[1..2]` u16 | read |
| 0x02 | get keyboard value | `[1]` sub: 0x01 uptime, 0x02 layout options, 0x03 matrix state, 0x04 firmware version, 0x06 keycodes version (v13) | read |
| 0x03 | set keyboard value | 0x02 layout options (persisted), 0x05 device indication | **write** |
| 0x04 / 0x05 | get / set keycode | `[1]` layer, `[2]` row, `[3]` col, `[4..5]` keycode | set = **EEPROM write** |
| 0x06 | dynamic keymap reset | | **destructive – deny** |
| 0x07 / 0x08 / 0x09 | custom set / get / save | `[1]` channel, `[2]` value ID, `[3..]` data; set = RAM, save = EEPROM | write |
| 0x0A | EEPROM reset | | **destructive – deny** |
| 0x0B | bootloader jump | removed in QMK 2021, vendor firmware may still have it | **never send – deny** |
| 0x0C / 0x0D | macro count / buffer size | | read |
| 0x0E / 0x0F | macro get / set buffer | `[1..2]` offset, `[3]` size ≤ 28, data `[4..]` | set = write |
| 0x10 | macro reset | | **destructive – deny** |
| 0x11 | layer count | resp `[1]` | read |
| 0x12 / 0x13 | keymap get / set buffer | offset u16, size ≤ 28; byte offset = (layer·rows·cols + row·cols + col)·2 | set = write |
| 0x14 / 0x15 | encoder get / set | v10+ | |
| 0xFF | unhandled | | |

Custom channels: 0 keyboard-specific, 1 backlight, 2 rgblight, 3 rgb_matrix (1 brightness, 2 effect, 3 speed, 4 color), 4 audio, 5 led_matrix.

Protocol versions: 9 (2020-01 baseline), 10 (2022-07, encoders), 11 (2022-11, QMK keycode renumbering), 12 (2023-02, VIA keycodes removed, > 16 macros), 13 (2026-04, keyboard value 0x06 = keycodes version; VIA app refuses ≥ 13 without it).

Keycodes (u16; basic HID usages 0x0004–0x00FF; mods at 0x0100 + mods<<8):

| Range | v ≤ 10 | v11–v13 |
|---|---|---|
| LT | 0x4000 | 0x4000 |
| MT | 0x6000 | 0x2000 |
| LM | 0x5900 | 0x5000 |
| TO | 0x5000 (v10), 0x5010 (≤ 9) | 0x5200 |
| MO | 0x5100 | 0x5220 |
| DF/TG/OSL/OSM/TT | 0x5200/0x5300/0x5400/0x5500/0x5800 | 0x5240/0x5260/0x5280/0x52A0/0x52C0 |
| Macro / kb-custom | 0x5F12 / 0x5F80 | v11: 0x7702/0x7F00; v12+: 0x7700/0x7E00 |
| Reset/boot | 0x5C00 | 0x7C00 |
| RGB | – | v13: UG_* 0x7820–0x782A, RM_* 0x7842–0x784C |

Physical layout needs a VIA definition JSON (matrix → key positions); the protocol itself only exposes the matrix.

## MCHOSE GX87 / GX87 Ultra

| Fact | Conf |
|---|---|
| No GX87 definition in the-via/keyboards | V |
| MCHOSE tells users to download a JSON from their site and load it in VIA's Design tab | I |
| Community JSON (no license): "MCHOSE GX87", VID 0xFFFE, PID 0x006F, 6×18 matrix, rgb_matrix menu (brightness 0–200, 19 effects, speed, color), custom keycodes BT_HOST1–3, BT_2_4G, BT_USB, BT_VOL | V |
| SignalRGB plugin targets FFFE:006F interface 1 with raw-HID commands 0x21–0x28 → QMK-derived firmware with extensions | V (plugin) / I |
| MCU, PCB, Ultra vs. non-Ultra electronics/IDs | U |
| MCHOSE WebHID driver "M HUB Web" and desktop M HUB exist; store lists GX87**S** for M HUB, not GX87 | V |
| M HUB Web battery table includes "GX87" and "GX87 V2" → 2.4 GHz receiver likely uses MCHOSE "V1 session" protocol | I |
| **V1 session protocol** (documented for G87 receiver 41E4:2001): vendor collection 0xFF02, 20-byte output report ID 0x13, checksum = sum of bytes 0–18; open session 0x05 0x01; battery query 0x4A 0x01 → % at `[5]`, charging bit 0x10 at `[6]`; unsolicited 0x0A frames | V (G87) / I (GX87) |
| V1 pitfalls: cached value while keyboard sleeps; **session is exclusive** (conflicts with M HUB); a crashed client can wedge the receiver until replug | V (G87) |
| BT: only Windows' cached BLE Battery Service / PnP value, if implemented | U |
| VIA configuration only over USB cable | I |

## Open questions (hardware)

1. Real VID/PID of the GX87 Ultra over cable and via its 2.4 GHz receiver; does the receiver expose 0xFF02 / report 0x13; does the V1 battery query work?
2. Does the GX87 firmware implement 0x0B / 0x0A? (**Never probe.**)
3. BLE Battery Service on the GX87?
4. VIA protocol version and layer count reported by the GX87.

Answered on the user's keyboard (product string "MCHOSE GX87", 2026-11-27 and 2026-12-04): on the
cable it is `FFFE:006F` with VIA on interface 1, protocol 12, 4 layers, 6 × 18 matrix; keymap
and RGB matrix writes (custom channel 3, saved with 0x09) work. Whether it is the Ultra model is not known. See `docs/protocols/via.md`.
