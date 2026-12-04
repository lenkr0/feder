# Testen am echten Gerät

Entwickelt wird auf einem Entwicklungsrechner (per RDP); die Geräte hängen
normalerweise am Hauptrechner. Es gibt zwei Wege, ein Gerät zu testen.

## Weg A: Gerät am Entwicklungsrechner

Dongle umstecken bzw. Bluetooth-Gerät koppeln, dann direkt testen. Schnell
und nötig für alles, was über Lesen hinausgeht (ab Phase 6).

## Weg B: Mitschnitt am Hauptrechner

`feder-probe.exe` braucht keine Installation und kein Rust. Am Hauptrechner:

```powershell
.\feder-probe.exe list
.\feder-probe.exe report 046D:C54D
```

- `list` zeigt alle HID-Schnittstellen (ohne Seriennummern).
- `report VID:PID` schickt nur lesende Anfragen, schreibt einen Mitschnitt
  (`.fcap`) und einen Markdown-Bericht (`.md`). Beide Dateien sind bereinigt
  und können weitergegeben werden.
- Schlafende Funkgeräte vorher kurz bewegen bzw. einschalten.

Die `.fcap`-Datei kommt nach `fixtures/<familie>/<gerät>/` und treibt dort die
Replay-Tests.

## Checkliste pro Phase

| Phase | Gerät | Weg | Was wird geprüft |
|---|---|---|---|
| 2 | PRO X SUPERLIGHT (Empfänger C547) | A | Mitschnitt wach und schlafend, Replay, Bereinigung — **erledigt 2026-11-26** |
| 3 | EarFun Free Pro 3, MOMENTUM 4 | A | Akku über Windows, Verbindungswechsel — **erledigt 2026-11-27** (inkl. sofortiger Akku-Events, siehe `docs/protocols/bluetooth.md`) |
| 4 | PRO X SUPERLIGHT 2 (C54D), MX Keys S (Bolt C548 und Bluetooth) | A | Feature-Tabellen, Akku-Events, DPI/Polling lesen — **erledigt 2026-11-27** für Bolt; MX Keys S direkt per Bluetooth noch offen |
| 5 | Naga V2 HyperSpeed (Dongle), Naga X, DeathAdder Essential | A oder B | Feature-Reports, Akku, DPI/Polling lesen — **erledigt 2026-11-27** (DeathAdder Essential 2021; siehe `docs/protocols/razer.md`); Naga V2 HS per Bluetooth noch offen |
| 6 | Naga X, PRO X SUPERLIGHT (C547), PRO X SUPERLIGHT 2 (C54D) | A | Schreiben mit Bestätigung, Rücklesen, Dauerhaftigkeit (Ab-/Anstecken bzw. Aus/Ein), Rückgängig und Ursprungszustand — **erledigt 2026-11-27** (SUPERLIGHT 2: Funk-Rate liegt in Byte 1; Beleuchtung an der Naga X inkl. Ab-/Anstecken und Ursprungszustand) |
| 7 | Naga V2 HyperSpeed (Dongle), Naga X | A | Tastenliste und Belegungen lesen — **erledigt 2026-11-27**; erste Belegung an der Naga V2 HS geschrieben und geprüft (2026-11-27); noch offen: Seitentasten 1–12, HyperShift auf „DPI runter“, HyperShift-Ebene mit Strg. Prüfen ohne Spiel im Browser: Seitentaste 1 tippt „1“, HyperShift + Seitentaste 1 = Strg+1 (erster Tab); danach Maus aus/ein |
| 8 | MX Keys S (Bolt C548) | A | Beleuchtung und F-Tasten lesen (inkl. Fn+Esc und Helligkeitstaste), Schreiben (feste Stufe 8, F1–F12 auf Kanal 1), Aus/Ein, Ursprungszustand — **erledigt 2026-11-27**; schlafende Tastatur steht im Fenster und wird nach dem Aufwachen von selbst gelesen (2026-11-27). MCHOSE GX87 per Kabel: Keymap lesen, Fn+P → Rechner schreiben, Ab-/Anstecken, Rückgängig — **erledigt 2026-12-04**; Beleuchtung: Rot schreiben, Ab-/Anstecken, Rückgängig — **erledigt 2026-12-04**; VIA-JSON-Import (Community-Definition der GX87 über den Dateidialog) und Entfernen — **erledigt 2026-12-04** |
| – | Updater (ohne Gerät) | – | Lokaler Server mit signierter 0.1.1: Tray findet sie, Menü und Fenster bieten sie an, Installieren ersetzt die exe-Dateien im Testordner, startet Tray und Fenster neu, *.old werden beim nächsten Start entfernt (siehe `docs/updates.md`) |
