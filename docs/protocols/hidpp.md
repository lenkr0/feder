# HID++: verified on real hardware

Facts in this file were observed on real devices with `feder-probe`. Each
entry names the capture in `fixtures/` that shows it. Unverified research
lives in `docs/research/logitech-hidpp.md`.

## LIGHTSPEED receiver 046D:C547 + PRO X SUPERLIGHT (2026-11-26)

Captures: `fixtures/hidpp/pro-x-superlight/receiver-c547-awake.fcap`,
`receiver-c547-asleep.fcap`. Windows 11 (build 26100), G HUB drivers and
`logi_lamparray_service` installed and running, G HUB itself not running.

### Windows

| Fact | Detail |
|---|---|
| HID++ collections | Interface MI_02: `FF00:0001` (input/output 7 bytes) and `FF00:0002` (input/output 20 bytes). MI_00 is the mouse, MI_01 keyboard/consumer/system control. |
| Opening | Both vendor collections open with `GENERIC_READ \| GENERIC_WRITE` and shared read/write while the lamparray service runs. |
| Grouping | Both collections share the same parent device node (the USB interface), which `feder-win` uses to group them. |
| Replies | Replies to short (0x10) requests to the mouse arrive as long reports (0x11). Receiver register replies arrive in the requested length (0x81 → short, 0x83 → long). |

### Receiver (HID++ 1.0 registers)

| Request | Reply | Meaning |
|---|---|---|
| `10 FF 81 00 00 00 00` (register 0x00) | `10 FF 81 00 00 00 00` | Notification flags all off while only the lamparray service runs. |
| `10 FF 81 02 …` (register 0x02) | `10 FF 81 02 00 01 00` | Byte 5 = 1 connected device. Stays 1 while the mouse sleeps. |
| `10 FF 83 B5 20 …` (pairing slot 1) | `11 FF 83 B5 20 09 08 40 93 11 00 02 …` | WPID **0x4093** big-endian at bytes 7–8, kind **2 = mouse** at byte 11, byte 6 = 0x08 (report interval 8 ms?). Trailing bytes unknown and redacted. |
| `10 FF 83 B5 21 …` (pairing slot 2) | `10 FF 8F 83 B5 09 00` | HID++ 1.0 error 0x09 for the empty second slot. |

### Mouse (slot 1)

| Fact | Detail |
|---|---|
| Sleeping mouse | Ping (root fn 1) answers with HID++ 1.0 error **0x08** (`10 01 8F 00 19 08 00`), although register 0x02 still reports one connected device. Moving the mouse wakes it. |
| Protocol | HID++ **4.2** |
| Name (0x0005) | "PRO X Wireless" (14 characters, delivered in one 16-byte chunk), device type 3 = mouse. The database name "PRO X SUPERLIGHT" comes from the WPID. |
| Feature table | 27 entries plus root. Visible: 0x0001 v1, 0x0003 v3, 0x0005, 0x1D4B, 0x0020, **0x1004 v1**, 0x8100, 0x8110, **0x8060**, **0x2201 v2**, 0x1500. Hidden + internal (flags 0x60): 0x8070 v4, 0x1802, 0x1803, 0x1806 v4, 0x1811, 0x1805, 0x1830, 0x1890 v5, 0x1891 v5, 0x18A1, 0x1801, 0x18B1, 0x1EB0, 0x1863, 0x1E22. Hidden (0x40): 0x1E00. |
| Unified battery 0x1004 fn 0 | `0F 03`: supports critical/low/good/full levels, rechargeable, percentage. |
| Unified battery 0x1004 fn 1 | `1E 02 00 00`: **30 %**, level 0x02 (low), discharging, no external power. |
| Battery features | No 0x1000 or 0x1001: the voltage curve is not needed for this mouse. |

## LIGHTSPEED receiver 046D:C54D + PRO X SUPERLIGHT 2 (2026-11-27)

Capture: `fixtures/hidpp/pro-x-superlight-2/receiver-c54d-awake.fcap`.

| Fact | Detail |
|---|---|
| Receiver | Same HID++ collections as C547. Register 0x00 reads `00 01 00` (wireless notifications **on**, unlike the C547). Pairing slot 1: WPID **0x40A9**, kind 2 (mouse). |
| Mouse | HID++ **4.2**, name "PRO X 2", 33 features (0x1004 v5, **0x2202**, **0x8061**, 0x8100, 0x8090, 0x2250, 0x2251, 0x80E0, 0x1602, ...). |
| Battery | 0x1004 status `10 01 00 00`: 16 %, level 0x01 (critical), discharging. |
| DPI (0x2202) | fn 2 (sensor 0, direction 0, page n) returns a byte stream of ranges spread over pages of 13 bytes (`[sensor, direction, page]` + data). Decoded: 100-200/1, 200-500/2, 500-1000/5, 1000-2000/10, 2000-5000/20, 5000-10000/50, 10000-20000/100, 20000-32000/125, 32000-44000/200, then 0. fn 5 (sensor 0): `00 03 20 03 20 03 20 03 20 02` = X 800, default X 800, Y 800, default Y 800, LOD 2. |
| Report rate (0x8061) | fn 1: `00 7F` = mask for 125 Hz ... 8 kHz (bit 0 = 125 Hz). fn 2: `03` = index 3 = **1000 Hz**. |
| Profile mode (0x8100) | fn 2: `01` = onboard. |

## Logi Bolt receiver 046D:C548 + MX Keys S (2026-11-27)

Captures: `fixtures/hidpp/mx-keys-s/bolt-c548-awake.fcap`, `bolt-c548-asleep.fcap`.

| Fact | Detail |
|---|---|
| Receiver | MI_02 with `FF00:0001` (7/7) and `FF00:0002` (20/20), plus a digitizer collection on MI_03. Register 0x00: wireless notifications on. |
| Pairing | Register 0xB5 sub 0x51: `51 01 78 B3 ...` = kind 1 (keyboard), WPID **0xB378** little-endian; bytes from report offset 8 (unit ID and unknown) are redacted. Slots 2-6 answer with an error. |
| Keyboard | HID++ **4.5**, name "MX Keys S", 34 features incl. 0x1004 v3, 0x1982 v3 (backlight), 0x40A3 (Fn inversion), 0x1814/0x1815, 0x00C3 (firmware update, never touched). |
| Battery | 50 %, discharging. |
| Sleeping keyboard | Ping answers with an error (offline) until a key is pressed. |

## Notifications (both receivers, `feder-probe listen`, 2026-11-27)

| Action | Reports received |
|---|---|
| Hands near the MX Keys S | 0x1982 event 0 several times per second (backlight/proximity). Ignored by Feder. |
| MX Keys S switched off | `10 01 41 10 41 78 B3` (0x41, byte 4 bit 6 set = link down). |
| MX Keys S switched on | `10 01 41 10 01 78 B3` (link up), 0x1D4B event 0, then 0x1004 event 0 three times as the estimate settles (60, 55, 50 %). |
| SUPERLIGHT 2 switched off | `10 01 41 11 62 A9 40` (link down). |
| SUPERLIGHT 2 switched on | 0x1D4B event 0, `10 01 41 11 A2 A9 40` (link up), 0x2202 event 0 (DPI 800), 0x8061 event 0 (index 3), 0x1004 event 0 (14 %, critical). |
| SUPERLIGHT 2 waking from sleep (moved) | **Nothing.** Feder therefore asks paired devices without a known level again every 2 minutes. |
