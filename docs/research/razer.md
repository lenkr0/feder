# Research notes: Razer mouse protocol

**Status:** unverified desk research (2026-11-25). Facts only, no code copied.
Confidence: **V** = verified in source, **V+HW** = source reports a test on real hardware (theirs),
**I** = inferred, **U** = unknown (verify on hardware).

## Sources and licenses

| Key | Source | License | Use |
|---|---|---|---|
| OR | openrazer driver `razercommon.*`, `razerchromacommon.c`, `razermouse_driver.*`; daemon `hardware/mouse.py` | GPL-2.0-or-later | facts only |
| ON | OpenNaga `linux/src/hw/*`, `Documentation/*` | **MIT** | may be adapted with notice |
| SB | secbird `crates/secbird-core/*`, `devices.json` (restates OpenRazer facts per its NOTICE), issues #8/#11 | **MIT OR Apache-2.0** | may be adapted; `devices.json` content → LICENSE-REVIEW |
| HA | libusb/hidapi `windows/hid.c` | BSD-3 / GPL-3 / orig. | reference |
| – | OpenRGB Razer controller | GPL-2.0-or-later | facts only |
| – | librazermacos | GPL-2.0 | facts only |
| – | xzeldon/razer-battery-report (Rust) | MIT (credits OpenRazer) | reference |

No maintained Rust crate for the Razer mouse protocol exists.

## Report (90 bytes, feature report, no report ID → 91-byte buffer with leading 0x00 on Windows)

| Offset | Field | Notes |
|---|---|---|
| 0 | status | 0x00 in requests |
| 1 | transaction ID | per device, see below |
| 2–3 | remaining packets | u16 BE, 0 |
| 4 | protocol type | 0 |
| 5 | data size | arg byte count, ≤ 80 |
| 6 | command class | |
| 7 | command ID | bit 7 set = GET (e.g. 0x85 GET / 0x05 SET) |
| 8–87 | arguments | 80 bytes |
| 88 | checksum | XOR of bytes 2..=87 |
| 89 | reserved | 0 |

Status: 0 new, 1 busy (OR treats as success), 2 success, 3 failure, **4 timeout / no response (on the HyperSpeed receiver: mouse asleep or out of range → show "unknown", not an error)**, 5 not supported. (V; ON V+HW)

USB: SET_REPORT/GET_REPORT, wValue 0x0300 (feature, ID 0), wIndex = interface number (V).

**Timing / retries:**
- OR: 600 µs delay on wired mice, 31 ms on Naga V2 HS receiver; resend up to 5× (V).
- ON: wait 35 ms, then GET every 25 ms up to 500 ms on busy/stale/foreign reply, no re-SET; strict validation of checksum, txid, class, ID (V+HW).
- SB: 5 ms then up to 30 GETs (200 for flash writes); skip replies with other class/ID (V).
- **Plan:** poll with GET; never blindly resend flash writes; validate class + ID + echoed args (other apps may interleave).

## Transaction IDs (V unless noted)

| Device | Default | Exceptions |
|---|---|---|
| Naga V2 HS receiver 1532:00B4 | 0x1F | OR uses 0xFF for GET mode, but device answers 0xFF with status 4; 0x1F works (ON V+HW). Low-battery threshold SET 0xFF in OR (U). |
| Naga X 1532:0096 | 0x1F | DPI stages 0xFF; serial 0x08 (U, odd) |
| DeathAdder Essential 1532:006E / 0098 | 0xFF | lighting (0F:02, 0F:04, 0F:84) uses 0x3F |

Discovery fallback (SB): probe each 0x1532 collection with a GET trying txids 1F, 3F, FF, 9F. **Feder: probe with GET firmware (00:81), never serial.**

## Windows access

- Naga V2 HS receiver: MI_00, collection 0x0001/0x0002 (Mouse), 90-byte feature report; only interface that answered (SB V+HW).
- Naga X: OR uses wIndex 3 → MI_03 (V); collection on Windows U.
- DeathAdder Essential: interface 0 (I).
- Mouse collections are owned by Windows → open with **zero access** (share R/W); HidD_SetFeature and IOCTL_HID_GET_FEATURE still work (hidapi does this; HA V). Pad to FeatureReportByteLength (expected 91: I).
- Bluetooth (HOGP): every report is numbered; Windows refuses undeclared IDs. Never tested (SB, U).
- Synapse: overwrites settings; processes RazerAppEngine.exe, "Razer Synapse 3.exe", "Razer Synapse Service.exe", RzSynapse.exe; services "Razer Game Manager Service 3", "Razer Elevation Service" (SB V). Per-device `RzDev_<PID>.sys` filter drivers: effect on feature reports U.

## Commands

| Class:ID GET/SET | Args | Meaning | Conf |
|---|---|---|---|
| 00:81 firmware | size 2 | [major, minor] | V |
| 00:82 serial | size 0x16 | 22 ASCII — **never query in probe** | V |
| 00:84 / 00:04 device mode | [mode, 0] | 0x00 normal, 0x03 driver, 0x02 factory (**never set**) | V |
| 00:85 / 00:05 polling | [code] | 0x01 1000 Hz, 0x02 500 Hz, 0x08 125 Hz | V, ON V+HW |
| 00:C0 / 00:40 HyperPolling | | not supported on our devices (00B4 → NotSupported) | V+HW |
| 04:85 / 04:05 DPI | size 7: [store, xH, xL, yH, yL, 0, 0] | BE; OR SET uses store 0x01, GET 0x00 | V |
| 04:86 / 04:06 DPI stages | size 0x26: [store=1, active (1-based), count, (id, xH, xL, yH, yL, 0, 0)×n] | ≤ 5 stages; SET IDs 0-based, GET 1-based | V (Naga V2 HS, Naga X) |
| 07:80 battery | size 2 | arg[1] 0–255 → % = round(v·100/255) | V, ON V+HW |
| 07:84 charging | size 2 | Naga V2 HS: NotSupported | V+HW |
| 07:83 / 07:03 idle time | size 2, seconds BE | OR clamps 60–900 | V |
| 07:81 / 07:01 low-battery threshold | size 1 | raw 0–255 (0x0C ≈ 5 %, 0x26 ≈ 15 %, 0x3F ≈ 25 %) | V |
| 00:BF paired devices | size 0x50 | [count, (connected, pidH, pidL)×n] | SB V |
| 0F:84 / 0F:04 brightness | [store, led, 0–255] | | V |
| 0F:02 effect | [store=1, led, effect, …] | see below | V |
| 0F:03 custom frame row | [0, 0, row, start, stop, RGB…] then 0F:02 [0,0,0x08] | | V |

LED IDs: 0x00 all, 0x01 scroll wheel, 0x04 logo, 0x05 backlight, 0x10 right side, 0x11 left side.

Effects (0F:02): 0x00 off (size 6); 0x01 static (size 9, arg5=1, RGB); 0x02 breathing random (6) / single (9: arg3=1, arg5=1, RGB) / dual (12: arg3=2, arg5=2, RGB1, RGB2); 0x03 spectrum (6); 0x04 wave (arg3 direction, arg4 speed 0x28); 0x05 reactive (arg4 speed 1–4, arg5=1, RGB); 0x07 starlight; 0x08 custom frame.

## Per device

| | Naga V2 HS (00B4) | Naga X (0096) | DA Essential (006E) | DA Essential 2021 (0098) |
|---|---|---|---|---|
| Max DPI | 30000 | 18000 | 6400 | 6400 |
| Polling | 125/500/1000 | same | same | same |
| LEDs | none | scroll 0x01, thumb grid 0x11 (static, spectrum, wave, reactive, breathing, custom) | logo 0x04 + scroll 0x01, single-colour green (I); txid 0x3F | logo 0x04 |
| DPI stages | yes | yes (txid 0xFF) | not in OR (no DPI button: I) | same |
| Onboard memory | 1 profile, 2 layers (ON V+HW) | 1 profile (Razer FAQ) | U | U |
| Battery | AA, via receiver; no charging info; status 4 = asleep | – | – | – |

Naga V2 HS dongle vs BT (068E:00B5): DPI, polling, mode and onboard writes need the receiver (ON V). A profile saved via receiver kept working over BT (one report). Battery over BT may come from BLE Battery Service / Windows PnP key (I).

## Naga side buttons (ON V+HW on 00B4; SB V+HW on Basilisk V3)

- **02:84** GET button-ID list → [count, ids…] (Naga V2 HS: 21 controls). Read IDs, don't hardcode.
- **02:8C / 02:0C** GET/SET one assignment: [bank, button ID, layer, fnType, fnLen, d0…d4], txid 0x1F. Layer 0 normal, 1 HyperShift.
- Naga V2 HS IDs: grid 1–12 = 0x40–0x4B; DPI up/down 0x0B/0x0C; tilt L/R 0x34/0x35; left/right/middle 0x01/0x02/0x03; wheel up/down 0x09/0x0A.

Function encoding:

| Type | Data | Meaning |
|---|---|---|
| 00 | zero | disabled |
| 01 | len 1 [button] | mouse button (1 L, 2 R, 3 M, 4 back, 5 fwd, 9/10 wheel) |
| 02 | len 2 [modmask, usage] | key (mod bits: 1 Ctrl, 2 Shift, 4 Alt, 8 GUI); factory uses len-1 form |
| 06 | 01/02 (SB: 06/07 cycle, 05 clutch) | DPI up/down |
| 07 | | profile switch (SB) |
| 0A | len 2, u16 BE consumer usage | media key |
| 0C | 01 01 | HyperShift while held (01 02 latching: never write) |
| 0E | [button, interval ms u16 BE] | turbo mouse button |
| 0D / 0B | | turbo key / double click |
| 03/04/05 | macro ID u16 | onboard macro (Naga V2 HS: macro storage NotSupported) |

Banks: ON (Naga V2 HS): bank 0 = active view, bank 1 = stored profile; writing bank 1 survived power cycle and mirrored into bank 0 (V+HW). SB: slot 0 live overlay (not saved), slots 1–5 saved (Basilisk V3). Slot-0 persistence on Naga V2 HS: U.

Safe save procedure (ON): require mode 0 → back up all controls, both layers → write only changed controls → HyperShift layer first, then normal → read back banks 0 and 1, roll back on failure → **left click must never become HyperShift**.

"FF14 hotbars" = the Final Fantasy XIV use case (12 grid buttons fire hotbar keys, with modifiers or HyperShift for more bars). Not HID usage page 0xFF14 (Razer headset vendor page).

Naga X: button IDs, 02:xx support, bank layout all U.

## Device mode (driver mode 0x03)

- DPI buttons and tilt stop acting on the device and send vendor reports (16-byte report 0x04 on keyboard interface: 0x20 DPI up, 0x21 DPI down, 0x22/0x23 tilt) → controls look dead without host software (V/I).
- OR restores 0x00 on close and re-sends driver mode after resume; ON journals the original mode before changing it and refuses onboard saves unless mode is 0.
- **Feder:** never set driver mode; read mode, require 0 for onboard saves, restore exactly if ever changed.

Restore set before any write: device mode, DPI + stages, polling, per-LED brightness/effect, button bindings (both layers, banks 0 and 1), idle time, low-battery threshold.

## Open questions (hardware)

1. Naga X: interface/collection on Windows (MI_03?); serial txid 0x08, stages 0xFF?
2. DeathAdder Essential: collection; does 0xFF answer; lighting with 0x3F vs 0xFF?
3. FeatureReportByteLength = 91; zero-access handle works with HidD_SetFeature / IOCTL_HID_GET_FEATURE on all three.
4. Minimal reliable delay (31–35 ms receiver, < 1 ms wired?).
5. Behaviour with Synapse / RzDev filters installed.
6. Low-battery threshold SET txid; battery granularity; does polling keep the mouse awake?
7. BT 068E:00B5: feature reports exposed? battery via BLE PnP key?
8. Slot-0 binding write persistence on Naga V2 HS.
9. Naga X: 02:84 list, bank layout, HyperShift, flash endurance.
10. VARSTORE vs NOSTORE persistence for DPI/polling/lighting.
11. DeathAdder Essential: onboard memory, DPI button, RGB arguments on green LED.
12. Exact driver-mode symptoms per device; does mode survive replug/sleep?
