# Feder – Projektplan

**Status:** **freigegeben am 2026-11-25.**
- Lizenz: GPL-3.0-or-later.
- GUI: Slint, unter der Bedingung, dass es schön und modern aussieht. Das prüft die Designprobe in Phase 1.
- Zusätzlich beschlossen: die Crates `feder-win` und `feder-probe`; das Repo wird zuerst privat angelegt.

Die Rechercheergebnisse mit Quellen und Lizenzen stehen in `docs/research/`.

---

## 1. Was die Recherche geändert hat

Die Ausgangsbeschreibung stimmt im Großen. Diese Punkte weichen ab oder sind neu:

| Thema | Erkenntnis | Folge für den Plan |
|---|---|---|
| Empfänger am Entwicklungsrechner | 046D:C547 gehört zur **Superlight 1**. Die HID++-Collections FF00/0001 (7 Byte) und FF00/0002 (20 Byte) auf MI_02 sind bestätigt. | Phase 2 kann sofort mit echter Hardware starten. |
| Superlight 1 Akku | Laut Gerätedumps hat sie schon **0x1004 UNIFIED_BATTERY**, nicht nur 0x1001. | Die Spannungsumrechnung ist wahrscheinlich unnötig. Sie bleibt als generischer Fallback. |
| Superlight 2 | Sie nutzt **0x2202** (statt 0x2201) für DPI und **0x8061** (statt 0x8060) für die Polling-Rate. | `feder-hidpp` unterstützt beide Varianten. |
| Logitech-Persistenz | Beide Superlights laufen im **Onboard-Modus**. Dort sind DPI-Änderungen nur temporär, und Polling-Änderungen werden ignoriert. Der Host-Modus hält nur bis zum nächsten Aus-/Einschalten. | Dauerhaftes Setzen geht nur über Profil-Flash oder Neu-Anwenden bei jedem Verbinden. **Entscheidung in Phase 6.** |
| Fremd-Software | `logi_lamparray_service` (Windows Dynamic Lighting) läuft hier auch ohne G HUB und spricht C547/C54D an. | Feder nutzt eine eigene Software-ID und erkennt den Dienst. |
| Razer-Referenzen | **OpenNaga (MIT)** und **secbird (MIT/Apache)** sind permissiv lizenziert und am echten Gerät getestet, auch die Naga-Seitentasten. | Die Lizenzlage für Razer ist deutlich entspannter als gedacht. |
| Logitech-Referenzen | **libratbag (MIT)** und **OpenLogi (MIT/Apache, Crate 0BSD)** sind permissiv. | Das Crate `openlogi-hidpp` ist async und passt nicht in den Daemon. Wir nutzen es nur als Nachschlagewerk. |
| Kopfhörer-Akku | Windows speichert den Akku von Hands-Free-Headsets in einer undokumentierten Geräteeigenschaft. Für den EarFun stand dort auf diesem Rechner 50 %. | Phase 3 braucht für den Akku keine Herstellerprotokolle. |
| Kopfhörer-Steuerung | Beide Kopfhörer laufen über Bluetooth Classic RFCOMM mit GAIA-artigen Frames. `momentumctl` ist MIT, Sennheisers `PROTOCOL.md` hat **keine Lizenz**. | Winsock-RFCOMM (ohne WinRT) im GUI-Prozess. Konstanten ohne klare Lizenz bekommen `LICENSE-REVIEW`. |
| EarFun-EQ | Der EQ lässt sich laut Referenz nicht zurücklesen. | Feder speichert den zuletzt geschriebenen EQ selbst als Backup. |
| GX87 | Laut Community-Definition ist es QMK-basiert mit VIA (FFFE:006F). Ob die **Ultra** genauso ist, ist offen. Für den Akku über den 2,4-GHz-Empfänger gibt es MIT-lizenzierte Dokumentation (MCHOSE-„V1-Session-Protokoll“). | Phase 10 versucht zuerst das bekannte Protokoll (nur lesend), USBPcap kommt erst danach. |
| Testaufbau | Entwickelt wird per RDP. Die Geräte hängen am Hauptrechner. OpenGL startet in der RDP-Sitzung nicht. | Zwei Testwege (Abschnitt 9). Die GUI braucht einen Software-Renderer. |
| Name | `lenkr0/feder` auf GitHub und `feder` auf crates.io sind frei. `feder-core` auf crates.io gehört einem anderen Projekt (ActivityPub). | Alle Workspace-Crates bekommen `publish = false`. Wir veröffentlichen ohnehin nur Releases. |

---

## 2. Crate-Struktur

Ich schlage **zwei Crates mehr** vor als in der Ausgangsbeschreibung: `feder-win` und `feder-probe`.

```
feder/
├─ Cargo.toml                 Workspace, gemeinsames Release-Profil
├─ rust-toolchain.toml        festgelegte Toolchain (stable 1.99)
├─ crates/
│  ├─ feder-core/             plattformunabhängig: Modell, Traits, Registry, Gerätedatenbank, Mock, Record/Replay
│  │  ├─ devices/*.toml       Gerätedatenbank (wird per build.rs eingebettet)
│  │  └─ build.rs
│  ├─ feder-win/              NEU: dünne Win32-Schicht (HID-I/O, PnP-Notifications, DevQuery, RFCOMM, Registry)
│  ├─ feder-hidpp/            Logitech HID++ 1.0 (Empfänger) und 2.0 (Geräte)
│  ├─ feder-razer/            Razer-Protokoll
│  ├─ feder-via/              VIA Raw HID, Keycodes v9–v13, Layout-Definitionen
│  ├─ feder-bt/               Bluetooth-Akku (PnP-Property) sowie Sennheiser- und EarFun-Protokoll
│  ├─ feder-tray/             Daemon (bin, windows subsystem)
│  ├─ feder-config/           Konfig-GUI (bin, Slint)
│  └─ feder-probe/            NEU: Mitschnitt- und Diagnosewerkzeug (bin, Konsole)
├─ fixtures/<familie>/<gerät>/<szenario>.fcap
├─ docs/  PLAN.md, research/, protocols/ (verifizierte Fakten), testing.md
└─ .github/ workflows/ci.yml, release.yml, ISSUE_TEMPLATE/
```

**Warum `feder-win`:** So bleiben `feder-core` und die Protokoll-Crates frei von Windows-Code. Sie arbeiten nur gegen Traits und lassen sich vollständig mit Replay-Mitschnitten testen. Alles Unsichere (`unsafe`, Win32) liegt an einer Stelle.

**Warum `feder-probe` als eigene Exe:** Das Mitschnitt-Werkzeug wird ab Phase 2 gebraucht, also lange vor der GUI. Es läuft auch am Hauptrechner, ohne dass dort Rust installiert ist. Freunde erzeugen damit den Report für „Neues Gerät“. Eine Konsolen-Exe ist dafür das Einfachste. **Abweichung:** Das Release-ZIP enthält damit drei statt zwei Exes. Die dritte ist ca. 300 KB groß.

Abhängigkeiten zwischen den Crates:

```
feder-tray   ─┐
feder-config ─┼─> feder-hidpp, feder-razer, feder-via, feder-bt ─> feder-core
feder-probe  ─┘            └───────────────> feder-win ──────────> feder-core
```

---

## 3. Prozess- und Thread-Modell

### Daemon `feder-tray`

| Thread | Aufgabe |
|---|---|
| UI-Thread | Ein verstecktes Fenster, **kein** Message-only-Fenster, weil nur ein normales Fenster `TaskbarCreated` und `WM_SETTINGCHANGE` empfängt. Es erledigt Tray-Icons, Menü, `WM_POWERBROADCAST` (Resume), Theme-Wechsel und Ballon-Warnungen. |
| I/O-Thread | Ein einziger Thread für alle Geräte: Overlapped-`ReadFile` auf allen offenen HID-Handles plus eine Request-Queue, gewartet mit `WaitForMultipleObjects`. Er schickt Ergebnisse per `PostMessage` an den UI-Thread. |
| OS-Callbacks | `CM_Register_Notification` (HID-An/Abmeldung) und `DevCreateObjectQuery` (BT-Akku und Verbindungsstatus) laufen auf dem Windows-Threadpool und machen nur `PostMessage`. |

- Es gibt keine Async-Runtime.
- Polling nur, wo nötig:
  - Razer-Akku: alle 5 Minuten.
  - HID++-Fallback: wenn 15 Minuten lang kein Event kam.
  - BT-Akku: nur falls DevQuery keine Updates liefert.
- Die Polls laufen über **coalescable Timer**, damit Windows sie bündeln kann.
- Nach dem Aufwachen aus dem Standby werden alle Geräte neu aufgezählt, weil alte Handles ungültig werden.
- Single-Instance über den Mutex `Local\Feder.Tray`.

### Konfig-GUI `feder-config`

- Der Daemon startet die GUI (`CreateProcessW`, `feder-config.exe` neben `feder-tray.exe`). Sie läuft als eigener Prozess und beendet sich beim Schließen.
- Geräte-I/O und RFCOMM laufen auf Worker-Threads. Die Oberfläche wird über Slints `invoke_from_event_loop` aktualisiert.

**Koordination zwischen Daemon und GUI** (ohne IPC-Bibliothek):
- Solange die GUI läuft, hält sie den Mutex `Local\Feder.Config`. Der Daemon prüft ihn vor aktiven Razer-Abfragen und pausiert sie, denn Feature-Reports zweier Prozesse würden sich überlagern.
- HID++ kann parallel laufen. Daemon und GUI nutzen getrennte Software-IDs (0xE bzw. 0xC).
- Nach einem Schreibvorgang signalisiert die GUI das Event `Local\Feder.Refresh`. Der Daemon liest dann neu ein.

---

## 4. Zentrale Traits (Skizze)

Die Skizze zeigt Namen und Zuschnitt, keine fertige API.

```rust
// ── feder-core: Transport-Ebene (hier setzen Record/Replay an) ─────────────
pub trait HidTransport: Send {
    fn info(&self) -> &HidInfo;          // VID/PID, Usage Page/Usage, Report-Längen, Interface
    fn write_output(&mut self, report: &[u8]) -> Result<()>;
    fn read_input(&mut self, buf: &mut [u8], timeout: Duration) -> Result<Option<usize>>;
    fn set_feature(&mut self, report: &[u8]) -> Result<()>;
    fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize>;
}
pub trait ByteStream: Send {             // RFCOMM (Kopfhörer)
    fn write_all(&mut self, data: &[u8]) -> Result<()>;
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<Option<usize>>;
}
// Implementierungen: WinHid / RfcommSocket (feder-win), Recorder<T>, Replay, ReadOnly<T>

// ── feder-core: Geräte-Ebene ──────────────────────────────────────────────────
pub trait DeviceBackend: Send {
    fn family(&self) -> Family;          // HidPP, Razer, Via, Bluetooth
    /// Prüft einen von Windows gemeldeten Kandidaten (HID-Interface oder BT-Gerät).
    fn probe(&mut self, candidate: &Candidate, db: &DeviceDb) -> Result<Vec<Box<dyn Device>>>;
}

pub trait Device: Send {
    fn id(&self) -> &DeviceId;           // stabil, ohne Seriennummer (Familie + VID/PID + Slot/Pfad-Hash)
    fn info(&self) -> &DeviceInfo;       // Name, Art (Maus/Tastatur/Kopfhörer), Verbindung, DB-Eintrag
    fn capabilities(&self) -> &[Capability];
    fn battery(&mut self) -> Result<Option<Battery>>;
    fn read(&mut self, key: SettingKey) -> Result<SettingValue>;
    /// Ungefragte Reports (HID++-Events, 0x41-Verbindungen …) → Ereignisse
    fn on_input(&mut self, report: &[u8]) -> Vec<DeviceEvent>;
    fn poll_interval(&self) -> Option<Duration>;     // None = rein event-getrieben
    // Schreiben: siehe Abschnitt 6
    fn snapshot(&mut self) -> Result<Snapshot>;
    fn plan_write(&mut self, change: &Change) -> Result<WritePlan>;
    fn execute(&mut self, plan: &WritePlan, consent: WriteConsent) -> Result<WriteReport>;
}

pub enum Capability {
    Battery { reports: BatteryKind /* Percent | Voltage | Coarse | Multi{left,right,case} */, charging: bool },
    Dpi { min: u16, max: u16, step: u16, stages: Option<u8>, separate_xy: bool },
    PollingRate { rates_hz: Vec<u16> },
    Lighting { zones: Vec<Zone>, effects: EffectSet },
    ButtonRemap { buttons: Vec<ButtonId>, layers: u8, persist: PersistKind },
    OnboardProfiles { count: u8 },
    Keymap { layers: u8, rows: u8, cols: u8, protocol: u16 },
    Backlight { levels: u8 }, FnLock,
    Anc { modes: Vec<AncMode> }, Transparency { range: (u8, u8) },
    Equalizer { bands: Vec<Band>, gain_db: (f32, f32), readable: bool },
    Gestures { slots: Vec<GestureSlot>, actions: Vec<GestureAction> },
    SleepTimer { range_s: (u16, u16) },
}

pub enum DeviceEvent { Connected, Disconnected, Battery(Battery), SettingChanged(SettingKey) }
```

Die **Registry** in `feder-core` hält alle Backends und die aktuelle Geräteliste. Sie verteilt Windows-Meldungen an die Backends und erzeugt `DeviceEvent`s. Tray, GUI und Probe nutzen dieselbe Registry.

Das **Mock-Backend** liefert konfigurierbare Demo-Geräte mit Akkuverlauf, Ladezustand und An/Abmelden. Es treibt den Tray in Phase 1 und dient als Testdouble.

---

## 5. Gerätedatenbank

- Die Dateien `crates/feder-core/devices/{logitech,razer,via,bluetooth}.toml` liest `build.rs` ein und erzeugt daraus `static`-Tabellen.
- **Zur Laufzeit gibt es keinen TOML-Parser für die Datenbank.**
- Ungültige Einträge (doppelte IDs, unbekannte Capability, fehlende Pflichtfelder) brechen den Build ab.
- Die Datenbank beantwortet drei Fragen: Was ist das für ein Gerät? Welche Eigenheiten hat es? Was kann es, sofern sich das nicht zur Laufzeit erfragen lässt?
- HID++ und VIA ermitteln Capabilities zur Laufzeit per Feature-Discovery. Für diese Familien liefert die Datenbank Name, Eigenheiten und die *erwarteten* Capabilities. Letztere nutzen Tests und die README-Tabelle.
- **Unbekannte HID++-Geräte funktionieren trotzdem generisch:** Name über 0x0005, Akku über 0x1004/0x1000/0x1001.

```toml
# devices/logitech.toml
[[receiver]]
pid = 0xC547
name = "LIGHTSPEED Receiver (Superlight)"
kind = "lightspeed"          # lightspeed | bolt | unifying
slots = 2

[[device]]
id = "logitech-pro-x-superlight"
name = "PRO X SUPERLIGHT"
kind = "mouse"
family = "hidpp20"
match = [ { wpid = 0x4093 }, { usb = "046D:C094" } ]
expect = ["battery", "dpi", "polling_rate", "onboard_profiles"]

[[device]]
id = "logitech-mx-keys-s"
name = "MX Keys S"
kind = "keyboard"
family = "hidpp20"
match = [ { wpid = 0xB378 }, { bt = "046D:B378" }, { bt = "046D:B380" } ]
expect = ["battery", "backlight", "fn_lock"]
quirks = ["fn_lock_needs_explicit_host"]     # 0x40A3: 0xFF statt Host-Index wird falsch behandelt

# devices/razer.toml
[[device]]
id = "razer-naga-v2-hyperspeed"
name = "Naga V2 HyperSpeed"
kind = "mouse"
family = "razer"
match = [ { usb = "1532:00B4", interface = 0 }, { bt = "068E:00B5", battery_only = true } ]
[device.razer]
txid = 0x1F
reply_delay_ms = 35
battery = { scale = 255, charging = false, asleep_status = 4 }
dpi = { min = 100, max = 30000, stages = 5 }
polling_hz = [125, 500, 1000]
leds = []
buttons = { list_from_device = true, layers = 2, persist = "bank1" }

[[device]]
id = "razer-deathadder-essential"
name = "DeathAdder Essential"
kind = "mouse"
family = "razer"
match = [ { usb = "1532:006E" }, { usb = "1532:0098", name = "DeathAdder Essential (2021)" } ]
[device.razer]
txid = 0xFF
txid_overrides = { lighting = 0x3F }
dpi = { min = 100, max = 6400 }
polling_hz = [125, 500, 1000]
leds = [ { id = 0x04, name = "logo", color = "single" }, { id = 0x01, name = "scroll" } ]

# devices/via.toml
[[device]]
id = "mchose-gx87"
name = "MCHOSE GX87"
kind = "keyboard"
family = "via"
match = [ { usb = "FFFE:006F", usage_page = 0xFF60 } ]
layout = "layouts/mchose-gx87.toml"     # eigene Layout-Definition; VIA-JSON-Import zusätzlich möglich
battery = { protocol = "mchose-v1", receiver = "unknown" }   # Phase 10

# devices/bluetooth.toml
[[device]]
id = "sennheiser-momentum-4"
name = "MOMENTUM 4"
kind = "headset"
family = "bluetooth"
match = [ { bt_name = "MOMENTUM 4*" } ]
battery = { source = "pnp_hfp" }
control = { protocol = "sennheiser-gaia", rfcomm_uuid = "a2129ff3-081b-4c45-8afe-469d9c4842ec" }
```

Die Datenbank erzeugt später auch die **README-Gerätetabelle** (`feder-probe devices --markdown`). Ein Test prüft, dass die README aktuell ist.

---

## 6. Sicherheitskonzept für Schreibzugriffe

Die Projektregel lautet: Lesen ist immer erlaubt, Schreiben nur nach Rückfrage und Backup. Sie wird an vier Stellen technisch durchgesetzt:

1. **Klassifizierung:** Jedes Protokoll-Crate stuft jeden Request als `Read`, `Write` oder `Forbidden` ein.
2. **`ReadOnly<T>`-Transport:** Daemon und `feder-probe` arbeiten ausschließlich darüber. Alles, was nicht `Read` ist, wird *vor* dem Senden abgewiesen. Ausnahmen für den Daemon gibt es nur, wenn sie beschlossen werden, etwa das Neu-Anwenden der Logitech-DPI.
3. **Denylist (`Forbidden`), die nie gesendet wird:**

   | Familie | Gesperrt |
   |---|---|
   | VIA | 0x06 Keymap-Reset, 0x0A EEPROM-Reset, 0x0B Bootloader, 0x10 Makro-Reset |
   | Razer | Gerätemodus 0x02 (Factory), Seriennummer (00:82) im Probe |
   | HID++ | DFU-Features, Seriennummer (0x0003 fn 0x20) im Probe |
   | EarFun | 0x0305 Werksreset, 0x0351 Ausschalten |
   | Sennheiser | Verbindung nur per Service-UUID, nie über rohe Kanalnummern (iAP2-Kanal schaltet das Headset aus) |

4. **Schreib-Ablauf in der GUI:**
   - `Device::plan_write(change)` erzeugt einen `WritePlan`: was geändert wird, welche Befehle mit welchen Bytes, ob es im Flash landet, wie der Rückweg aussieht.
   - Der Bestätigungsdialog zeigt diesen Plan. Nur er kann ein `WriteConsent` erzeugen.
   - Vor `execute` wird automatisch ein `Snapshot` gesichert: `%APPDATA%\Feder\backups\<gerät>\<zeit>.toml`.
   - Nach dem Schreiben wird zurückgelesen und verglichen. Bei Abweichung schlägt die GUI vor, das Backup wiederherzustellen.
   - Wo das Gerät nichts zurücklesen kann (EarFun-EQ), gilt der zuletzt von Feder geschriebene Zustand als Backup.

**In der Entwicklung** gilt zusätzlich: Bevor ich zum ersten Mal einen bestimmten Schreibbefehl an ein echtes Gerät sende, frage ich dich im Chat und erkläre Befehl, Bytes, Wirkung und Rückweg.

**Razer-Gerätemodus:** Feder setzt **nie** den Driver-Mode. Für Onboard-Speicherung muss der Modus 0x00 sein. Ist er es nicht, fragt Feder nach. Ein geänderter Modus wird vorher journalisiert und wiederhergestellt. So kann auch `panic = "abort"` keine toten Tasten hinterlassen.

---

## 7. Crate-Auswahl

| Zweck | Wahl | Wo | Begründung |
|---|---|---|---|
| Win32-API | **windows-sys 0.61** | feder-win, feder-tray | Rohe Bindings ohne Laufzeitkosten, schnell kompiliert. Alle benötigten APIs sind vorhanden (HidD/HidP, CM_*, DevQuery, AF_BTH, Shell_NotifyIconW, Registry). Version festgepinnt, da windows-rs gerade auf 0.100 umstellt. |
| WinRT | `windows` 0.62, **nur falls nötig** | höchstens feder-config | Nur für BLE-GATT-Sonderfälle. Kein WinRT im Daemon. |
| Tray | **eigene Implementierung** (Shell_NotifyIconW) | feder-tray | Gemessen: 0,97 MB privater Arbeitssatz gegenüber 1,09 MB mit `tray-icon`+`muda`. Das Fenster brauchen wir sowieso (Notifications, Theme, Resume), mehrere dynamische Icons und Ballon-Warnungen sind direkt einfacher. Spart ca. 13 Abhängigkeiten. |
| HID | **eigene Schicht in feder-win** | feder-win | Ein I/O-Thread mit Overlapped-I/O für alle Geräte. Gezielte Open-Modi: R/W für HID++/VIA, Zero-Access für Razer-Feature-Reports. Kein C-Compiler-Build. **Fallback:** `hidapi` 2.6 hinter demselben `HidTransport`-Trait, falls die eigene Schicht Probleme macht. |
| Bluetooth-RFCOMM | Winsock AF_BTH über windows-sys | feder-win | Verbindung per Service-UUID, Windows macht den SDP-Lookup. Blockierend auf einem Worker-Thread, kein WinRT. |
| Konfig-GUI | **Slint 1.19, Software-Renderer, Fluent-Stil** | feder-config | Begründung siehe unten. |
| TOML | `toml` + `serde` | DB: nur build-dependency. Laufzeit: nur `settings.toml` (Feature `parse`) | Der Daemon enthält keinen TOML-Writer. Einstellungen schreibt die GUI. |
| Logging | `log` 0.4 + eigener Datei-Logger | alle | Größenbegrenzt in `%LOCALAPPDATA%\Feder\logs`. Kein `env_logger`/`simplelog` (zu viele Abhängigkeiten). |
| Fehler | eigene Error-Enums | alle | Kein `anyhow` im Daemon. |
| Async | **keine** | – | Weder im Daemon noch in der GUI. |

### GUI: Slint statt egui

| Kriterium | Slint (Software-Renderer) | egui/eframe 0.37 |
|---|---|---|
| RAM im Leerlauf (gemessen, RDP-Sitzung) | **2,9 MB** privat | 13 MB (wgpu/Vulkan), 136 MB (wgpu/DX12), glow startet in RDP gar nicht |
| Läuft überall (RDP, VM, alte Treiber) | ja, CPU-Rendering | hängt von GPU-Treiber/Backend ab |
| Aussehen unter Windows | Fluent-Stil, wirkt nativ | Werkzeug-Optik |
| Aus Capabilities generierte GUI | gut machbar: endliche Zahl Widget-Typen als generische Slint-Komponenten, gesteuert über Modelle (`for`/`if`) | am einfachsten (Immediate Mode) |
| Exe-Größe | ca. 7,7 MB | 4–8 MB |
| Lizenz | GPL-3.0 **oder** Royalty-free 2.0 (Pflicht: „About Slint“ im Über-Dialog oder Badge auf der Download-Seite) | MIT/Apache-2.0 |

**Entscheidung: Slint.** Es passt zum „federleicht“-Ziel, läuft in deiner RDP-Umgebung und auf jedem Freundes-PC und sieht unter Windows ordentlich aus. Der Mehraufwand gegenüber egui ist überschaubar, weil die Menge an Bedienelementen begrenzt ist: Schieberegler, Auswahl, Schalter, Farbe, EQ-Bänder, Tasten-Raster, Keymap-Raster. Fallback ist egui, falls die Keymap- oder Tasten-Editoren in Slint zu sperrig werden.

**Anspruch „schön und modern“:**
- Stil von shadcn/ui als Basis (entschieden 2026-12-04, ersetzt den Fluent-Stil): neutrale Zinc-Töne statt der Windows-Akzentfarbe, Schrift Inter (eingebettet), eigene Titelleiste wie bei Discord.
- Hell- und Dunkelmodus nach Systemeinstellung, in den Einstellungen fest wählbar.
- Abgerundete Karten, dezente Animationen bei Wertänderungen und Seitenwechseln, große Akku-Anzeigen mit Ladezustand.
- Ein eigenes kleines Design-System (Farben, Abstände, Typografie) in einer `.slint`-Datei.

**Renderer:** In der Designprobe vergleiche ich Slints eigenen Software-Renderer mit dem Skia-Renderer, der mehr Effekte kann (Schatten, weichere Kanten) und mit Software-Fallback auch per RDP läuft. Entschieden wird nach Optik und gemessenem RAM. Ein Mica-Hintergrund (DWM) ist ein Kann-Ziel.

### Release-Profil

```toml
[profile.release]
opt-level = "s"        # klein; feder-config ggf. per Package-Override auf 3, falls der Software-Renderer es braucht
lto = "fat"
codegen-units = 1
panic = "abort"
strip = true
```

---

## 8. Tray-Verhalten

- **Ein Icon pro Akku-Gerät**, das gerade verbunden ist. In den Einstellungen kann man einzelne Geräte ausblenden.
- Kabelgebundene Geräte ohne Akku erscheinen nicht. Bei Kopfhörern erscheint nur der gerade verbundene.
- **Icon-Rendering:**
  - Eigene Pixel-Schrift für Ziffern, gerendert in eine 32-Bit-DIB und dann per `CreateIconIndirect`.
  - Die Größe folgt der DPI (`GetSystemMetricsForDpi`), zum Beispiel 16, 20, 24 oder 32 px.
  - Die Farbe folgt dem Taskleisten-Theme (`SystemUsesLightTheme`) und dem Akkustand: normal, gelb, rot ab der Warnschwelle.
  - Beim Laden erscheint ein kleiner Blitz. Ein veralteter Wert (Gerät schläft) wird gedimmt angezeigt.
  - „100“ wird schmal gesetzt oder als volles Akku-Symbol dargestellt. Das entscheide ich nach Sichtprüfung bei 16 px.
- **Tooltip:** alle Geräte mit Akkustand. Windows begrenzt ihn auf 128 Zeichen, deshalb werden Namen notfalls gekürzt.
- **Warnung bei niedrigem Akku** als Ballon-Benachrichtigung (`NIF_INFO`, ohne WinRT-Toasts). Sie kommt einmal pro Entladezyklus; die Schwelle ist einstellbar, Standard 15 %.
- **Menü:** Konfiguration öffnen, Geräteliste mit Status, Autostart (Häkchen), Konflikt-Hinweis (falls vorhanden), Beenden.
- **Autostart** ist ein Eintrag unter `HKCU\…\Run`, standardmäßig **aus**. Das muss man aktiv einschalten, sonst schlagen Virenscanner-Heuristiken eher an.
- **Konflikterkennung:**
  - Feder prüft die Prozessliste beim Start, beim Anmelden eines Geräts und beim Öffnen der GUI.
  - Erkannt werden G HUB (`lghub*.exe`), Options+ (`logioptionsplus_agent.exe`), Synapse 3 und 4 (`Razer Synapse*.exe`, `RazerAppEngine.exe`, …) und `logi_lamparray_service`.
  - Im Menü erscheint ein Hinweis, dazu kommt einmal eine Benachrichtigung.
- Icons werden per `uID` identifiziert, nicht per GUID. Eine GUID ist an den Exe-Pfad gebunden, und portable Exes werden verschoben.
- Windows 11 versteckt neue Icons im Überlauf. Die README erklärt, wie man sie anheftet.
- Einstellungen liegen in `%APPDATA%\Feder\settings.toml` (Warnschwelle, ausgeblendete Geräte, Sprache, Poll-Intervalle).

---

## 9. Testen

**Automatisiert (CI, ohne Hardware):**
- Unit-Tests der Frame-Encoder und -Decoder.
- Replay-Tests mit Mitschnitten aus `fixtures/`.
- Validierung der Gerätedatenbank.
- Golden-Tests für das Icon-Rendering (Pixelpuffer-Hash).
- Tests der `ReadOnly`-Klassifizierung: Jede Denylist-Nachricht muss abgewiesen werden.

**Mitschnitt-Format `.fcap`** ist textbasiert, diff-freundlich und lässt sich direkt in ein Issue einfügen:

```
feder-capture 1
device    = "PRO X SUPERLIGHT"
family    = "hidpp20"
transport = "hid 046D:C547 mi_02 ff00:0001+ff00:0002"
tool      = "feder-probe 0.1.0"
---
w  10 01 00 1E 00 00 5A                       # Ping an Slot 1
r  11 01 00 1E 04 02 5A 00 00 00 00 00 00 …   # +3 ms
w  10 01 03 0E 00 00 00
r  11 01 03 0E 02 ** ** ** ** …               # redacted: unitId
fs 00 1F 00 00 00 02 00 81 …                  # Razer: Set Feature
fg 02 1F 00 00 00 02 00 81 01 05 …            # Razer: Get Feature
```

**Replay-Regeln:**
- Jeder `w`/`fs`-Request muss dem nächsten erwarteten entsprechen. Variable Bytes wie Ping-Byte und Software-ID lassen sich maskieren.
- Danach liefert Replay die folgenden `r`/`fg`-Zeilen.
- Ungefragte `r`-Zeilen (Events) kommen beim nächsten Lesen.

**Anonymisierung:**
- Protokoll-Crates markieren bekannte Kennungsfelder: unitId, Empfänger- und Geräteseriennummern, Bolt-Unit-ID, Razer-Seriennummer. Der Recorder ersetzt sie durch `**`.
- Seriennummern werden im Probe gar nicht erst abgefragt.
- Geräte-Instanzpfade werden auf VID/PID/MI/COL gekürzt. BT-Adressen erscheinen nie.

**Manuell am Gerät** gibt es zwei Wege:
- **A, direkt:** Du steckst ein Gerät an den Entwicklungsrechner um oder koppelst es dort. Ich teste direkt und messe den RAM. Das ist der schnellste Weg, gut für Dongles und Kopfhörer.
- **B, über Mitschnitt:** Du startest `feder-probe.exe capture` am Hauptrechner und schickst mir die `.fcap`. Ich entwickle gegen Replay. Das ist gut für Geräte, die an deinem Arbeitsplatz bleiben sollen.

Pro Phase gibt es eine kurze Checkliste in `docs/testing.md`, welches Gerät auf welchem Weg geprüft wird.

---

## 10. Lizenz – entschieden: GPL-3.0-or-later (2026-11-25)

Die Abwägung, die zur Entscheidung geführt hat:

| | **GPL-3.0-or-later** | **MIT OR Apache-2.0** |
|---|---|---|
| Was andere mit Feder machen dürfen | nutzen, ändern und weitergeben, aber Änderungen müssen wieder als GPL mit Quellcode veröffentlicht werden; eine Closed-Source-Übernahme ist ausgeschlossen | alles, auch in Closed-Source-Produkten, solange der Lizenzhinweis bleibt; Apache-2.0 bringt eine Patentklausel |
| Verhältnis zu Solaar und OpenRazer (GPL-2.0-or-later) | **kompatibel:** Grenzfälle wie eine Konstantentabelle, die dem Original zu ähnlich ist, sind kein Lizenzbruch | Grenzfälle sind ein Lizenzbruch; die Clean-Room-Disziplin muss lückenlos sein |
| Kernel (GPL-2.0-only), Gadgetbridge (AGPL), Sennheiser-Notizen (ohne Lizenz) | nur Fakten | nur Fakten |
| Permissive Referenzen (libratbag, OpenLogi, OpenNaga, secbird, momentumctl, MCHOSE-Akku-Projekte) | dürfen mit Hinweis übernommen werden | dürfen mit Hinweis übernommen werden |
| Slint | unter GPL-3.0, ohne Zusatzpflichten | Royalty-free-Lizenz mit Pflicht-Hinweis „About Slint“; sonst wird die Config-Exe als Gesamtwerk GPL |
| Kostenlose Code-Signierung (SignPath Foundation) | passt, alle Komponenten haben eine OSI-Lizenz | mit Slint-Royalty-free problematisch, weil SignPath OSI-Lizenzen für *alle* Komponenten verlangt |
| Wiederverwendbarkeit der Crates für andere Rust-Projekte | eingeschränkt, da andere dann auch GPL sein müssen | maximal |

**Empfehlung: GPL-3.0-or-later.** Sie passt zu Slint und zur Signierung über SignPath. Sie nimmt den Clean-Room-Grenzfällen das Risiko und schützt dein Projekt davor, als Closed-Source weiterverkauft zu werden. Für ein Werkzeug für dich und deine Freunde ist die geringere Wiederverwendbarkeit durch andere kein echter Nachteil.

Deine Regel „keinen Code aus GPL-Projekten übersetzen“ bleibt in beiden Fällen bestehen. Die `LICENSE-REVIEW`-Markierungen bleiben ebenfalls, unter GPL vor allem für Kernel-, AGPL- und lizenzlose Quellen.

---

## 11. Phasenplan

Jede Phase endet mit: läuft, getestet, `fmt`/`clippy`/`test` grün, kurzer Bericht mit gemessenem RAM-Verbrauch des Daemons.

| # | Inhalt | Hardware (A = am Entwicklungsrechner, B = Mitschnitt am Hauptrechner) | Abnahme |
|---|---|---|---|
| **1** | Lizenzdatei, README-Gerüst (EN + DE), `CHANGELOG.md`, CI-Workflow; Repo anlegen (zuerst privat) und erster Push nach Rückfrage. Workspace, `feder-core` (Modell, Traits, Registry, Datenbank mit `build.rs`, Mock-Backend). `feder-tray` mit Demo-Daten: dynamische Icons, Tooltip, Menü, Autostart-Schalter, Warnung, Single-Instance, Theme- und DPI-Wechsel. **Slint-Designprobe:** Konfig-Fenster mit Demo-Geräten, nur Optik. | keine | Tray zeigt 3 Demo-Geräte mit wechselnden Werten. CI grün. RAM gemessen (Ziel < 2 MB privat). Du gibst die Designprobe per Screenshot frei. |
| **2** | `feder-win` (HID-Aufzählung, Open-Modi, Overlapped-I/O, Feature-Reports, An/Abmelde-Notifications). HID++-Grundlage: Ping, Feature-Discovery, Gerätename, Empfänger-Slots. `feder-probe` (`list`, `capture`, `report`). `.fcap`-Format mit Recorder, Replay, `ReadOnly` und Anonymisierung. Erste Fixtures von der Superlight 1. | A: Superlight 1 (ist schon dran) | `feder-probe report` erzeugt einen Issue-fertigen Report. Replay-Tests laufen in CI. |
| **3** | `feder-bt`: DevQuery-Watcher für Akku und Verbindungsstatus, Fallback-Poll. Tray zeigt den jeweils verbundenen Kopfhörer, veraltete Werte werden erkannt. | A: Bluetooth am Entwicklungsrechner einschalten, EarFun und Momentum 4 koppeln (beide können Multipoint) | Kopfhörerwechsel wird ohne Neustart korrekt angezeigt. |
| **4** | HID++ vollständig lesend: Lightspeed- und Bolt-Empfänger, 0x41-Events, 0x1004-Events plus Fallback, 0x1000/0x1001 generisch, MX Keys S über Bolt und BLE (FF43). DPI und Polling lesen (0x2201/0x2202, 0x8060/0x8061), Profilmodus lesen. Konflikterkennung. Einfacher Release-Workflow (ZIP + SHA256). **→ v0.1.0** | A: Superlight 1 und 2 (Empfänger umstecken), MX Keys S mit Bolt; B als Alternative | Akkus aller Logitech-Geräte und Kopfhörer im Tray. Release v0.1.0 (Repo öffentlich machen: Rückfrage). |
| **5** | `feder-razer` lesend: Transport (Zero-Access, Feature-Reports, Timing, Status 4 = schläft), Akku der Naga V2 HyperSpeed im Tray (Poll alle 5 Min., pausiert bei offener GUI). DPI und Polling aller drei Mäuse lesen. BT-Akku der Naga V2 HS über die PnP-Property testen. Synapse-Erkennung. | A: Naga-V2-HS-Dongle; Naga X und DeathAdder Essential kurz per Kabel; B als Alternative | Naga-Akku im Tray, Lesewerte stimmen mit der Hardware überein. |
| **6** | `feder-config` (Slint): Geräteliste und aus Capabilities generierte Seiten. Schreiben von DPI, Polling und Beleuchtung mit `WritePlan`, Bestätigung, Backup, Rücklesen und Wiederherstellen. Koordination mit dem Daemon. **Entscheidung Logitech-Persistenz** (Host-Modus mit Neu-Anwenden durch den Daemon oder Onboard-Profil im Flash). | A: die jeweils getesteten Mäuse | Jede Schreibaktion lässt sich nachvollziehbar zurücksetzen. RAM der GUI gemessen. |
| **7** | Seitentasten-Editor für Naga V2 HS und Naga X: Tastenliste vom Gerät, beide Ebenen (normal/HyperShift), Persistenz über Bank 1, Schutz der Linksklick-Taste, Komplett-Backup. | A: Naga V2 HS (Dongle), Naga X | Die FF14-Hotbar-Belegung übersteht Aus- und Wiedereinschalten. |
| **8** | MX Keys S: Beleuchtung (0x1982) und Fn-Lock (0x40A3). GX87: VIA-Keymap (Protokollversion erkennen, Keycodes v9–v13), eigene Layout-Definition plus Import einer VIA-JSON, RGB über Custom-Channel 3. | A: MX Keys S, GX87 per Kabel | Keymap ändern, zurücksetzen und erneut lesen funktioniert. |
| **9** | Kopfhörer-Steuerung (RFCOMM nur bei offener GUI). Momentum 4: ANC, adaptives ANC, Transparenz, Windschutz. EarFun: Akku links/rechts/Case, ANC-Modi, 10-Band-EQ, Gesten. | A: beide Kopfhörer am Entwicklungsrechner | Einstellungen übernehmen sich ohne Audio-Aussetzer. |
| **10** | **Aufgeschoben** (2026-12-04: die GX87 läuft derzeit nur am Kabel). GX87-Akku: (1) bekanntes MCHOSE-V1-Protokoll nur lesend testen; (2) falls nötig: Anleitung für USBPcap/Wireshark-Mitschnitte der MCHOSE-Software und gemeinsame Auswertung. | GX87 mit 2,4-GHz-Empfänger (A oder B) | Akkustand im Tray oder dokumentiertes Ergebnis, warum es nicht geht. |
| **11** | Release-Workflow fertigstellen (Changelog-Auszug in den Release-Notes), README mit Screenshots, Gerätetabelle aus der Datenbank, Issue-Vorlagen. Optional: Antrag auf kostenlose SignPath-Signierung. **→ v1.0.0** | – | Ein Freund kann Feder ohne Hilfe installieren und einen Geräte-Report erstellen. |

---

## 12. Offene Risiken

| # | Risiko | Auswirkung | Gegenmaßnahme |
|---|---|---|---|
| 1 | Logitech-Onboard-Modus: DPI und Polling lassen sich nicht ohne Flash-Schreiben dauerhaft setzen | Einstellungen gehen beim Neustart der Maus verloren | Entschieden: Onboard-Profil im Flash. Flash nur mit Backup des ganzen Sektors, CRC-Prüfung, Rücklesen und Rückfrage. |
| 2 | Parallele HID-Clients (G HUB, Options+, `logi_lamparray_service`, Synapse) | Antworten werden vertauscht, Einstellungen überschrieben | Eigene Software-IDs, strenge Antwortprüfung, Konflikterkennung mit Hinweis |
| 3 | Razer unter Windows: Zero-Access-Handle, Interface der Naga X (MI_03?), Synapse-Filtertreiber | Feature-Reports scheitern | Früher Test in Phase 5; DB-Felder für Interface und txid; Probe probiert txids durch |
| 4 | Akku-Abfrage der Naga V2 HS weckt die Maus eventuell auf | Höherer Akkuverbrauch | Intervall einstellbar, Status 4 respektieren, Verhalten messen |
| 5 | Naga-Tastenbelegung: Persistenz (Bank 0/1) und Naga-X-Details unbekannt | Belegung geht verloren oder landet im falschen Slot | Vom Gerät lesen statt hart codieren, Rücklesen, Komplett-Backup, nur geänderte Tasten schreiben (Flash schonen) |
| 6 | BT-Akku-Property ist undokumentiert; Update-Events dafür sind unbestätigt | Akkuwert veraltet | Fallback-Poll nur bei verbundenem Gerät; Zeitstempel (pid 7) auswerten |
| 7 | RFCOMM parallel zu laufendem Audio unter Windows unbestätigt; Momentum-4-Details teils nur am ACCENTUM getestet | Steuerung scheitert oder Audio stockt | Phase 9 zuerst lesend; nur per Service-UUID verbinden |
| 8 | GX87 Ultra: IDs, Firmware und VIA-Version unbekannt; das V1-Akkuprotokoll ist exklusiv und kann den Empfänger blockieren | Phase 8 oder 10 nicht machbar | Zuerst nur Deskriptor lesen; V1-Session sauber schließen; Empfänger-Neustecken dokumentieren |
| 9 | MX Keys S über BLE (FF43/0202) und über Bolt unbestätigt | Akku fehlt in einem Modus | Probe-Mitschnitt in beiden Modi |
| 10 | Unsignierte Exe: SmartScreen-Warnung, Defender-ML-Fehlalarme, Smart App Control blockiert | Freunde können Feder nicht starten | VERSIONINFO und Manifest, kein UPX, Autostart opt-in, VirusTotal-Check pro Release, Fehlalarme an Microsoft melden, später SignPath |
| 11 | windows-rs stellt auf 0.100 um | Breaking Changes | windows-sys 0.61 festpinnen, Umstieg bewusst und einmalig |
| 12 | RDP-Entwicklung: GPU-, Tray- und Energieverhalten weicht vom Hauptrechner ab | Messwerte sind nicht repräsentativ | RAM-Messung zusätzlich einmal am Hauptrechner pro Release |
| 13 | Lizenz: Fakten aus lizenzlosen Quellen (Sennheiser-Notizen, GX87-JSON) | Rechtliche Grauzone | Nur Fakten, `LICENSE-REVIEW`, keine Dateien übernehmen; eigene GX87-Layout-Definition |
| 14 | Tooltip auf 128 Zeichen begrenzt | Gerätenamen werden abgeschnitten | Kurznamen in der DB, Details im Menü |

---

## 13. Entscheidungen

| Frage | Stand |
|---|---|
| Plan | freigegeben (2026-11-25) |
| Lizenz | GPL-3.0-or-later |
| GUI | Slint, vorbehaltlich der Designprobe in Phase 1 |
| Zusätzliche Crates | `feder-win` und `feder-probe` (dritte Exe im Release-ZIP) |
| Repo | zuerst privat, öffentlich mit v0.1.0; Anlegen, Öffentlichmachen und erster Push jeweils nach Rückfrage |
| Logitech-Persistenz (Risiko 1) | **Onboard-Profil im Flash** (entschieden 2026-11-27): Feder ändert DPI-Stufen und Abfragerate im aktiven Onboard-Profil, mit Sicherung des ganzen Sektors, CRC-Prüfung, Rücklesen und Wiederherstellen. Der Daemon bleibt rein lesend. Format nach libratbag (MIT). |
| Renderer (Software oder Skia) | offen, Entscheidung mit der Designprobe |
| GUI-Design | **shadcn/ui-Stil** (entschieden 2026-12-04): neutrale Zinc-Töne, Inter, eigene Titelleiste (rahmenloses Fenster, Verschieben und Andocken über Windows), Hell/Dunkel nach System oder fest in den Einstellungen. |
| Updates | **täglich prüfen, Installieren per Klick** (entschieden 2026-12-04): signierte Versionsdatei aus den GitHub-Releases, WinHTTP und Windows-Kryptografie ohne neue Abhängigkeiten; funktioniert erst mit öffentlichen Releases. |
| Installation | **Setup und portables ZIP** (entschieden 2026-12-04): `Feder-Setup.exe` im Feder-Design (Crate `feder-setup`, nach Hora) installiert pro Benutzer nach `%LOCALAPPDATA%\Programs\Feder` ohne Admin-Rechte, mit Startmenü-Eintrag, Eintrag unter „Installierte Apps“ samt Deinstallation und wahlweise Autostart und Desktop-Verknüpfung. Updates laufen über das Setup (`--update`, seit 2026-12-05). Nur das Setup nutzt das `windows`-Crate (COM) und `miniz_oxide` (Deflate in reinem Rust). |
| Release-Dateien | **genau drei** (entschieden 2026-12-05): `Feder-Setup-<version>.exe`, portables ZIP, `update.txt` (Format 2, Signatur als letzte Zeile). Der Updater lädt das Setup statt einzelner Exes; Kopien mit 0.1.0 werden einmal von Hand aktualisiert. |
| Sprache | **Englisch Standard, Deutsch wählbar** (entschieden 2026-12-05): Auswahl im Setup und in den Einstellungen, sofort wirksam. Slint-Texte über `@tr` mit gebündelter deutscher `.po`, Rust-Texte über `tr!`/`trf!` aus `feder_core::i18n`. |
| GX87-Akku über den 2,4-GHz-Empfänger (Phase 10) | **aufgeschoben** (2026-12-04): Der Nutzer betreibt die GX87 derzeit nur am Kabel; Phase 10 kommt wieder dran, wenn der Empfänger genutzt wird. |
