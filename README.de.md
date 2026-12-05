# Feder

[English](README.md) · **Deutsch**

Ein federleichter Peripherie-Manager für Windows. Feder zeigt den Akkustand
deiner Mäuse, Tastaturen und Kopfhörer im Infobereich der Taskleiste und
konfiguriert sie – als schlanke Alternative zu Logitech G HUB, Logi Options+
und Razer Synapse.

- **Winzig:** Der Hintergrundprozess braucht rund 1 MB RAM und im Leerlauf keine CPU.
- **Ohne Admin-Rechte:** Ein kleines Setup installiert Feder nur für deinen
  Benutzer (Startmenü, *Installierte Apps*), oder du entpackst das portable ZIP
  an einen beliebigen Ort.
- **Englisch und Deutsch:** wählbar im Setup oder in den Einstellungen.
- **Ehrlich:** Lesen ist frei, aber Feder schreibt nie auf ein Gerät, ohne dir
  vorher genau zu zeigen, was sich ändert – und legt ein Backup an, damit du
  zurück kannst.

> **Stand:** frühe Entwicklung. Tray und Konfigurationsfenster laufen mit
> simulierten Geräten (`--demo`); echte Geräte kommen Phase für Phase dazu
> (siehe [docs/PLAN.md](docs/PLAN.md)).

## Download

Auf der [Release-Seite](https://github.com/lenkr0/feder/releases/latest) gibt es
Feder auf zwei Arten:

- **`Feder-Setup-<version>.exe` (empfohlen):** installiert Feder nur für deinen
  Benutzer nach `%LOCALAPPDATA%\Programs\Feder` (Ordner änderbar), ohne
  Admin-Rechte. Danach findest du Feder im Startmenü (öffnet das
  Konfig-Fenster und startet die Akkuanzeige, falls sie nicht läuft) und unter
  *Einstellungen → Apps → Installierte Apps*, wo du es auch wieder entfernst.
  Wahlweise mit Windows starten (vorausgewählt) und eine Desktop-Verknüpfung.
  Beim Entfernen bleiben Einstellungen und Sicherungen erhalten, außer du
  setzt das Häkchen zum Löschen.
- **`feder-<version>-windows-x64.zip` (portabel):** entpacken, wo du willst,
  und `feder-tray.exe` starten. Es wird nichts eingetragen.

Wer seinen Download prüfen mag: GitHub zeigt auf der Release-Seite die
SHA-256 jeder Datei. `update.txt` dort ist nur für Feders eingebauten Updater.

**Windows SmartScreen:** Die Builds sind noch nicht signiert, daher kann
Windows „Der Computer wurde durch Windows geschützt“ anzeigen. Klicke auf
*Weitere Informationen* → *Trotzdem ausführen*.

**Hersteller-Software vorher beenden:** G HUB, Logi Options+ und Razer Synapse
sprechen mit denselben Geräten und können Einstellungen überschreiben. Feder
warnt dich, wenn eines davon läuft.

**Updates:** Feder sucht einmal am Tag nach einer neuen Version (abschaltbar in
den Einstellungen). Ein Update erscheint im Tray-Menü und im Konfig-Fenster und
wird erst auf Klick installiert: Feder prüft die Signatur des Releases, ersetzt
lässt das neue Setup seine Dateien ersetzen und startet neu. Das klappt bei
der installierten und der portablen Version gleichermaßen (eine portable Kopie
bleibt portabel). Feder 0.1.0 findet neuere Updates nicht von selbst: Installiere
die neue Version einmal von Hand.

**Tray-Icons unter Windows 11:** Neue Icons landen im Überlaufmenü. Zieh sie auf
die Taskleiste oder schalte sie unter *Einstellungen → Personalisierung →
Taskleiste → Andere Symbole der Taskleiste* ein.

## Unterstützte Geräte

| Gerät | Akku im Tray | Einstellungen | Stand |
|---|---|---|---|
| Logitech PRO X SUPERLIGHT | ja | DPI, Abfragerate | Akku im Tray; DPI-Stufen und Abfragerate einstellbar (Onboard-Profil) |
| Logitech PRO X SUPERLIGHT 2 | ja | DPI, Abfragerate | Akku im Tray; DPI-Stufen und Abfragerate einstellbar (Onboard-Profil) |
| Logitech MX Keys S | ja | Beleuchtung, Fn-Sperre | Akku im Tray (Bolt); Beleuchtung (automatisch oder feste Stufe) und F-Tasten einstellbar |
| Andere Logitech-Geräte (LIGHTSPEED, Bolt, Unifying) | ja, wenn sie ihren Akku melden | - | sollte funktionieren, ungetestet |
| Razer Naga V2 HyperSpeed | ja | DPI, Abfragerate, 12 Seitentasten | Akku im Tray; DPI-Stufen und Abfragerate einstellbar; Tasten-Editor (erste Belegung am Gerät geprüft) |
| Razer Naga X | – (Kabel) | DPI, Abfragerate, Beleuchtung, 12 Seitentasten | DPI-Stufen, Abfragerate und Beleuchtung einstellbar; Tasten-Editor (erster Test am Gerät steht aus) |
| Razer DeathAdder Essential (inkl. 2021) | – (Kabel) | DPI, Abfragerate, Beleuchtung | Modell 2021: DPI-Stufen, Abfragerate und Beleuchtung einstellbar |
| MCHOSE GX87 (VIA) | geplant (Phase 10) | Tastenbelegung, Beleuchtung | Tastenbelegung aller vier Ebenen und Beleuchtung (Effekt, Farbe, Helligkeit, Tempo) per USB-Kabel einstellbar |
| Andere VIA-Tastaturen | – | Tastenbelegung, Beleuchtung | nach Import der VIA-Definition (JSON) des Herstellers im Konfig-Fenster; ungetestet |
| Sennheiser MOMENTUM 4 | ja | Geräuschunterdrückung | Akku im Tray funktioniert; Einstellungen in Phase 9 |
| EarFun Free Pro 3 | ja | EQ, Gesten, Akku links/rechts/Case | Akku im Tray funktioniert; Einstellungen in Phase 9 |
| Andere Bluetooth-Kopfhörer | ja, wenn sie Windows ihren Akku melden | – | funktioniert ohne Datenbank-Eintrag |

Dein Gerät fehlt? Starte `feder-probe.exe report` (nur lesende Anfragen,
Seriennummern entfernt) und häng den Bericht an ein neues Issue.

## Ausprobieren

```powershell
feder-tray.exe --demo
```

zeigt simulierte Geräte – inklusive Akku-Warnung und Kopfhörerwechsel.
Ein Linksklick auf ein Icon öffnet das Konfigurationsfenster.

## Selbst bauen

Voraussetzungen: Windows 10/11, [Rust](https://rustup.rs) (die Version ist in
`rust-toolchain.toml` festgelegt) und die MSVC-Build-Tools.

```powershell
cargo build --release
cargo test --workspace
```

Die Programme liegen danach in `target\release\`.

## Lizenz

Feder ist freie Software unter der [GNU GPL v3 oder neuer](LICENSE). Das
Konfigurationsfenster nutzt [Slint](https://slint.dev) unter GPL-3.0.
Das Protokollwissen stammt aus Dokumentation, eigenen Mitschnitten und den in
[THIRD_PARTY.md](THIRD_PARTY.md) genannten Projekten.

Feder steht in keiner Verbindung zu Logitech, Razer, Sennheiser, EarFun oder MCHOSE.
