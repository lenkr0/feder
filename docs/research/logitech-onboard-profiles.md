# Research notes: Logitech onboard profiles (HID++ 2.0 feature 0x8100)

**Status:** desk research (2026-11-27). No read or write has been sent to our own mice for
this document. Facts confirmed on our units move to `docs/protocols/hidpp.md`.

Goal: change the DPI stages, the default DPI stage and the report rate of the PRO X SUPERLIGHT
("SL1", WPID 0x4093) and PRO X SUPERLIGHT 2 ("SL2", WPID 0x40A9) persistently by rewriting the
active onboard profile sector.

Confidence: **V** = verified in source code, or in a raw device log/dump that a source publishes
(the Source column names it); **I** = inferred; **U** = unknown (read it from our device).

## Sources and licenses

| Key | Source | Version | License | Use |
|---|---|---|---|---|
| LR | libratbag `src/hidpp20.c`, `src/hidpp20.h`, `src/driver-hidpp20.c`, `src/hidpp-generic.c`, `tools/hidpp20-reset.c`, `tools/hidpp20-dump-page.c`, `data/devices/*.device` | master @ `1aec93b2f81036014063fb8a9ac194a1c71bdec8` (2026-11-22) | MIT | facts; code may be ported with notice |
| LRPR | libratbag PR #1896 (head `1fec67f6`, closed, unmerged) and PR #1676 (head `30ffb475`, open, author tested on an SL2): `hidpp20.c` `union hidpp20_internal_profile_ext`, 0x8061 helpers | 2026-10 / 2026-01 | MIT repo, but unmerged | facts only (LICENSE-REVIEW before porting any of it) |
| LRI | libratbag issue #1572: raw `ratbagd --verbose=raw` logs of an SL2 and an SL2 DEX (comments by darix 2023-12-22, nathanrossi/ginzberg 2025-04) | – | – | facts (device captures) |
| S | Solaar `lib/logitech_receiver/hidpp20.py` (`OnboardProfiles`, `OnboardProfile`), `settings_templates.py` (`OnboardProfiles`, `ExtendedReportRate`), `notifications.py`, `common.py` (`crc16`) | master @ `e7304c4c451cc9bb4f206a914844525e67856a28` | GPL-2.0-or-later | facts only |
| SI | Solaar issue #3375 (G502 X profile area broken by a bad write), PR #3345 (format 7 review with an SL2 SE dump by a reviewer), PR #2243 | 2026-11 | GPL repo | facts only |
| J | jonanthann/reverselogitech `README.md`, `prox2.py`, `perfil.py` (SL2, firmware MPM 32.05, over the receiver) | `a4d6ad9cb9160f98cd8e66a24f3cda783f849637` | MIT | facts; may be adapted with notice |
| M | marco-vrinssen/logitech-onboard-memory `README.md` (SL2 DEX) | main, 2026-10 | MIT | facts |
| OM | OpenMouse-Project/mouse-protocol `docs/logitech-onboard-profiles.md`, commit `66c4042` (SL1 dump, issue #159) | main, 2026-11 | AGPL-3.0 | facts only. Parts are decompiled from Logitech's Onboard Memory Manager: we use only the hardware-observed facts (LICENSE-REVIEW) |
| F | Feder fixtures `fixtures/hidpp/pro-x-superlight*/…` | 2026-11-26/27 | ours | verified on our units |

There is no public Logitech specification for 0x8100. The lekensteyn.nl mirror of the HID++ PDFs
has no x8100 document (checked 2026-11-27).

> **Verified on our mice (2026-11-27):** fn 0, the directory format, the format-4 layout
> (SUPERLIGHT), the format-7 layout (SUPERLIGHT 2), the CRC and the write sequence; see
> `docs/protocols/hidpp.md`. **Correction:** on our SUPERLIGHT 2 (format 7) byte 1, not
> byte 0, is the wireless report rate; writing byte 0 left the LIGHTSPEED rate unchanged.
> The dissenting source (M) was right for this firmware.

## 1. What the two mice report

| Item | SL1 (4093) | SL2 (40A9) | Conf | Source |
|---|---|---|---|---|
| 0x8100 feature index on our unit | 0x08 | 0x0D | V | F |
| Profile mode (fn 2) | not read yet | `01` onboard | V (SL2) / U (SL1) | F |
| fn 0 info reply (params) | `01 04 01 05 01 05 10 00 FF 0A 04` (firmware MPM25.01_B0018) | `01 06 01 05 01 05 10 00 FF 0A 04` (early firmware); `01 07 …` from firmware with "BHOP mode" (2025-04, e.g. MPM 32.5.29) | V (third-party units) / U (ours) | OM `66c4042`; LRI log; SI #3345; LRPR comment |
| Decoded | memory model 1, **format 4**, macro format 1, 5 profiles, 1 ROM profile, 5 buttons, 16 sectors, **sector size 255** | same, but **format 6 or 7** | V (third-party) / U (ours) | same |
| Report-rate feature | 0x8060 (interval in ms) | 0x8061 (index), our mask `00 7F` = 125 Hz…8 kHz | V | F |
| DPI feature | 0x2201 | 0x2202 | V | F |

Our firmware versions decide the format. Read fn 0 on both units before anything else.

## 2. Feature 0x8100 functions

Request = function number in the high nibble of byte 3 (`fn << 4 | swid`). All multi-byte
integers in requests and replies are **big-endian**. Function names and report types follow LR
`hidpp20.c` (`CMD_ONBOARD_PROFILES_*`, `hidpp20_onboard_profiles_*`).

| fn | Name | Request params | Reply params | Conf | Source |
|---|---|---|---|---|---|
| 0 | getInfo | – (short report) | 16 bytes, see table below | V | LR `get_profiles_desc`, `struct hidpp20_onboard_profiles_info` |
| 1 | setMode | `[0]` 1 = onboard, 2 = host (0 = "no change" in LR's defines, not used) | – | V | LR `set_onboard_mode`; S `set_onboard_mode` |
| 2 | getMode | – | `[0]` mode | V | LR `get_onboard_mode`; F |
| 3 | setCurrentProfile | `[0..1]` sector (u16 BE): `00 01`…`00 05` user profile, `01 01` ROM profile | – | V | S `OnboardProfiles.rw_class.write`; LR `set_current_profile` sends `[0]=0, [1]=index+1`; J `definir_perfil` |
| 4 | getCurrentProfile | – | `[0..1]` sector (u16 BE) | V | S; J `perfil_ativo`; LRI log: fresh SL2 answers `01 01` (ROM profile active) |
| 5 | memoryRead | `[0..1]` sector, `[2..3]` byte offset (long report, 4 params) | `[0..15]` 16 bytes from that offset | V | LR `read_sector`; LRI log |
| 6 | memoryAddrWrite (write start) | `[0..1]` sector, `[2..3]` offset, `[4..5]` byte count | ack | V | LR `write_start` |
| 7 | memoryWrite (data) | `[0..15]` next 16 data bytes | ack | V | LR `write_data` |
| 8 | memoryWriteEnd | – (short report) | ack, or an error | V | LR `write_end` |
| 0xB | getCurrentDpiIndex | – | `[0]` index 0–4 of the active profile | V | LR `get_current_dpi_index` |
| 0xC | setCurrentDpiIndex | `[0]` index 0–4 (LR refuses > 4) | – | V | LR `set_current_dpi_index` |
| event 0 | profile activated | `[0..1]` sector | – | V | S `notifications.py` |
| event 1 | DPI stage changed (DPI button) | `[0]` stage index | – | V | S `notifications.py`; J: `11 01 0d 10 <level>` on SL2 (0x0D = our SL2 index) |

Unknown: functions 9 and 0xA (no source uses them). fn 3 persists the choice across power-off
(J, I). fn 0xC is a runtime selection; I found no source saying it persists (I).

### fn 0 reply layout (16 bytes)

| Byte | Field | Notes | Conf | Source |
|---|---|---|---|---|
| 0 | memory model | LR and S accept only 1 | V | LR `validate`; S `from_device` |
| 1 | profile format ID | LR master: 1–5; S: ≤ 5; SL2 reports 6 or 7 (supported only by unmerged LRPR / SI #3345) | V | LR, S, LRI |
| 2 | macro format | 1 | V | LR |
| 3 | profile count (user) | 5 on both | V | LR, LRI, OM |
| 4 | OOB profile count (ROM) | 1 on both | V | same |
| 5 | button count | 5 | V | same |
| 6 | sector count | 16: flash sectors `0x0000`–`0x000F` | V | same; S refuses writes to `sector >= sector_count` |
| 7–8 | sector size, u16 BE | **255** (`00 FF`) on both | V | LRI, OM, SI #3345 |
| 9 | mechanical layout | bits 0–1 = 2 → G-shift; bits 2–3 = 2 → DPI shift; both report `0x0A` | V | LR `allocate` |
| 10 | various info | bits 0–2: 1 corded, 2 wireless, 4 both; both report 4 | V | LR `allocate` |
| 11–15 | reserved | | V | LR struct |

### Reads near the sector end

- A read whose 16 bytes would run past `sector_size` fails with error 0x02. Read offsets `0, 16, …,
  224`, then the tail at `sector_size - 16` (239 for 255-byte sectors). Offsets need not be
  multiples of 16: the log shows a read at `0x00EF`. (V: LR `read_sector` comment, LR commit
  `8f88573a`; LRI log; M.)
- Reading a sector `>= sector_count` (for example `0x00FF`) fails with 0x02: `11 FF FF 0C 58 02`
  (V: LRI log).
- Reading an uninitialised user directory: older SL2 firmware returns all `FF`, while newer SL2
  firmware (and the G305) returns 0x02 (V: LRI log; LR `initialize` G305 comment; LRPR #1896).

### Writes

| Fact | Conf | Source |
|---|---|---|
| Sequence: fn 6 (sector, offset 0, count = sector_size) → fn 7 × ⌈size/16⌉ → fn 8. Every tool waits for each reply before sending the next request, with no extra delays. | V | LR `write_sector`; S `write_sector`; J `gravar_setor` |
| 255-byte sector = 16 data packets, the last one has 15 valid bytes. S and J pad it with `00`. LR sends 16 bytes from a 255-byte buffer, which reads 1 byte past the buffer. The firmware evidently ignores bytes past `count`. | V (code) / I (firmware) | LR, S, J |
| No tool writes partial sectors or offsets ≠ 0. OM says there is no partial write. Flash erases whole sectors (I). | I | LR commit `1857378a`; OM |
| fn 8 checks the CRC: writing a sector without a valid CRC returns error **0x04** (hardware error). | I (two observations) | J (macro sector); LR `tools/hidpp20-reset.c` comment "returns error 4 … expected" |
| fn 8 can also reject content: Solaar's rewrite of a G502 X directory returned **0x02**, and afterwards the profile area was unreadable or unwritable, even for Logitech's own tool. | V (report) | SI #3375 |
| Whether a rejected fn 8 leaves the old content, the new content or an erased sector is unknown. | U | – |
| Writes work in onboard mode (J) and in host mode (SI #3345 reviewer, OM probe on a disabled sector). | V (reports) | J, SI, OM |

### HID++ 2.0 error codes seen with 0x8100

`02` invalid argument (read past the end, sector out of range, rejected directory), `04` hardware
error (bad CRC at write end), `05` "Logitech internal" (reported for writes of an unsupported
field). Error frame: `[2]=FF, [3]=feature index, [4]=fn|swid, [5]=code` (V: LRI log).

## 3. Sector map

| Sector | Content | Conf | Source |
|---|---|---|---|
| `0x0000` | profile directory (flash), with its own CRC | V | LR `initialize`, `write_dict`; S `get_profile_headers` |
| `0x0001`–`0x0005` | user profiles (`profile_count` = 5) | V | LR, J |
| `0x0006`–`0x000F` | macro sectors (SL2). A macro sector needs a valid CRC; an empty one is all `FF` plus CRC. | V (SL2) / I (SL1) | J |
| `0x0100` | ROM directory (S reads it when the flash directory starts with `00000000` or `FFFFFFFF`) | V | S `get_profile_headers` |
| `0x0101`… | ROM profiles (`OOB count` = 1, so only `0x0101`). On the SL2 it is identical to the factory flash profile 1, but its CRC field is `FF FF` (invalid). LR reads ROM sectors without a CRC check. | V | LR `initialize`; LRI log; SI #3345; J |
| ≥ `0x0100` | ROM, never written by any tool. S refuses `sector >= sector_count`. | V | S, LR |

**Directory entry** (4 bytes): `[0..1]` sector (BE), `[2]` flag, `[3]` filler. The list ends at
the first entry whose sector is `FFFF`; the rest is `FF`, then the CRC.

| Writer | Entry filler `[3]` | Terminator | Source |
|---|---|---|---|
| G HUB / factory (SL2 SE, PRO X 3 Superstrike) | `FF` | `FF FF FF FF` | SI #3345 dump: `000101FF 000200FF 000300FF 000400FF 000500FF FFFFFFFF`; OM capture (CRC `0x4037`) |
| libratbag / Solaar | `00` | `FF FF 00 00` | LR `write_dict`; S `to_bytes` |

The meaning of the flag `[2]` is disputed: "enabled" (LR, S, J; J says the mouse refuses to
activate a slot whose flag is 0) versus "active" (OM, from the vendor tool). In the SL2 dump only
profile 1 has `01`. **Feder never writes the directory** (I/U).

**Active profile:** fn 4 returns a sector. `0x0001`–`0x0005` is a user profile; `0x0101` means the
mouse runs the ROM profile (a fresh SL2 with a blank directory does this, V: LRI log). LR master
takes only byte `[1]` as a 0-based index (bug); its `INDEX_OFFSET` quirk (G502 Hero, G502 Proteus
Spectrum, G604) subtracts 1. Neither SL1 nor SL2 has an LR data-file quirk. (V: LR
`get_current_profile`, `hidpp20.h`, `data/devices/logitech-g-pro-x-wireless-superlight.device`.)

**LR's handling of bad CRCs** (V: LR `hidpp20_onboard_profiles_initialize`, commits `72d74da2`,
`b31a8c53`):
- If the directory CRC is bad, LR ignores all user sectors and loads ROM profiles (`0x0101 + i`,
  or `0x0101` when there are fewer ROM profiles).
- If one profile CRC is bad, LR uses ROM for that slot only.
- On the next commit, LR writes every enabled slot plus the directory into flash. This is how LR
  "initialises" a blank mouse.

What the **firmware** does with a bad profile CRC is not documented. Blank directory → ROM profile
active (V: LRI). For one bad profile sector: U. LRPR #1896 and LRI (nt-slug) report SL2 firmware
that, with an unreadable user directory, ran in onboard mode **with no button mappings**. They
work around it by forcing host mode (V: report).

## 4. Profile sector layouts

Every sector is `sector_size` bytes (255 on both mice). The CRC always sits in the **last two
bytes** (253–254), whatever the struct in LR says. LR's format 1–5 struct puts `crc` at 254–255,
which is only right for 256-byte sectors. LR's code uses `sector_size - 2`.

### 4a. Formats 1–5 ("base v1"; SL1 = format 4 on MPM25.01, U for our unit)

Sources: LR `union hidpp20_internal_profile` and `parse_profile`/`write_profile`; S
`OnboardProfile.from_bytes`; OM tables and the SL1 dump from OM `66c4042`.

| Offset | Size | Field | Encoding | Conf |
|---|---|---|---|---|
| 0 | 1 | report rate | **interval in ms** (1 = 1000 Hz, 2 = 500, 4 = 250, 8 = 125); must be a bit of 0x8060 fn 0 (bit n = n+1 ms). LR reads `1000/max(1,b)` and writes `1000/hz`. SL1 factory value: `01`. | V |
| 1 | 1 | default DPI index | 0–4, stage used at power-on/profile load | V |
| 2 | 1 | shift ("switched") DPI index | 0–4 | V |
| 3–12 | 5 × 2 | DPI stages | **u16 little-endian**; `0x0000` = unused stage. The SL1 factory profile has only stage 0 = 800, stages 1–4 = `0000`. | V |
| 13–15 | 3 | profile colour RGB | | V |
| 16 | 1 | power mode | SL1 factory `FF` | V (S) |
| 17 | 1 | angle snapping | SL1 factory `00` | V (S) |
| 18–19 | 2 | write counter (u16 LE) | factory `FF FF`; no source shows G HUB maintaining it | V (S, OM) / I |
| 20–27 | 8 | reserved | `FF` | V |
| 28–29, 30–31 | 2 + 2 | power-save / power-off timeout (LE) | SL1 factory `FF FF` | V (S); unit I |
| 32–95 | 16 × 4 | buttons | `80 01 00 xx` mouse button mask BE, `80 02 mod key`, `80 03 cc cc`, `90 ff ?? pp` special, `00 …` macro, `FF FF FF FF` off | V |
| 96–159 | 16 × 4 | G-shift buttons | same | V |
| 160–207 | 48 | name | UTF-16LE (S, OM); all `FF` = default name. LR treats it as 8-bit `char`, which is wrong. | V |
| 208–251 | 4 × 11 | LED records (format 4: two x8070 records at 208/219, x8071 at 230/241 per OM) | | V |
| 252 | 1 | custom animation index (G502 X Plus, G705) / lighting flag | | V |
| 253–254 | 2 | CRC (BE) | | V |

### 4b. Formats 6 and 7 ("base v6"; SL2)

Sources: LRPR `union hidpp20_internal_profile_ext`, `parse_profile_ext`, `write_profile_ext`; the
full SL2 dumps in LRI (ROM `0x0101`, format 6) and SI #3345 (flash sector 1, format 7); OM; J; M.

| Offset | Size | Field | Encoding | Conf |
|---|---|---|---|---|
| 0 | 1 | **report rate, wireless (LIGHTSPEED)** | index: 0 = 125, 1 = 250, 2 = 500, 3 = 1000, 4 = 2000, 5 = 4000, 6 = 8000 Hz (same order as 0x8061) | V |
| 1 | 1 | **report rate, wired** | same index; the SL2 cable is limited to 1 kHz (index 3) | V / I (cap) |
| 2 | 1 | default DPI index | 0–4 | V |
| 3 | 1 | shift DPI index | 0–4 | V |
| 4–28 | 5 × 5 | DPI stages: `X lo, X hi, Y lo, Y hi, LOD` | X/Y **u16 little-endian**, LOD 1 low / 2 medium / 3 high; stage k at `4+5k`, LOD at `8+5k` | V |
| 29–32 | 4 | "dpi_delta" | factory `00 00 00 00` | I (OM, vendor naming) |
| 33 | 1 | power mode | factory `FF` | I (OM) |
| 34 | 1 | angle snapping | factory `00` | I (OM) |
| 35–36 | 2 | write counter | factory `FF FF` | I (OM) |
| 37 | 1 | format 7 only: bunny-hop time = ms ÷ 10, `00` off, `0A`–`64` = 100–1000 ms; factory `FF` | V (LRPR, OM captures) |
| 38–43 | 6 | reserved | `FF` | V |
| 44–45, 46–47 | 2 + 2 | power-save / power-off timeout, u16 LE seconds | factory `3C 00` (60), `2C 01` (300) | V (dump) / I (unit) |
| 48–111 | 16 × 4 | buttons | as format 1–5; factory: `80 01 00 01/02/04/08/10` | V |
| 112–159 | 12 × 4 | G-shift buttons | | V |
| 160–207 | 48 | name, UTF-16LE, all `FF` = default | | V |
| 208–251 | 4 × 11 | lighting records (vestigial on the SL2) | | V |
| 252 | 1 | lighting flag, factory `03` | | V |
| 253–254 | 2 | CRC (BE) | | V |

The bytes-0/1 assignment is settled by three independent observations, plus one dissenting
source:
- An SL2 DEX set to 2000 Hz wireless in G HUB stores `04 03` (LRI, ginzberg capture).
- OM's G HUB diffs: "wireless 8000→1000" changes byte 0 from `06` to `03`; "wired → 250" changes
  byte 1 from `03` to `01`.
- J measured that writing only byte 1 does not change the radio rate.
- M labels byte 0 "wired". It is the outlier. Verify on our SL2 (section 8, Q5).

**Unused DPI stages:** X = Y = 0. The LOD byte varies: G HUB on the DEX left `02` (`00 00 00 00
02`, LRI), while OM's vendor code and J zero all five bytes (`00` = unused). Stages are stored
contiguously from stage 0 in every dump (I: keep them contiguous). DPI values must be legal for the
sensor: on SL2 the 0x2202 range list (for example 1000–2000 in steps of 10; our unit reports up to
44000); on SL1 the 0x2201 list (U: read it). G HUB's UI is limited to 100–32000 in steps of 50 on
the SL2 (OM).

## 5. CRC

| Parameter | Value | Conf | Source |
|---|---|---|---|
| Algorithm | CRC-16/CCITT-FALSE (reveng name CRC-16/IBM-3740) | V | LR `hidpp_crc_ccitt` (`src/hidpp-generic.c`, seed `0xFFFF`); S `common.crc16`; OM; J |
| Polynomial / init / refin / refout / xorout | `0x1021` / `0xFFFF` / no / no / `0x0000` | V | same |
| Input | bytes `[0, sector_size - 2)` = 253 bytes | V | LR `is_sector_valid`, `write_sector` |
| Storage | bytes `sector_size-2`, `sector_size-1`, **big-endian** (high byte first) | V | LR `set_unaligned_be_u16`; dumps |

Test vectors. Each one I computed myself with an independent bitwise implementation:

| Input | CRC | Cross-check |
|---|---|---|
| ASCII `123456789` | `0x29B1` | standard CCITT-FALSE check value |
| 253 × `FF` (blank sector) | `0xB92A` | LRI log line `Invalid CRC (ffff != b92a)` on a blank SL2 directory |
| SL2 directory `00 01 01 FF 00 02 00 FF 00 03 00 FF 00 04 00 FF 00 05 00 FF`, then `FF` up to byte 252 | `0x4037` | OM's G HUB capture of the same directory |
| SL2 SE factory flash sector 1 (format 7, dump below) | `0x84DB` | stored `84 DB` in the SI #3345 dump |
| SL1 factory sector 1 (format 4, dump below) | `0xDD75` | stored `DD 75` in OM `66c4042` |

The dumps behind the last two rows come from a GPL issue thread and an AGPL test file, so they
are not reproduced here. Feder's unit tests use read-only captures of our own mice instead.

## 6. How libratbag commits a change (LR master)

`hidpp20drv_commit` (driver-hidpp20.c) → `hidpp20_onboard_profiles_commit` (hidpp20.c):

1. For each dirty profile it updates only the in-memory struct: report rate, `dpi[]`,
   `default_dpi`, buttons, LEDs.
2. It copies the `enabled` flags into the struct.
3. For **every enabled profile**, `write_profile` builds a sector **from scratch**: it fills the
   sector with `FF`, sets the known fields, computes the CRC and calls `write_sector` for sector
   `index + 1` (fn 6, then fn 7 × 16, then fn 8). If no profile is enabled, it enables and writes
   profile 0.
4. It **always rewrites the directory** (`write_dict`, sector 0, LR filler style).
5. For the active profile, it calls fn 0xC with the active resolution index.

What LR does **not** do: no read-back or verification, no re-selection of the profile (fn 3), no
mode toggle, no backup. On probe, `hidpp20_onboard_profiles_allocate` **switches the mouse to
onboard mode** (fn 1) if it is not already there. `set_active_profile` → fn 3 with `index + 1`.

The rebuild is lossy, so **do not port `write_profile`**:
- Format 1–5 bytes 13–27 (colour, power mode, angle snapping, write counter, reserved) become
  `FF`. Angle snapping changes from `00` to `FF`.
- The G-shift layer is erased.
- Buttons past `button_count` are erased.
- The alternate LED records are overwritten with the normal ones.
- The UTF-16 name is written as 8-bit text.

Other tools:
- **S** builds the sector from its decoded model too. `write_sector` skips the write when bytes
  `[0..n-2)` are unchanged (wear protection) and does not verify.
- **J** reads the sector, checks its CRC and saves a backup. It then patches only the target bytes,
  recomputes the CRC and writes. It reads back and compares every byte; on failure it rewrites the
  original. Finally it sends **fn 3 with the written sector to reload it** and restores the
  previously active profile with fn 3.
- **OM** captured G HUB's reset: it writes sectors 1–5, then the directory, then
  `setCurrentProfile 00 01`.

Port only the transport sequence and the CRC (both trivial; LR is MIT, so note it in
`THIRD_PARTY.md` if code is taken). Feder's editor must be **read-modify-write that preserves every
byte it does not own** (J's approach).

## 7. Risks and safeguards

| Risk | Evidence | Safeguard |
|---|---|---|
| Wrong layout for the format ID (for example format-7 offsets on a format-4 SL1) | Format IDs differ by firmware: SL1 4; SL2 6 or 7 (OM, LRI) | Key layouts strictly on fn 0 `[1]`. Allow writes only for format IDs whose decode matches the live 0x2201/0x2202 and 0x8060/0x8061 values; otherwise read-only. |
| Corrupt directory makes the whole profile area unusable | SI #3375 (G502 X, even Logitech's tool could not recover it) | Never write sector 0, sectors ≥ `sector_count` or ROM sectors. Write only the active user sector, and only if it is listed in a CRC-valid directory. |
| Bad CRC or half-written sector (link drop, sleep, battery) | fn 8 checks the CRC (J, LR reset tool); wireless sleep after about 60 s (M) | Wake the mouse first and keep the write window short (≈18 requests). Refuse below a battery threshold (our SL2 was at 14–16 %, F) unless charging. Prefer the cable if it is available. |
| Mouse runs from ROM or has dead buttons after a failed write | Blank directory → ROM `0x0101` (LRI). Some SL2 firmware runs onboard with empty button maps (LRPR #1896, LRI) | Restore path: rewrite the backup sector. If that fails, fn 1 = 2 (host mode) keeps the mouse usable until G HUB or a later retry repairs it. |
| Lossy rebuild changes unrelated fields | §6 | Patch bytes in place; diff old against new and show the diff in the `WritePlan`. |
| Firmware rejects a value (DPI outside the range, rate not in the mask, LOD) | error 0x05 for a format-7 LOD write on an SL1 (OM); 0x02 for invalid content (SI) | Validate DPI against the 0x2201/0x2202 lists, rates against the 0x8060/0x8061 masks, indices < stage count, stages non-zero and contiguous. |
| Flash wear | Whole-sector erase per save (OM). Endurance unknown; typical MCU flash 10k–100k cycles (I) | Explicit "Apply" only, skip when unchanged, one write per apply, never on connect or startup, rate-limit in the driver. |
| G HUB or Options+ rewrites profiles; concurrent HID++ writers | OM ("G HUB starting" switches back to onboard and reloads); `logi_lamparray_service` present (F) | Detect G HUB (planned). Use one outstanding request and our own swid; re-read before writing. |
| Values not applied until reload | J re-selects with fn 3. LR does not. SI #3345: values appeared after switching to onboard mode with profile 1. | After the write, read the live DPI/rate. If unchanged, send fn 3 with the same sector, then re-check. |
| LR `INDEX_OFFSET` confusion | §3 | Treat fn 4 as a u16 sector, never as an index. |

No libratbag data file or code path special-cases the G Pro or Superlight (searched LR master).
The SL1 data file only lists `usb:046d:4093;usb:046d:c094`. SL2 has no data file in master. LR
only lists 0x8060 rates 125/250/500/1000 (`read_report_rate_8060`). 0x8061 and 0x2202 exist only
in LRPR.

## 8. Plan: change only DPI stages, default stage and report rate

All values are BE in HID++ frames and LE inside the profile. Frames below use swid `C` (config
GUI) and `IDX` = the 0x8100 feature index (SL1 `08`, SL2 `0D` on our units).

**Pre-flight (read-only):**
1. Ping the mouse and read fn 0. Require: memory model 1, format ∈ {4} for SL1 or {6, 7} for SL2,
   `sector_size` ≥ 32, `sector_count` ≥ 2. Otherwise refuse.
2. Read fn 2 (mode) and fn 4 (active sector `A`). Require mode = 1 and `1 ≤ A < sector_count`;
   with `A = 0x0101` (ROM), refuse.
3. Read sector 0 and check its CRC. Require an entry for `A`; if its flag is 0, refuse.
4. Read sector `A` (`11 01 IDX 5C AA AA OO OO …` for offsets 0…224 and 239) and check the CRC.
   Re-read on a mismatch; if it still does not match, refuse.
5. Cross-check the decode against the live values: DPI from 0x2201 fn 2 or 0x2202 fn 5, the
   current index from fn 0xB, and the rate from 0x8060 fn 1 or 0x8061 fn 2. On a mismatch, refuse
   (wrong layout).
6. Read firmware (0x0003 fn 1) and battery (0x1004).

**Backup:** store fn 0 info, the mode, `A`, fn 0xB, firmware version, and the raw bytes of sectors
0 and `A` (255 bytes each, including CRC) in `%APPDATA%\Feder\backups\<device>-<time>.toml`. Write
the file before any device write and keep it.

**Build:** copy sector `A` and patch only:
- SL1 (format 4): byte 0 = interval in ms; byte 1 = default index; bytes 3–12 = stages (u16 LE,
  `0000` for unused).
- SL2 (format 6/7): byte 0 = wireless index; byte 1 = wired index, set to `min(requested, wired
  max)` (G HUB pattern `04 03`); byte 2 = default index; stage k = X, Y (LE), LOD kept. A newly
  used stage copies stage 0's LOD (or `02` if that is 0). A removed stage becomes `00 00 00 00 00`.
- Leave everything else byte-identical. Recompute the CRC over bytes 0–252 and store it BE at
  253–254. If the result equals the original, stop (nothing to write).

**Confirm:** the `WritePlan` shows the sector, the old and new bytes of each changed field, the old
and new CRC, the 18 frames and the restore path. The user agrees.

**Write:**
1. `11 01 IDX 6C AA AA 00 00 00 FF` (fn 6, count 255)
2. 16 × `11 01 IDX 7C <16 bytes>`; the last packet carries bytes 240–254 plus `00`
3. `10 01 IDX 8C 00 00 00` (fn 8)

Wait for each reply; error 0x04 means CRC rejected. On any error or timeout, go to restore.

**Verify:** re-read sector `A` and compare all 255 bytes with the built image.

**Apply:** read the live DPI and rate. If they are unchanged, send fn 3 `10 01 IDX 3C AA AA 00`,
then re-read and expect the new default DPI and rate. Restore the previous stage with fn 0xC only
if the user wants it.

**Restore:** run the same write sequence with the backup image of sector `A`, which is
byte-identical and includes its original CRC. Then verify by reading back and send fn 3 `A`. If the
device rejects writes, switch to host mode (fn 1 = 2) so the mouse stays usable, and tell the user
to reconnect G HUB or retry.

## 9. Open questions for our devices

Read-only (allowed any time):
1. fn 0 on both: format ID (SL1 4? SL2 6 or 7?), sector size, sector count, profile and ROM counts.
2. fn 2 on SL1, and fn 4 on both. Is a user sector active, or ROM `0x0101`?
3. Sector 0: entries, filler `FF` or `00`, which flags are set, CRC valid?
4. Active sector: CRC valid? Do bytes 0–3 and the DPI table match the live 0x2201/0x2202 and
   0x8060/0x8061 values?
5. SL2: which of bytes 0 and 1 matches 0x8061 fn 2 over the receiver? What do 0x8061 fn 0 with
   param 0 (wired) and 1 (wireless) return (per-link masks per LRPR)?
6. ROM `0x0100`/`0x0101` content, and whether its CRC is `FFFF` as on other SL2s.
7. DPI lists on SL1 (0x2201 fn 1); fn 0xB values; 0x8100 events when the SL2 DPI button is pressed.
8. Firmware versions, to tie format IDs to firmware.

Write-side (only with explicit user consent, after a backup):
9. Does fn 8 reject a bad CRC with 0x04, and what does the sector hold afterwards? Test this only
   on an unused or disabled sector, as OM's probe did.
10. Does the mouse apply a rewritten active profile without fn 3? Does fn 3 reset the current DPI
    stage?
11. Duration of a 255-byte write over the receiver; behaviour if the mouse sleeps mid-write.
12. Does the change survive a power cycle and a receiver re-plug? Does G HUB or the lamparray
    service overwrite it?
