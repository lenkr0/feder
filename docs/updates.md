# Updates

Feder updates itself, without admin rights: the portable copy and the copy installed with Feder
Setup (`%LOCALAPPDATA%\Programs\Feder`) alike. In both cases the release's setup does the work,
so a release needs only three files: `Feder-Setup-<version>.exe`, the portable ZIP and
`update.txt`.

## How it works

1. **Check.** The tray looks once an hour whether the last successful check is about a day old
   (20 hours) and, if so and the setting "Automatisch nach Updates suchen" is on, loads
   `update.txt` of the latest GitHub release
   (`https://github.com/lenkr0/feder/releases/latest/download/`). The result goes to
   `%LOCALAPPDATA%\Feder\update.toml`. A newer version gets a menu entry and one balloon per
   version. The configuration window shows it in the title bar and on the settings page, which
   also has "Jetzt nach Updates suchen".
2. **Trust.** `update.txt` holds the manifest (format 2: version, name, size and SHA-256 of the
   setup) and as its last line `signature = "<128 hex digits>"`: an ECDSA P-256 signature
   (`r || s`) over the exact bytes above that line. Feder checks it with the public key in
   `feder_win::update::PUBLIC_KEY` before it reads anything in the manifest. The setup must be
   named `Feder-Setup-<version>.exe` for the version in the manifest.
3. **Install** (only after a click, in the configuration window): the setup is loaded into
   `%LOCALAPPDATA%\Feder\updates\<version>` and checked against the signed size and hash. The
   window starts it with `--update --dir=<Feder's folder> --from=<old version>` and closes. The
   setup shows "Feder wird aktualisiert …", waits for the window to close, ends the tray and
   replaces the files:
   - **installed copy** (the folder under "Installed apps"): a full installation over the old
     one, which also updates the version shown there and keeps autostart and the desktop
     shortcut as they are;
   - **portable copy:** only the program files in the folder; nothing is registered, other files
     (README and the like) stay.

   Then it starts the tray (if it was running) and the configuration window (`--updated`). If
   something goes wrong, the setup window shows it with "Noch einmal", and the old tray comes back.

Everything uses Windows itself: WinHTTP for the download (system proxy, TLS) and CNG for SHA-256
and ECDSA. The daemon gains no dependency.

**Feder 0.1.0** still looks for the old format (`update.sig` and the single exes), which releases
no longer carry. Copies of 0.1.0 are updated once by hand: run the new setup or unpack the new ZIP.

## Releasing

The release workflow (`.github/workflows/release.yml`) builds the setup and the ZIP
(`scripts/package.ps1`), installs and removes the setup silently (`scripts/installer-test.ps1`),
writes `update.txt` with the repository secret **`FEDER_UPDATE_KEY`** (192 hex digits:
`X || Y || d` of the P-256 key) using
`cargo run -p feder-win --example update-sign -- manifest <version> <setup.exe> <update.txt>` and
publishes exactly three files: `Feder-Setup-<version>.exe`, `feder-<version>-windows-x64.zip` and
`update.txt`. GitHub shows the SHA-256 of each file on the release page, so there is no separate
checksum file. Without the secret the workflow stops.

**Key handling.** The key pair was created with
`cargo run -p feder-win --example update-sign -- keygen <file>`. The private key belongs only in
the GitHub secret and a safe backup (password manager), never in the repository. If it is lost,
a new pair needs a release with the new public key; installed copies with the old key then have
to be updated by hand once.

## Testing locally

```powershell
# 1. The current build as a test copy: the three exes in portable-test\.
# 2. A newer build (temporarily raise the version in Cargo.toml), packed and signed:
.\scripts\pack-setup.ps1 -BuildDir target\debug -Out update-server\Feder-Setup-0.1.1.exe
$env:FEDER_UPDATE_KEY = (Get-Content <private key file> -Raw).Trim()
cargo run -p feder-win --example update-sign -- manifest 0.1.1 update-server\Feder-Setup-0.1.1.exe update-server\update.txt
python -m http.server 8765 --bind 127.0.0.1 --directory update-server
# 3. Start the test copy against the local server; --update installs right away:
$env:FEDER_UPDATE_URL = "http://127.0.0.1:8765/"
.\portable-test\feder-config.exe --update
```

`FEDER_UPDATE_URL` only changes where Feder looks; the signature is still checked against the
built-in key. After raising the version for step 2, put it back and touch the binaries' `main.rs`
files: Cargo may otherwise keep the newer exes in the build folder.
