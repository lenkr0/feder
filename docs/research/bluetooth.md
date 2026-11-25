# Research notes: Bluetooth (Windows battery, Sennheiser Momentum 4, EarFun Free Pro 3)

**Status:** unverified desk research (2026-11-25). Facts only, no code copied.
Confidence: **V** = verified in source or observed on the dev machine, **I** = inferred, **U** = unknown.

## Sources and licenses

| Source | License | Use |
|---|---|---|
| codeberg.org/galen/momentumctl (Rust, BlueZ) | **MIT** | may be adapted with notice |
| Oein/sennheiser-desktop-client `PROTOCOL.md` | **no license** (all rights reserved) | facts only, `LICENSE-REVIEW` on every constant |
| ZenControl (Sennheiser notes) | no license | facts only, `LICENSE-REVIEW` |
| Gadgetbridge `service/devices/earfun/*` | AGPL-3.0-or-later | facts only, `LICENSE-REVIEW` |
| Windows SDK headers, Microsoft Learn | SDK license / docs | facts |
| joelspadin/BleBatterySubscribe | MIT | reference |
| nikvoronin/WmiPnp | GPL-3.0 | facts only |

## 1. Battery and connection state via Windows (no vendor protocol)

| Fact | Detail | Conf |
|---|---|---|
| Battery key (BT Classic hands-free headsets) | `{104EA319-6EE2-4701-BD47-8DDBF425BBE5}`, pid 2, BYTE, percent. **Undocumented** (not in SDK devpkey.h, not in `windows` crate). | V (seen on dev machine) |
| Node holding it | only the HFP node `BTHENUM\{0000111E-…}` ("Hands-Free AG"); not on `BTHENUM\DEV_` parent, not on audio/A2DP/AVRCP nodes. Read 50 for the EarFun on the dev machine. | V |
| pid 7 same GUID | FILETIME, probably last battery update | I |
| Stale values | last value stays readable while disconnected → always check connection state | V |
| BLE devices | same key reportedly on `BTHLE\DEV_…` node; GATT fallback Battery Service 0x180F / char 0x2A19 | I/U |
| Windows doesn't subscribe to BLE battery notifications | some BLE levels never update | I |
| Connected flag (undocumented) | `{83DA6326-97A6-4088-9453-A1923F573B29}` pid 15, BOOLEAN; for Classic only the `BTHENUM\DEV_` parent turns true; BLE HID on own `BTHLE\DEV_` node | V exists / I behaviour |
| Connected flag (documented, container) | `DEVPKEY_DeviceContainer_IsConnected` `{78C34FC8-104A-4ACA-9EA4-524D52996E57}` pid 55 on the device container (via `DEVPKEY_Device_ContainerId`) | V |
| Connected flag (documented, AEP) | `System.Devices.Aep.IsConnected` `{A35996AB-11CF-4935-8B61-A6761081ECDF}` pid 7; Classic protocol `{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}`, LE `{bb7bb05e-5972-42b5-94fc-76eaa7084d49}` | V |

Change notifications:

| API | Property changes? | Min. Windows | Notes |
|---|---|---|---|
| CM_Register_Notification | **no** (only arrival/removal etc.) | 8 | use for HID arrival/removal |
| **DevCreateObjectQuery + DevQueryFlagUpdateResults** | documented yes for requested properties; callback on system thread → PostMessage | 10 1809 | **chosen**; firing for the undocumented battery key: U |
| WinRT DeviceWatcher | same machinery | 10 | WinRT/COM overhead → avoid in daemon |
| CM_Get_DevNode_PropertyW polling | reads OS cache, no radio wake-up | Vista | fallback every few minutes while connected |

## 2. Sennheiser Momentum 4

| Item | Detail | Source | Conf |
|---|---|---|---|
| Transport | BT Classic RFCOMM, service class UUID `a2129ff3-081b-4c45-8afe-469d9c4842ec` (GAIA record) | momentumctl | V |
| Channel | not needed when connecting by UUID (ACCENTUM: 15; M4: U) | PROTOCOL.md | U for M4 |
| **Danger** | ACCENTUM channel 14 = Apple iAP2; GAIA frames there power the headset off → **never fall back to a raw channel number** | PROTOCOL.md | V (ACCENTUM) |
| Handshake | none; send requests right after connect | momentumctl | V |

Frame (BE): `[0]` 0xFF, `[1]` 0x03, `[2..3]` payload length, `[4..5]` vendor (0x0495 Sennheiser, 0x001D Qualcomm), `[6..7]` command, `[8..]` payload. Response id = cmd | 0x0100, notification = cmd | 0x0080, error = cmd | 0x0180. (Alternative reading: `[1]` version 3, `[2]` flags, `[3]` 1-byte length — identical for short frames; I.)

| Function | Request → response | Payload | Conf |
|---|---|---|---|
| Battery % | 0x0603 → 0x0703; notif 0x0683 | 1 byte 0–100 | V |
| ANC on/off | set 0x1A04 [0/1]; get 0x1A05 → 0x1B05 | bool | V |
| Adaptive ANC | set 0x1A00 [0x03, 0/1] | | V |
| Anti-wind | set 0x1A00 [0x01, 0 off/1 max/2 auto] | | V |
| Mode readback | get 0x1A01 → 0x1B01, 3 (mode, state) pairs; notif 0x1A81 | | V |
| Transparency level | set 0x1A02 [0–100]; get 0x1A03; notif 0x1A83 | u8 | V |
| Transparency on/off | 0x1804/0x1805 | bool | U on M4 |
| Smart pause / on-head / auto-answer / comfort call | 0x080C/0D, 0x0400/01, 0x080A/0B, 0x0814/15 | bool | V |
| Register notifications | 0x0007 [feature]: battery 3, ANC 13, EQ 8 | | I |
| EQ | 0x1000 config, 0x1001 set [band 0–4, i8 dB×10], 0x1002 get, bass boost 0x1008/09; 50/250/800/3k/8k Hz ±6 dB | | U on M4 |
| Model / firmware / codec | 0x1206, 0x1201, 0x0800 | | V |

## 3. EarFun Free Pro 3 (all from Gadgetbridge, AGPL → facts only)

- Explicitly supported in Gadgetbridge (own coordinator; name prefix "EarFun Free Pro 3"; BLE manufacturer data company 0x5A70, product 0x45 0x34); reuses Air Pro 4 request set + 10-band EQ (V).
- Transport: RFCOMM SPP `00001101-0000-1000-8000-00805F9B34FB`. Dev machine shows SPP (auto COM port), HFP, A2DP, AVRCP and Qualcomm UUIDs `0000EB04…EB07-D102-11E1-9B23-00025B00A5A5` (V).
- No handshake (V).

Frame (no checksum): `[0]` 0xFF, `[1]` version 0x04 (0x03 accepted), `[2]` flags 0, `[3]` payload length u8, `[4..5]` vendor 0x000A (0x001D for GAIA v3), `[6..7]` command, `[8..]` payload. Responses probably carry 0x8000 (I); value is payload byte 1, byte 0 presumably status (I).

| Function | SET / GET | Values | Conf |
|---|---|---|---|
| Battery L / R / case | GET 0x0306 / 0x0307 / 0x0317 | byte 1; 0 = unknown | V |
| Ambient sound | 0x0314 / 0x0315 | 0 off, 1 ANC, 2 transparency | V |
| ANC mode | 0x033A / 0x033B | 0 AI ear-adaptive, 1 wind, 2 strong, 3 balanced, 4 AI environment | V |
| Transparency mode | 0x033C / 0x033D | 0 default, 1 natural | V |
| Game mode | 0x0312 / 0x0313 | bool | V |
| In-ear detection | 0x0349 / 0x034A | 0 = enabled (disable flag) | V |
| Touch lock | 0x0334 / 0x0335 | 0 both, 1 none, 2 right, 3 left | V |
| Multipoint | 0x0327 / 0x0326 | bool; GB reboots (0x0308) after set | V |
| Codec | 0x032E / 0x032F | 0 stable, 1 aptX, 3 aptX Adaptive | V |
| Mic | 0x0330 / 0x0331 | 0 auto, 1 L, 2 R | V |
| Find device | 0x0332 / 0x0333 | 0 off, 1 L, 2 R, 3 both | V |
| Prompt volume | 0x0338 / 0x0339 | 0 max … 4 off | V |
| Device name | SET 0x0316 | UTF-8 | V |
| Firmware | 0x0309 | UTF-8, "_"-separated | V |
| **Dangerous** | 0x0305 factory reset; 0x0351 [01] power off | never send | V |

Gestures: SET 0x030A, 4 bytes `[type, action, 0, 0]` (left) or `[0, 0, type, action]` (right); types 0x01 single, 0x02 double, 0x03 triple, 0x11 long. GET 0x030B: skip 1 byte, then 8× u16 (low byte = action) in order single L/R, double L/R, triple L/R, long L/R. Actions: 16 none, 1 play/pause, 2 vol+, 3 vol−, 4 prev, 5 next, 6 assistant, 7 game mode, 8 noise control (all), 9 normal/wind, 10 normal/ambient, 11 wind/ambient, 13 redial. (V)

10-band EQ: one frame per band, vendor 0x001D, version 4, command 0x0E01; payload 9 bytes: band id 0xA1–0xAA, constant 0xFF 0x98, freq u16 BE in 1/3 Hz, gain i16 BE in 1/60 dB, Q u16 BE 0x0B33. Bands 31.5/63/125/250/500/1k/2k/4k/8k/16k Hz; ±6 dB (raw = slider ±10 × 36). Ack 0x0F81. **No EQ readback in Gadgetbridge** (GET 0x0E02 defined but unused) → Feder must keep its own last-written EQ as backup. GB presets: re-derive, don't copy (U).

Push notifications: GAIA v3 register (0x001D:0x0007) exists; unsolicited battery push U.

## 4. Opening control channels from Rust

| Option | Verdict |
|---|---|
| **Winsock AF_BTH + BTHPROTO_RFCOMM**, SOCKADDR_BTH with btAddr + serviceClassId, port 0 → Windows resolves via SDP; blocking socket on worker thread; in windows-sys | **chosen** (GUI process only) |
| WinRT RfcommDeviceService | async-only, WinRT overhead → avoid |
| RFCOMM parallel to A2DP/HFP | RFCOMM multiplexes; Android apps do it; Windows unconfirmed (I/U) |
| Win32 BluetoothGATT* (Naga V2 HS BLE fallback) | GetCharacteristicValue returns cached value by default; FORCE_READ wakes radio; RegisterEvent writes CCCD → **ask before subscribing** |

## Open questions (hardware)

1. Does pid 2 on FP3 HFP node update live? Left, right or min? Does M4 set it?
2. Does DevCreateObjectQuery fire updates for pid 2 / pid 15? How fast?
3. With BT on but headset off: nodes present? pid 15 reliable?
4. Naga V2 HS over BLE: pid 2 on `BTHLE\DEV_`? updates?
5. Winsock connect by UUID while streaming (FP3 0x1101, M4 a2129ff3…)? audio glitches?
6. M4: channel, 0x0007 registration, transparency on/off, EQ family, 0x1B01 pair meaning.
7. M4 header: 1- or 2-byte length?
8. FP3: response id bit 0x8000, payload byte 0 meaning, unsolicited pushes, EQ readback via 0x0E02.
9. Conflict between auto-created SPP COM port and a Winsock SPP connection?
10. Backup/restore path before writes (gestures, EQ, multipoint + reboot, CCCD).
