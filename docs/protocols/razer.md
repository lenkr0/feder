# Razer: verified on real hardware

Facts in this file were observed on real devices with `feder-probe`. Each
entry names the capture in `fixtures/` that shows it. Unverified research
lives in `docs/research/razer.md`.

Test machine (2026-11-27): Windows 11 (build 26100), Windows' own `HidUsb`
driver only. No Razer software, no Razer services and no `RzDev_*` filter
drivers were installed.

## Transport (all three mice)

| Fact | Detail |
|---|---|
| Report | 90-byte feature report without report ID. On Windows the buffer is 91 bytes with a leading 0x00. Each mouse has exactly one collection with `FeatureReportByteLength` = **91**; all other collections have no feature report. |
| Opening | The control collection is a mouse or consumer collection that Windows owns. A handle opened with **zero access** (shared read/write) accepts `HidD_SetFeature` and `HidD_GetFeature` on all three mice. |
| Checksum | XOR of report bytes 2..=87 (buffer bytes 3..=88), accepted by all three. |
| Reply | The device echoes transaction ID, size, class and command ID and sets byte 0 to the status: 0x02 success, 0x05 not supported (seen for 07:84 on the Naga V2 HyperSpeed). |
| Serial number | 00:82 is never sent; the captures contain no serial numbers or other unique IDs. |

## Naga V2 HyperSpeed on its HyperSpeed dongle 1532:00B4

Captures: `fixtures/razer/naga-v2-hyperspeed/dongle-00b4.fcap` (mouse on),
`dongle-00b4-off.fcap` (mouse switched off).

| Fact | Detail |
|---|---|
| Collection | Interface MI_00, collection `0001:0002` (mouse). |
| Transaction ID | **0x1F** answers the firmware request on the first try. |
| Timing | 35 ms between SET and the first GET; every reply was ready on the first GET. |
| Firmware (00:81) | `01 01` = 1.1 |
| Device mode (00:84) | `00 00` = normal |
| Battery (07:80) | `00 FF`: arg 1 = 255 → **100 %** (AA battery, fresh). |
| Charging (07:84) | status 0x05, not supported (AA battery). |
| Sleep timer (07:83) | `01 2C` = **300 s** |
| Low-battery threshold (07:81) | `FF`: outside the usual 0x0C–0x3F range; treated as "not set". |
| DPI (04:85, size 7, arg `00`) | `00 06 40 06 40` = **1600 × 1600** |
| DPI stages (04:86, arg `01`) | `01 03 05`, then five 7-byte entries: 400, 800, 1600, 3200, 6400 (X = Y), stage IDs 1–5, **active 3**. |
| Polling rate (00:85) | `01` = **1000 Hz** |
| Mouse switched off | The dongle stays enumerated and answers every request, with any transaction ID, on the first GET with status **0x04** and the arguments zeroed. |
| Idle mouse | More than 5 minutes after the last capture (sleep timer 300 s) the dongle still answered every read with real values. Either the mouse was still awake or the request woke it; not yet told apart. |
| Tray | Battery appears in the tray, polled every 5 minutes. With the mouse switched off, the next poll keeps the last level and marks it stale: the icon is drawn faded and the tooltip says "(asleep)". |

## Naga X 1532:0096 (wired)

Capture: `fixtures/razer/naga-x/usb-0096.fcap`.

| Fact | Detail |
|---|---|
| Collection | Interface **MI_03**, collection `000C:0001` (consumer control). The other interfaces (mouse, keyboard) have no 91-byte feature report. |
| Transaction ID | **0x1F** for every read, including DPI stages (research suggested 0xFF for stages). |
| Timing | 2 ms between SET and GET is enough. |
| Firmware | 1.0; device mode normal. |
| DPI | 800 × 800; stages 400, 800, 1600, 3200, 6400, **active 2**. |
| Polling rate | 1000 Hz |

## DeathAdder Essential (2021) 1532:0098 (wired)

Capture: `fixtures/razer/deathadder-essential-2021/usb-0098.fcap`. The
product string is "Razer DeathAdder Essential"; only the PID tells it apart
from the original 006E.

| Fact | Detail |
|---|---|
| Collection | Interface MI_00, collection `0001:0002` (mouse). |
| Transaction ID | **0xFF** answers on the first try. |
| Timing | 2 ms between SET and GET is enough. |
| Firmware | 1.0; device mode normal. |
| DPI | 1600 × 1600 |
| DPI stages | Answered although research expected none: 400, 800, 1600, 3200, 6400, active 3. |
| Polling rate | 1000 Hz |

## Writing (Naga X, approved tests, 2026-11-27)

| Command | Arguments | Result |
|---|---|---|
| 04:06 set DPI stages | `01` (VARSTORE), active stage (1-based), count, then per stage `id x x y y 00 00` with **0-based** IDs, size `7 × count + 3` | status 2; GET 04:86 then reports the IDs 1-based and the new values |
| 04:05 set DPI | `01 xH xL yH yL 00 00` | status 2; GET 04:85 reports the new DPI |
| 00:05 set polling rate | `01` 1000 Hz, `02` 500 Hz, `08` 125 Hz | status 2; GET 00:85 reports the new rate |

- Every write was read back and matched.
- **VARSTORE persists:** after unplugging and replugging the Naga X, DPI stages, the current DPI and 500 Hz were still set.
- Restoring the first backup brought back 400/800/1600/3200/6400 (stage 2), 800 DPI and 1000 Hz.
- The device mode is never written; the policy forbids 00:04 and every command Feder does not know.
- Command layouts cross-checked with OpenNaga (MIT) and secbird (MIT/Apache-2.0); no code taken over.

## Lighting (2026-11-27)

| Command | Arguments | Observed |
|---|---|---|
| 0F:84 get brightness | `01 led 00` → arg 2 = level 0-255 | Naga X 0x01 and 0x11: 168; DeathAdder Essential (2021) 0x04: 168 |
| 0F:82 get effect | `01 led`, size 0x0C → `store led effect flags rate count r g b r g b` | Naga X: `00 01 03 01 28 00 …` (spectrum, flags 1, rate 0x28) on both zones; DeathAdder: `00 04 01 00 28 01 00 FF 00` (static green) |
| 0F:02 set effect | `01 led effect flags rate count colours…`, size 6 + 3 × count | Naga X: static `01 01 01 00 28 01 FF 00 00` and spectrum `01 01 03 01 28 00` written and read back unchanged |
| 0F:04 set brightness | `01 led level` | Naga X: 255 and 168 written and read back |

- Both mice answer the lighting commands with their usual transaction ID (0x1F, 0xFF);
  the 0x3F that research suggested for the DeathAdder is not needed for reads.
- The effect read (0F:82) uses the same layout as the write, so a backup restores effect,
  flags, rate and colours exactly.
- After unplugging and replugging the Naga X the written lighting was still set (VARSTORE).
- LEDs shine linearly: a pastel screen colour such as `FF 4D 4F` looks light pink. Feder
  gamma-corrects screen colours (exponent 2.2) before writing them.
- DeathAdder Essential (2021): logo brightness written (168 → 255 → 31) and read back with its
  usual transaction ID 0xFF.

## Button assignments (read-only, 2026-11-27)

Captures: `fixtures/razer/naga-x/usb-0096-buttons.fcap`,
`fixtures/razer/naga-v2-hyperspeed/dongle-00b4-buttons.fcap`.

| Command | Arguments | Observed |
|---|---|---|
| 02:84 control list | size 0x16 → `count, id…` | Naga X: 18 controls (`01 02 03 60 40…4B 09 0A`); Naga V2 HS: 21 (`01 02 03 34 35 0B 0C 40…4B 09 0A`) |
| 02:8C assignment | `bank id layer`, size 0x0A → `bank id status f0…f6` | bank 0 (active) equals bank 1 (stored) on both mice; HyperShift layer equals the normal layer (factory state) |

Factory functions (7 bytes):

| Control | Naga X | Naga V2 HyperSpeed |
|---|---|---|
| Side buttons 1–12 (`40`–`4B`) | `02 02 00 <usage>`: keys 1–0, `2D`, `2E` (on a German layout ß and ´) | `02 01 00 <usage>`: the same keys in the short form |
| DPI | `60`: `06 01 06` (cycle stages) | `0B`/`0C`: `06 01 01` / `06 01 02` (up/down) |
| Wheel tilt | – | `34`/`35`: `0E 01 68 00 14` / `0E 01 69 00 14` |
| Wheel, clicks | `01 01 09/0A`, `01 01 01/02/03` | the same |

Writing (`02:0C` to bank 1, HyperShift layer first, then the normal layer, then compare banks 0
and 1) follows OpenNaga's procedure verified on the Naga V2 HyperSpeed. First write with
Feder (2026-11-27): one assignment on the Naga V2 HyperSpeed through the dongle, read back from
bank 1 and bank 0, and it worked in use. Not yet tested: the HyperShift layer and whether an
assignment survives switching the mouse off and on.

## Still open

- Whether a battery query wakes a sleeping Naga V2 HyperSpeed (needs a test
  with the mouse untouched for longer than its sleep timer).
- Battery of the Naga V2 HyperSpeed over Bluetooth (068E:00B5).
- Behaviour with Razer Synapse and its filter drivers installed.
- Button assignments: HyperShift layer and persistence across power cycles (planned test:
  FF14 hotbars on the Naga V2 HyperSpeed, HyperShift on "DPI down", Ctrl layer).
