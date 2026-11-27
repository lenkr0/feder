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

Capture: `fixtures/razer/naga-v2-hyperspeed/dongle-00b4.fcap` (mouse awake).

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
| Tray | Battery appears in the tray, polled every 5 minutes. |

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

## Still open

- What the dongle answers while the Naga V2 HyperSpeed sleeps (research:
  status 0x04), and whether a battery query wakes the mouse.
- Battery of the Naga V2 HyperSpeed over Bluetooth (068E:00B5).
- Behaviour with Razer Synapse and its filter drivers installed.
- Lighting (txid 0x3F on the DeathAdder Essential), button assignments and
  onboard storage: read-only probing of these follows in later phases.
