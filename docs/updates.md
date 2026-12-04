# Updates

Feder updates its exes itself, without admin rights: the portable copy and the copy installed
with Feder Setup (`%LOCALAPPDATA%\Programs\Feder`) alike. For the installed copy the updater also
sets the version shown under "Installed apps" (`DisplayVersion` in
`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Feder`). Running a newer
`Feder-Setup.exe` over an installation is the other way to update it.

## How it works

1. **Check.** The tray looks once an hour whether the last successful check is about a day old
   (20 hours) and, if so and the setting "Automatisch nach Updates suchen" is on, loads `update.txt`
   and `update.sig` of the latest GitHub release
   (`https://github.com/lenkr0/feder/releases/latest/download/`). The result goes to
   `%LOCALAPPDATA%\Feder\update.toml`. A newer version gets a menu entry and one balloon per
   version. The configuration window shows it in the title bar and on the settings page, which
   also has "Jetzt nach Updates suchen".
2. **Trust.** `update.sig` is an ECDSA P-256 signature (`r || s`, hex) over the exact bytes of
   `update.txt`. Feder checks it with the public key in `feder_win::update::PUBLIC_KEY` before it
   reads anything in the manifest. The manifest may only name `feder-tray.exe`,
   `feder-config.exe` and `feder-probe.exe`, each with size and SHA-256.
3. **Install** (only after a click, in the configuration window): the files are loaded into
   `%LOCALAPPDATA%\Feder\updates\<version>` and checked against the signed sizes and hashes. Then
   the window asks the tray to quit, renames each running exe to `*.old`, copies the new one in its
   place (and puts the old files back on any error), starts the new tray and a new window
   (`--updated`) and closes itself. The next start removes the `*.old` files.

Everything uses Windows itself: WinHTTP for the download (system proxy, TLS) and CNG for SHA-256
and ECDSA. The daemon gains no dependency.

Updates only work when the releases are public; for a private repository GitHub answers 404 and
Feder says so.

## Releasing

The release workflow (`.github/workflows/release.yml`) signs `update.txt` with the repository
secret **`FEDER_UPDATE_KEY`** (192 hex digits: `X || Y || d` of the P-256 key) using
`cargo run -p feder-win --example update-sign -- manifest <version> <folder> <out>` and publishes
the three exes, `update.txt` and `update.sig` next to the ZIP and `Feder-Setup-<version>.exe`.
Without the secret the workflow stops. Before publishing, the workflow installs and removes the
setup silently (`scripts/installer-test.ps1`).

**Key handling.** The key pair was created with
`cargo run -p feder-win --example update-sign -- keygen <file>`. The private key belongs only in
the GitHub secret and a safe backup (password manager), never in the repository. If it is lost,
a new pair needs a release with the new public key; installed copies with the old key then have
to be updated by hand once.

## Testing locally

```powershell
# 1. A copy of the current build in a test folder, e.g. portable-test\.
# 2. A newer build (temporarily raise the version in Cargo.toml) in update-server\, then:
$env:FEDER_UPDATE_KEY = (Get-Content <private key file> -Raw).Trim()
cargo run -p feder-win --example update-sign -- manifest 0.1.1 update-server update-server
python -m http.server 8765 --bind 127.0.0.1 --directory update-server
# 3. Start the test copy against the local server:
$env:FEDER_UPDATE_URL = "http://127.0.0.1:8765/"
.\portable-test\feder-tray.exe
```

`FEDER_UPDATE_URL` only changes where Feder looks; the signature is still checked against the
built-in key.
