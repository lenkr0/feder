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
