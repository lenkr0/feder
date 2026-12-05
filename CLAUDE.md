# Feder – Projektleitfaden

Federleichter Peripherie-Manager für Windows, geschrieben in Rust. Feder konfiguriert Mäuse,
Tastaturen und Kopfhörer und zeigt den Akkustand aller Geräte im Infobereich der Taskleiste.
Er soll eine schlanke Alternative zu Logitech G HUB, Logi Options+ und Razer Synapse sein.
Nutzer sind der Projektinhaber und sein Freundeskreis; das Repo ist öffentlich auf GitHub.

Detailplanung, Crate-Auswahl und offene Risiken stehen in [docs/PLAN.md](docs/PLAN.md).
Änderungen an Architektur oder Crate-Struktur erst nach Freigabe durch den Nutzer.

## Oberstes Ziel: minimaler Ressourcenverbrauch

- Der Daemon `feder-tray` bleibt im Leerlauf unter ~5 MB RAM bei praktisch 0 % CPU.
- Er arbeitet event-getrieben: Geräte-An/Abmeldung über Windows-Notifications,
  HID++-Akku-Notifications. Wo Polling unvermeidbar ist, höchstens alle paar Minuten.
- Im Daemon gibt es keine Async-Runtime, solange sie nicht zwingend nötig ist.
  Abhängigkeiten bleiben minimal, und jede neue Abhängigkeit des Daemons wird begründet.
- Bluetooth-Steuerkanäle (Sennheiser, EarFun) sind nur offen, solange das Konfig-Fenster offen ist.
- Release-Profil: LTO, `opt-level`, `panic = "abort"`, `strip`.
- **RAM-Messung für jeden Phasenbericht:** Release-Build, 10 Minuten Leerlauf mit allen
  verfügbaren Geräten, danach privater Arbeitssatz (Task-Manager-Spalte „Arbeitsspeicher“),
  Arbeitssatz und Private Bytes angeben.

## Sicherheitsregeln für Geräte

- Lesen ist jederzeit erlaubt.
- **Vor jedem Schreibzugriff auf ein Gerät** (EEPROM/Flash, Onboard-Profile, Keymap,
  Gerätemodus, DPI, Polling-Rate, Beleuchtung, Tastenbelegung) den Nutzer fragen und erklären,
  was genau geschrieben wird (Befehl, Bytes, Auswirkung, Rückweg).
- Vorher immer die aktuelle Konfiguration sichern, damit man zurücksetzen kann.
- Razer-Gerätemodus (Driver- vs. Normal-Mode): den ursprünglichen Modus merken und
  wiederherstellen. Bei diesem Modus gibt es bekannte Probleme mit Tasten, die nicht mehr reagieren.
- Für MX Keys S keine Smart Actions oder Makros, die Tastendrücke mitlesen müssten.

## Lizenz und Referenzen

- OpenRazer und Solaar stehen unter GPL, Gadgetbridge unter AGPL. **Keinen Code daraus
  übersetzen.** Die Protokolle werden anhand von Dokumentation und eigenen Mitschnitten
  neu implementiert.
- Jede Stelle mit unsicherer Herkunft oder Lizenzfrage wird im Code mit
  `// LICENSE-REVIEW: <Grund>` markiert und dem Nutzer gemeldet, damit er bewusst entscheidet.
- Protokolldetails aus der Recherche gelten als unverifiziert, bis sie am echten Gerät
  bestätigt sind. Bestätigte Fakten kommen mit Quelle nach `docs/protocols/<familie>.md`.
- **Projektlizenz: GPL-3.0-or-later** (entschieden 2026-11-25). Neue Abhängigkeiten müssen damit
  kompatibel sein. Linux-Kernel-Code (GPL-2.0-only) und AGPL-Quellen liefern weiterhin nur Fakten.
- Code aus permissiv lizenzierten Referenzen (z. B. libratbag, OpenLogi, OpenNaga, secbird,
  momentumctl) darf mit Herkunfts- und Lizenzhinweis übernommen werden; jede Übernahme wird
  in `THIRD_PARTY.md` vermerkt.

## Architektur (Cargo-Workspace)

| Crate          | Aufgabe |
|----------------|---------|
| `feder-core`   | Plattformunabhängig: Gerätemodell, Capabilities, `DeviceBackend`-Trait, Registry, Gerätedatenbank, Mock-Backend, Record/Replay für Mitschnitte |
| `feder-win`    | Win32-Schicht für Gerätezugriff und Systemdienste: HID-I/O, PnP-Notifications, DevQuery, RFCOMM, Registry, Autostart |
| `feder-hidpp`  | Logitech HID++ 2.0 (alle Logitech-Geräte), Feature-Discovery statt hart codierter Indizes |
| `feder-razer`  | Razer-HID-Protokoll (alle Razer-Mäuse) |
| `feder-via`    | VIA Raw HID (Tastaturen) |
| `feder-bt`     | Bluetooth: Akku über Windows-PnP-Property, Steuerprotokolle Sennheiser und EarFun |
| `feder-tray`   | Immer laufender Daemon: nur Win32, kein GUI-Framework |
| `feder-config` | Separate GUI-Exe (Slint), nur bei Bedarf gestartet, beendet sich beim Schließen |
| `feder-probe`  | Konsolen-Werkzeug: Geräteliste, Mitschnitte (nur lesend), Report für „Neues Gerät“ |
| `feder-setup`  | Setup-Exe (Slint) für die Installation pro Benutzer ohne Admin-Rechte; ohne angehängte Dateien ist sie das Deinstallationsprogramm |

Technische Grundentscheidungen (Begründung in `docs/PLAN.md`):
- Win32 über `windows-sys` 0.61 (festgepinnt). Kein WinRT im Daemon. Nur `feder-setup` nutzt
  zusätzlich das `windows`-Crate (COM für Verknüpfungen und den Ordnerdialog).
- Tray und HID-Schicht sind eigene Implementierungen; `tray-icon` und `hidapi` werden nicht verwendet.
- Weder Daemon noch GUI nutzen eine Async-Runtime.
- Protokoll-Crates arbeiten nur gegen die Traits `HidTransport` und `ByteStream`, damit sie per Replay testbar sind.
- Daemon und `feder-probe` sprechen Geräte nur über den `ReadOnly`-Transport an.
- Schreiben läuft immer über `WritePlan` → Bestätigung → Backup → Ausführen → Rücklesen.
- Die GUI soll schön und modern aussehen: im Stil von shadcn/ui (neutrale Zinc-Töne, Schrift Inter),
  eigene Titelleiste, Hell-/Dunkelmodus nach System und in den Einstellungen umschaltbar.

- **Gerätedatenbank:** Gerätedefinitionen (VID/PID, Name, Protokollfamilie, Capabilities,
  Eigenheiten) sind Daten im TOML-Format, die beim Build eingebettet werden. Pro Gerät gibt es
  keinen eigenen Code. Ein neues Gerät einer bekannten Familie braucht idealerweise nur einen Eintrag.
- **Konfig-GUI:** wird aus den Capabilities generiert und zeigt nur, was das Gerät kann.
- **Tray:** dynamisch gerenderte Icons mit Prozentzahl, Tooltip mit allen Geräten, Warnung bei
  niedrigem Akku, Rechtsklick-Menü (Konfiguration öffnen, Autostart, Beenden). Kabelgebundene
  Geräte ohne Akku erscheinen nicht im Tray. Bei Kopfhörern wird immer der gerade verbundene angezeigt.
- **Einstellungen:** TOML in `%APPDATA%\Feder\`.
- Läuft Synapse, G HUB oder Options+ parallel, wird das erkannt und klar auf Konflikte hingewiesen.

## Testen

- Neue Funktionen immer am echten Gerät testen; alle Geräte stehen beim Nutzer zu Hause.
- **Testaufbau:** Claude arbeitet auf einem separaten Entwicklungsrechner, den der Nutzer per RDP
  bedient. Die Geräte hängen normalerweise am Hauptrechner des Nutzers. Claude sagt rechtzeitig an,
  welches Gerät an den Entwicklungsrechner umgesteckt bzw. dort gekoppelt werden soll, und geht nie
  davon aus, dass ein Gerät angeschlossen ist. Alternativ läuft das Mitschnitt-Werkzeug am
  Hauptrechner, und der Nutzer liefert die Mitschnitt-Datei.
- Ein Mitschnitt-Werkzeug zeichnet den HID-Verkehr eines Geräts auf (nur lesende Abfragen).
  Die Mitschnitte liegen in `fixtures/` und treiben das Replay-Backend für automatisierte
  Tests, denn die GitHub-Runner haben keine Hardware.
- **Seriennummern und andere eindeutige Kennungen** (auch Bluetooth-Adressen und Geräte-Instanzpfade)
  vor dem Committen kürzen oder entfernen, denn das Repo ist öffentlich.

Prüfbefehle, die vor jedem Commit und am Ende jeder Phase grün sein müssen:

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## GitHub und Weitergabe

- **Vor dem Anlegen des Repos, vor dem Öffentlichmachen und vor dem ersten Push den Nutzer fragen.**
- Verteilt werden ein Setup (`Feder-Setup-<version>.exe`, Installation pro Benutzer ohne
  Admin-Rechte, Startmenü, „Installierte Apps“) und ein portables ZIP.
- CI bei jedem Push/PR auf `windows-latest`: fmt, clippy `-D warnings`, test (mit Replay-Fixtures)
  und ein stiller Installationstest des Setups (`scripts/installer-test.ps1`).
- Release-Workflow bei Tag `v*`: Release-Build, GitHub Release mit Changelog und **genau drei
  Dateien**: Setup, portables ZIP, signierte `update.txt`. Keine einzelnen Exes, keine
  Prüfsummendatei (GitHub zeigt die SHA-256 je Datei); die Release-Seite soll übersichtlich bleiben.
- Der Updater lädt das Setup und startet es mit `--update`; es aktualisiert installierte Kopien
  vollständig und portable nur in ihren Dateien.
- README auf Deutsch und Englisch mit Download-Link, Gerätetabelle, Hinweis auf die
  SmartScreen-Warnung und dem Hinweis, Synapse/G HUB/Options+ vorher zu beenden.
- Issue-Vorlagen: Bug-Report und „Neues Gerät unterstützen“ (mit Report aus dem Mitschnitt-Werkzeug).
- Semantic Versioning, `CHANGELOG.md`, kleine und verständliche Commits.
- Sprache: mit dem Nutzer Deutsch; Code, Kommentare, Commit-Messages und Issues auf Englisch;
  README zweisprachig.
- **Oberfläche zweisprachig**, Englisch ist Standard, Deutsch wählbar (Setup, Einstellungen).
  Jeder neue sichtbare Text kommt in beiden Sprachen: in `.slint` englisch mit `@tr("…")` und
  deutsch in `translations/de/LC_MESSAGES/<crate>.po` (ein Test prüft, dass nichts fehlt), im
  Rust-Code mit `feder_core::tr!("English", "Deutsch")` bzw. `trf!` für Formatierungen. Der Tray
  hat seine Texte in `strings.rs`.

## Vorgehen in Phasen

Eine Phase nach der anderen; die Reihenfolge steht in [docs/PLAN.md](docs/PLAN.md). Am Ende jeder
Phase gilt: Sie läuft, ist getestet, `cargo clippy` ist sauber, und der Nutzer bekommt einen kurzen
Bericht inklusive gemessenem RAM-Verbrauch des Daemons.
