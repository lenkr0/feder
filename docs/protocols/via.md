# VIA keyboards: confirmed facts

Facts confirmed on real devices. Desk research and sources: `docs/research/via-mchose.md`.

## MCHOSE GX87 on a USB cable (2026-11-27)

Capture (read-only): `fixtures/via/mchose-gx87/cable.fcap`, recorded with `feder-probe capture
FFFE:006F:1`. Windows 11 (build 26100), no MCHOSE software running.

| Fact | Detail |
|---|---|
| USB | `FFFE:006F`, release 0x0107, product string "MCHOSE GX87" |
| Interfaces | mi_00 keyboard, mouse and consumer collections; **mi_01 `FF60:0061` 33/33 bytes = VIA**; mi_02 `FF31:0074` 33/33 bytes (vendor, unknown, not used) |
| Protocol version | 0x01 → `00 0C` = **12** (QMK keycode numbering of 2023, keyboard value 0x06 not asked) |
| Keyboard values | 0x04 firmware version `00 00 00 00`; 0x02 layout options `00 00 00 00` |
| Layers | 0x11 → 4 |
| Macros | 0x0C → 16 macros, 0x0D → buffer of 1146 bytes (contents not read: they may hold typed text) |
| Matrix | 6 rows × 18 columns (from the community definition); the keymap buffer (0x12, 28-byte blocks, 864 bytes) reads as a plausible ANSI TKL layout, column 17 is empty in all layers |
| RGB matrix | custom channel 3: 0x01 brightness `87` (135), 0x02 effect `01`, 0x03 speed `33` (51), 0x04 colour `47 01` (hue 71, saturation 1) |

### Factory keymap

| Layer | Content |
|---|---|
| 0 | Windows: ANSI TKL. Row 0 column 13 (between F12 and Print Screen in the matrix) holds `0807` = Win+D. Right Alt, Fn (`5221` = MO(1)), Menu, right Ctrl. |
| 1 | Windows Fn: F1/F2 brightness down/up (`00BE`/`00BD`), F3 Win+Tab (`082B`), F4 My Computer, F5 search, F6 Win+Shift+S (`0A16`), F7-F12 media and volume. **Esc = `7C03` (QK_CLEAR_EEPROM)**. Q/W/E/R = keyboard-specific `7E03`/`7E00`/`7E01`/`7E02` (connection keys per the community definition: 2.4 GHz and Bluetooth 1-3). A = `5202` = TO(2) (Mac mode). Further `7E05`, `7E06`, `7E0B`, `7E0D`, `7E11`, `7E12` (meaning unknown), `700B` on the Windows key (probably the GUI lock, unverified), RGB keys `7821`/`7823`/`7827`-`782A`. Everything else `0001` (transparent). |
| 2 | Mac: like layer 0 with Ctrl, Option, Command swapped and media keys on F1-F12 (F6 = Cmd+Shift+3 `0A20`, column 13 = F13); Fn = `5223` = MO(3) |
| 3 | Mac Fn: F1-F12, Esc = `7C03`, S = `5200` = TO(0) (Windows mode), the same connection and RGB keys as layer 1 |

## MCHOSE GX87: keymap write (2026-12-04)

Approved by the user and written from the configuration window.

| Step | Detail |
|---|---|
| Write | 0x05 set keycode `05 01 02 0A 00 B2` (layer 1 "Windows + Fn", row 2, column 10 = P, keycode 0x00B2 = calculator). The reply repeats the request bytes. |
| Read back | The keymap buffer (0x12) held 0x00B2 at byte offset 0x0134 right after the write. |
| Effect | Fn+P opened the Windows calculator, also after unplugging and plugging in the keyboard (stored in EEPROM). |
| Undo | "Letzte Änderung rückgängig" wrote `05 01 02 0A 00 01` (transparent). A read-only capture afterwards matched the factory capture byte for byte. |
| Keycode numbers | 0x00B2 (calculator, protocol 12) confirmed by pressing the key; the other numbers in the factory keymap follow QMK's protocol-12 tables and are not yet confirmed one by one. |

## MCHOSE GX87: RGB lighting write (2026-12-04)

Approved by the user and written from the configuration window. Effect numbers 0-18 and the
brightness range 0-200 come from the community definition (see `docs/research/via-mchose.md`).

| Step | Detail |
|---|---|
| Read | 0x08 custom get on channel 3: value 1 brightness, 2 effect, 3 speed (one byte each at reply byte 3), 4 colour (hue, saturation at bytes 3-4). Factory: brightness 135, effect 1 (solid colour), speed 51, hue 71, saturation 1 = white. |
| Write | 0x07 custom set `07 03 04 00 FF` (colour: hue 0, saturation 255) changed the keys to red at once; 0x09 custom save `09 03` stored it. Both replies repeat the request bytes. |
| Effect | The keyboard stayed red after unplugging and plugging it in. |
| Read back | Hue 0, saturation 255 right after the write. |
| Undo | "Letzte Änderung rückgängig" wrote `07 03 04 47 01` and `09 03`; the keyboard was white again, and a read-only capture afterwards matched the factory capture byte for byte (keymap and lighting). |
