# Research notes: Logitech HID++ 2.0

**Status:** unverified desk research (2026-11-25). Facts only, no code copied.
Confidence: **V** = verified in source, **I** = inferred, **U** = unknown (verify on hardware).
Facts confirmed on real hardware move to `docs/protocols/hidpp.md`.

## Sources and licenses

| Key | Source | License | Use |
|---|---|---|---|
| S | Solaar `lib/logitech_receiver/*` | GPL-2.0-or-later | facts only |
| D | Solaar device dumps `docs/devices/*` | GPL repo (data) | facts only |
| K | Linux `hid-logitech-hidpp.c`, `hid-logitech-dj.c` | GPL-2.0-only | facts only |
| R | libratbag `src/hidpp20.c`, `hidpp-generic.h`, `data/devices` | **MIT** | may be adapted with notice |
| L | LGSTrayBattery `LGSTrayHID/*` | GPL-3.0 | facts only |
| O | OpenLogi workspace; crates `openlogi-hid` (MIT/Apache-2.0), `openlogi-hidpp` 0.9 (0BSD) | permissive | may be adapted; crate is async → not as daemon dependency |
| P | Logitech HID++ 2.0 spec PDFs (public Google Drive folder, lekensteyn.nl mirror) | "(C) Logitech", no license | read for facts, never commit |

## Devices on hand

| Device | WPID | Wired USB PID | BT PID | Receiver | Conf |
|---|---|---|---|---|---|
| PRO X Superlight (1) | 4093 | C094 | – | **C547** (present on dev machine) | V (R, K, D) |
| PRO X Superlight 2 | 40A9 | C09B | – | C54D | V (K, D) |
| MX Keys S | B378 (via Bolt: I) | – | B378 (BLE), B2B variant B380 | Bolt C548 | V |

Other receivers: C539 Lightspeed 1, C53A Powerplay. Lightspeed receivers report 2 slots (D); a Superlight may sit in slot 2.

Features in Solaar dumps (firmware-dependent, U for our units):
- Superlight 1: 0x1004 v1, **0x2201** v2, **0x8060**, 0x8100, 0x1D4B
- Superlight 2: 0x1004 v3, **0x2202**, **0x8061**, 0x8100, 0x1D4B
- MX Keys S: 0x1004 v3, 0x1982 v3, 0x40A3, 0x1814/0x1815
- None of the three has 0x1000 or 0x1001 → voltage curve likely unneeded for our devices; keep 0x1000/0x1001 as generic fallback.

## Framing (V: K, R, S)

| Report | ID | Length (incl. ID) |
|---|---|---|
| short | 0x10 | 7 |
| long | 0x11 | 20 |
| very long | 0x12 | up to 64 (from descriptor) |

Header: `[0]` report ID, `[1]` device index, `[2]` feature index (2.0) or sub-ID (1.0), `[3]` = function<<4 | software ID (2.0) or register (1.0), `[4..]` params.

- **1.0 error:** sub-ID 0x8F → `[3]` request sub-ID, `[4]` register, `[5]` code. Codes: 01 invalid sub-ID, 02 invalid address, 03 invalid value, 04 connect failed, 05 too many devices, 06 already exists, 07 busy, 08 unknown device, 09 resource error, 0A request unavailable, 0B invalid param, 0C wrong PIN.
- **2.0 error:** `[2]` = 0xFF → `[3]` feature index, `[4]` function/swid byte, `[5]` code. Codes: 01 unknown, 02 invalid argument, 03 out of range, 04 hardware error, 05 not allowed, 06 invalid feature index, 07 invalid function, 08 busy, 09 unsupported. May arrive in either report ID (I).
- Ping (root fn 0x10) answered by 0x8F code 01 → HID++ 1.0 device; code 08 → empty slot; 09/04 → offline.

**Software IDs in use:** 0 = device notifications (reserved); kernel 0x1; libratbag 0x8; LGSTrayBattery 0xA; Solaar 0xB; hidpp/OpenLogi crates 0x1 (V). OpenRGB 0x7, G HUB 0xD, firmware 0xF (from a Solaar comment, I). Options+ unknown.
→ **Feder plan:** daemon swid 0xE, config GUI 0xC. Match replies on device index + feature index + function + swid; one outstanding request per device; drop foreign swids silently.

## Root 0x0000 / FeatureSet 0x0001 (V)

| Call | Request | Response |
|---|---|---|
| Root fn 0x00 getFeature | `[0..1]` feature ID BE | `[0]` index (0 = absent), `[1]` flags, `[2]` version |
| Root fn 0x10 getProtocolVersion | `[0]=0,[1]=0,[2]` ping byte | `[0]` major, `[1]` minor, `[2]` ping echo |
| FeatureSet fn 0x00 getCount | – | `[0]` count (excluding root) |
| FeatureSet fn 0x10 getFeatureId | `[0]` index | `[0..1]` ID BE, `[2]` flags, `[3]` version |

Flags: 0x80 obsolete, 0x40 hidden, 0x20 internal.

## Receivers (V unless noted)

- Device index 0xFF = receiver itself or a directly connected device (USB cable / BT). Slots 0x01–0x06. BT devices may reply with index 0x00. Windows does no index remapping (I).
- HID++ 1.0 register access: 0x80 set short, 0x81 get short, 0x82 set long, 0x83 get long.

| Register | Meaning |
|---|---|
| 0x00 notifications (3 bytes BE) | 0x000100 wireless notifications, 0x000800 software present. **Read first; write only with user consent** (G HUB / lamparray service likely set it already). |
| 0x02 connection state | read: `[1]` connected count; write `[0]=0x02` → receiver re-sends 0x41 for each connected device |
| 0xB5 sub 0x03 | `[1..4]` receiver serial (**redact**), `[6]` max devices |
| 0xB5 sub 0x20+n−1 | `[3..4]` WPID BE, `[7]` low nibble = kind |
| 0xB5 sub 0x30+n−1 | `[1..4]` device serial (**redact**) |
| Bolt 0xB5 sub 0x50+n | `[1]` kind, `[2..3]` WPID **LE**, `[4..7]` unit ID (**redact**) |
| Bolt 0xB5 sub 0x60+n, param 1 | `[2]` name length, `[3..]` name |
| Bolt long reg 0xFB | receiver unique ID (**redact**) |

**0x41 connect notification** (short, index = slot): `[3]` protocol (0x01 BT, 0x03 eQuad, 0x0C/0D/0F/11 Lightspeed, 0x10 Bolt); `[4]` low nibble kind (1 keyboard, 2 mouse), bit 5 encrypted, **bit 6 = link down**; `[5]` WPID LSB, `[6]` WPID MSB. 0x40 with `[3]=0x02` = unpaired.

## Feature layouts (V unless noted)

| Feature | Layout |
|---|---|
| 0x0003 fn 0x00 | `[0]` entity count; `[1..4]` **unitId (redact)**; `[5..6]` transports; `[7..12]` model IDs; `[13]` ext model; `[14]` caps |
| 0x0003 fn 0x10 getFwInfo(entity) | `[0]` type; `[1..3]` ASCII prefix; `[4]` major, `[5]` minor, `[6..7]` build; `[9..10]` PID; `[11..14]` extra (**redact, may be unit-specific: U**) |
| 0x0003 fn 0x20 getSerial (v4+) | 12 ASCII (**never query in probe**) |
| 0x0005 | fn 0x00 → `[0]` name length; fn 0x10(offset) → ASCII chunk; fn 0x20 → `[0]` type (0 kbd, 3 mouse, …) |
| 0x1000 | fn 0x00 → `[0]` %, `[1]` next level, `[2]` status (0 discharging, 1 charging, 2 final, 3 full, 4 slow, 5 invalid, 6 thermal, 7 error); event 0 |
| 0x1001 | fn 0x00 → `[0..1]` mV BE, `[2]` flags (bit7 external power; low bits 0 charging/1 full/2 not charging); event 0. Percent: own nonlinear Li-ion curve (~4.19 V = 100 %, ~3.5 V = 0 %); **do not copy kernel/Solaar tables** |
| 0x1004 | fn 0x00 → `[0]` supported levels, `[1]` bit0 rechargeable, bit1 percent supported; fn 0x10 → `[0]` %, `[1]` level bit, `[2]` charging (0 dis, 1 chg, 2 slow, 3 complete, 4 error), `[3]` external power (I); **event 0 = same as fn 0x10** |
| 0x2201 | fn 0x00 sensor count; fn 0x10(sensor) → DPI list (BE u16, 0-terminated; entry with top bits 0xE000 = step); fn 0x20(sensor) → `[1..2]` current, `[3..4]` default; fn 0x30(sensor, dpi) set |
| 0x2202 | fn 0x10 caps (separate Y, LOD); fn 0x20(sensor, dir, page) ranges; fn 0x50 → X, default X, Y, default Y, LOD; fn 0x60 set; event 0 = DPI changed on device |
| 0x8060 | fn 0x00 → bitmask (bit n = n+1 ms); fn 0x10 → ms; fn 0x20(ms) set |
| 0x8061 | fn 0x00(conn type) → caps; fn 0x10 → rate mask `[1]` (bit0 125 Hz … bit6 8 kHz); fn 0x20 → index; fn 0x30(index) set; event 0 |
| 0x8100 | fn 0x00 info; 0x10 set mode (1 onboard, 2 host); 0x20 get mode; 0x30/0x40 set/get profile; 0x50 read sector (16 bytes); 0x60/0x70/0x80 write start/data/end; 0xB0/0xC0 get/set DPI index |
| 0x1982 v3 (MX Keys S) | **little-endian.** fn 0x00 → enabled, options (mode bits), supported modes, effects, level, durations (5 s units); fn 0x10 set; fn 0x20 → level count (mode field width disputed: I). **Confirmed on the MX Keys S, see `docs/protocols/hidpp.md`.** |
| 0x40A3 (MX Keys S) | fn 0x00(host) → host, state, default, caps; fn 0x10(host, state) set; unsolicited report on Fn+Esc. Host index from 0x1815 fn 0x00 `[3]`; MX Keys S mishandles 0xFF as current host. **Read and write confirmed on the MX Keys S (explicit host index), see `docs/protocols/hidpp.md`.** |
| 0x1D4B | event 0 on (re)connect: `[1]=1` reconfigure, `[2]=1` power switch |

### Onboard vs host mode (I/U — key design risk)

- Both Superlights ship in onboard mode (D, V).
- In onboard mode the active profile owns DPI and report rate: rate writes don't take effect, DPI writes are temporary (I).
- Host mode lasts only until the next power cycle; host-mode DPI/rate must be re-applied on each 0x41 / 0x1D4B event (O, S: I/U).
- Flash profile writes persist; sectors carry a CRC-CCITT trailer; sectors ≥ 0x0100 are ROM. Risks: corrupt profile, flash wear, G HUB rewriting profiles.

## Notifications

- HID++ 2.0 devices send unsolicited events with swid 0; no per-feature enabling (V).
- Battery events: 0x1000/0x1001/0x1004 event 0 (V). Cadence unknown (U) → fallback poll every few minutes.
- 0x41/0x40 depend on receiver register 0x00 wireless bit (I).

## Windows specifics

| Fact | Conf |
|---|---|
| USB receivers expose HID++ on MI_02: COL01 = FF00/0001 (7 bytes), COL02 = FF00/0002 (20 bytes). **Confirmed on C547 on the dev machine.** | V |
| BLE-direct devices: single collection FF43/0202, long reports only (short requests sent as long). Wired G keyboards: FF43/0602 (0604 very long). | V (O); MX Keys S: U |
| Each collection is its own handle and accepts only its own report IDs → 0x10 to COL01, 0x11 to COL02. | V (O) |
| Writes must be exactly OutputReportByteLength; WriteFile, fallback HidD_SetOutputReport. | V (O) |
| Replies to short requests usually come back long → read both handles. | V/I (L) |
| Pair COL01/COL02 by interface path (strip `&colNN`) or ContainerId. | V |
| Zero-access open only allows HidD_Get* → I/O needs GENERIC_READ\|GENERIC_WRITE with share read/write. Every handle gets a copy of every input report (incl. other apps' replies). | I |
| `logi_lamparray_service` (Windows Dynamic Lighting support, LocalSystem) runs on the dev machine even without G HUB and covers C547/C54D → possible concurrent HID++ client. | V presence / U traffic |

## Open questions (hardware)

1. Read 0xB5/0x20+n on C547: WPID 4093, which slot?
2. Can COL01/COL02 be opened R/W while G HUB / Options+ / lamparray service run? Which swids do they use?
3. Register 0x00 value; do 0x41 events arrive without writing it?
4. Do replies to short requests arrive only on COL02? Report ID of 2.0 errors?
5. Feature tables on our units (0x2201 vs 0x2202, 0x8060 vs 0x8061).
6. 0x1004 event cadence; behaviour with G HUB running.
7. Persistence of host-mode DPI/rate across reconnect/sleep/power cycle; does G HUB fight back?
8. Onboard mode: are 0x2201/0x2202 writes accepted? Does 0x8100 fn 0xC0 persist?
9. Wired mode (C094/C09B): both collections present, index 0xFF works?
10. MX Keys S: BLE collection FF43/0202? index 0xFF or 0x00? Bolt WPID B378? WriteFile vs HidD_SetOutputReport?
11. Are getFwInfo extra bytes unit-specific?
12. 0x1004 `[3]` while charging by cable.
