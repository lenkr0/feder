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

## Onboard profiles of the PRO X SUPERLIGHT (2026-11-27)

Capture (read-only): `fixtures/hidpp/pro-x-superlight/receiver-c547-onboard.fcap`.
The writes below were made with `feder-config` after the user approved each one.

### Reading

| Request | Reply | Meaning |
|---|---|---|
| 0x8100 (index 0x08) fn 0 | `01 04 01 05 01 05 10 00 FF 0A 04` | memory model 1, **format 4**, macro format 1, 5 user profiles, 1 ROM profile, 5 buttons, 16 sectors of **255 bytes** |
| fn 2 | `01` | onboard mode |
| fn 4 | `00 01` | active profile = sector 0x0001 (user profile 1) |
| fn 5, sector 0, offsets 0…224 and 239 | 16 bytes each | the read at offset 239 (`size - 16`) returns the tail; no read past the end was needed |

- **Directory (sector 0):** `00 01 01 FF 00 02 00 FF 00 03 00 FF 00 04 00 FF 00 05 00 FF`, then `FF` up to the CRC `40 37`. The filler byte is `FF`, as G HUB writes it.
- **Profile 1 (sector 0x0001):** `01` report interval 1 ms (1000 Hz), `02` default stage (3rd), `02` shift stage, then the stages `40 06 72 06 A4 06 80 0C 00 19` = 1600, 1650, 1700, 3200, 6400 (u16 LE). Live DPI (0x2201) was 1700, the default stage. Buttons at 0x20 (`80 01 00 01` …), name "PROFILE_NAME_DEFAULT" in UTF-16LE at 0xA0, CRC `BD F5`.
- **CRC:** CRC-16/CCITT-FALSE over bytes 0–252, stored big-endian in 253–254. Matches for the directory and the profile.

### Writing (approved test)

| Step | Report | Result |
|---|---|---|
| fn 6 write start | `11 01 08 6C 00 01 00 00 00 FF` (sector 1, offset 0, 255 bytes) | ack |
| fn 7 × 16 | 16 data bytes each, the last one padded with `00` | ack |
| fn 8 write end | `10 01 08 8C 00 00 00` | ack (the mouse checks the CRC) |
| fn 3 load profile | `10 01 08 3C 00 01 00` | ack |

- The whole sequence over the LIGHTSPEED receiver took well under a second; every report was acknowledged.
- Change 1000 → 500 Hz: only byte 0 (`01` → `02`) and the CRC (`BD F5` → `87 9C`) changed. The read-back sector was identical to the written image.
- The live report rate (0x8060) was **500 Hz** after switching the mouse off and on, so the value lives in flash.
- Restoring the backup image brought both the directory and the profile back **byte for byte** (CRC `BD F5`).
- The directory was never written; its CRC stayed `40 37`.

## Onboard profiles of the PRO X SUPERLIGHT 2 (2026-11-27)

Capture (read-only): `fixtures/hidpp/pro-x-superlight-2/receiver-c54d-onboard.fcap`.
All writes were approved one by one and restored afterwards.

| Fact | Detail |
|---|---|
| 0x8100 (index 0x0D) fn 0 | `01 07 01 05 01 05 10 00 FF 0A 04`: **format 7**, 5 user profiles, 1 ROM profile, 16 sectors of 255 bytes |
| Directory | the same as on the SUPERLIGHT: `0001:01FF 0002:00FF … 0005:00FF`, CRC `40 37` |
| Active profile | sector 0x0001; it held the unchanged factory profile (CRC `84 DB`) |
| Bytes 0-3 | `03 03 00 00`: two report-rate indices (3 = 1000 Hz), default stage 0, shift stage 0 |
| Stages from byte 4 | `20 03 20 03 02`, `B0 04 B0 04 02`, `40 06 40 06 02`, `60 09 60 09 02`, `80 0C 80 0C 02` = 800, 1200, 1600, 2400, 3200 (X LE, Y LE, lift-off 2); live DPI 800 |
| Timeouts | `3C 00 2C 01` at 0x2C (60 s, 300 s) |

**Which byte is the wireless report rate** (the research sources disagreed):

| Test | Live rate over LIGHTSPEED (0x8061 fn 2) |
|---|---|
| Byte 0 `03` → `02` (CRC `92 FC`), written with fn 3 | 1000 Hz right after writing **and after a power cycle**: byte 0 is not the wireless rate |
| Byte 1 `03` → `02` (CRC `4F A5`), written with fn 3 | **500 Hz** right after writing and after a power cycle |

So on this firmware byte 1 holds the wireless rate; byte 0 is presumably the cable rate (not
tested with a cable). fn 3 makes the mouse apply a rewritten profile at once. Both tests were
undone with the backup image; the sector was byte for byte the factory profile again.

## MX Keys S: backlight and F keys (2026-11-27)

Captures (read-only): `fixtures/hidpp/mx-keys-s/bolt-c548-keyboard.fcap` (factory state) and
`bolt-c548-keyboard-fn-esc.fcap` (after the user pressed Fn+Esc and the backlight-up key). The
writes below were approved one by one, then restored from the backup.

| Fact | Detail |
|---|---|
| Current host | 0x1814 fn 0 `03 00` (3 hosts, current 0); 0x1815 fn 0 `13 08 03 00` (`[2]` hosts, `[3]` current). The Bolt receiver was channel 1 = host 0. |
| 0x1982 fn 0 | `01 0D 3D 03 00 02 03 00 06 00 3C 00` = enabled, options, supported, effects (u16 LE), level, three durations (u16 LE, units of 5 s): 15 s hands away, 30 s hands near, 300 s on USB power |
| Mode | options bits 3-4: `0D` = mode 1 (automatic, light sensor), `1D` = mode 3 (fixed level); bits 0 and 2 stay set. Supported `3D`: 0x08/0x10/0x20 = modes 1/2/3 |
| Backlight-up key | in automatic mode it changes only the level (2 → 5), not the mode |
| 0x1982 fn 2 and event 0 | `08 02 02 00 …`: `[0]` 8 levels, `[1]` current level, `[2]` unknown. Event 0 has the same layout and arrives several times per second while hands are near the keys. |
| 0x1982 fn 1 | `01 1D FF 07 03 00 06 00 3C 00` (enabled, options, effect 0xFF = keep, level, durations) set fixed level 8 of 8; read back unchanged, also **after a power cycle** |
| Back to automatic | `01 0D FF 03 …`: fn 0 reports level 0 right after the write, then the keyboard picks the level itself (2) |
| 0x40A3 fn 0 (host) | `00 01 01 01` = host, state, default state, capabilities. State 1 is the factory setting (special functions on F1-F12 without Fn). |
| Fn+Esc | changes the state of the current host only (host 0 → `00 00 01 01`, hosts 1 and 2 stay `01`) |
| 0x40A3 fn 1 | `00 00` (host 0, state 0) and `00 01` written and read back; the state survives a power cycle |
| Radio latency | after a few idle seconds the first reply over Bolt took 620-870 ms (40 ms otherwise) although the keyboard was in use; Feder waits up to 2 s for keyboard requests and asks once more |
| Waking in the window | the configuration window lists the sleeping keyboard and pings it every 3 s (root fn 1, 400 ms timeout). It noticed the keyboard answering again within one check and read it without reopening (2026-11-27). Whether these pings wake the keyboard was not tested. |
