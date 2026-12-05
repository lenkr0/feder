//! Updating Feder from its GitHub releases.
//!
//! 1. [`check`] loads `update.txt` of the latest release and trusts the
//!    manifest only if its signature line matches [`PUBLIC_KEY`].
//! 2. [`download`] loads the release's setup and checks its size and SHA-256
//!    against the signed manifest.
//! 3. [`start_setup`] starts it in update mode for this folder: it ends
//!    Feder, replaces the files (an installed copy also gets its new version
//!    under "Installed apps", a portable copy stays portable) and starts
//!    Feder again.
//!
//! `FEDER_UPDATE_URL` replaces the GitHub address for tests.

use std::path::{Path, PathBuf};

use feder_core::update::{self, Manifest, Version};

use crate::crypto;
use crate::http::{self, HttpError};

/// Where the newest release's files are.
pub const RELEASES: &str = "https://github.com/lenkr0/feder/releases/latest/download/";

/// Public key (`X || Y`) of the release signature. The matching private key
/// is the repository secret `FEDER_UPDATE_KEY`.
pub const PUBLIC_KEY: [u8; 64] = [
    0x33, 0x11, 0xDF, 0x87, 0x33, 0x08, 0x8D, 0x74, 0x1A, 0x74, 0x4F, 0x7D, 0x14, 0x94, 0x8E, 0xC0,
    0x90, 0x22, 0xAC, 0x05, 0x63, 0xE2, 0xF2, 0xA4, 0xC2, 0x78, 0x44, 0xBD, 0xD9, 0xCC, 0x90, 0x97,
    0x4C, 0x41, 0xA0, 0x88, 0xEC, 0xB4, 0x9C, 0xC9, 0x80, 0xAB, 0xAA, 0x99, 0x3F, 0x76, 0x66, 0x93,
    0x33, 0x01, 0xA6, 0x23, 0x1F, 0x14, 0x4C, 0xBD, 0x54, 0x30, 0x1F, 0x68, 0x56, 0xBD, 0xCA, 0x47,
];

/// A failed update step.
#[derive(Debug)]
pub enum UpdateError {
    Http(HttpError),
    /// There is no release with update files yet (or it is not public).
    NotPublished,
    /// The signature line does not match the manifest.
    BadSignature,
    BadManifest(String),
    /// The downloaded setup does not match the manifest.
    BadFile(String),
    Io(std::io::Error),
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UpdateError::Http(e) => write!(f, "{e}"),
            UpdateError::NotPublished => f.write_str("no published release with update files"),
            UpdateError::BadSignature => f.write_str("the release signature does not match"),
            UpdateError::BadManifest(e) => write!(f, "invalid update manifest: {e}"),
            UpdateError::BadFile(name) => write!(f, "{name} does not match the manifest"),
            UpdateError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for UpdateError {}

impl From<HttpError> for UpdateError {
    fn from(e: HttpError) -> Self {
        match e {
            HttpError::Status(404) => UpdateError::NotPublished,
            e => UpdateError::Http(e),
        }
    }
}

impl From<std::io::Error> for UpdateError {
    fn from(e: std::io::Error) -> Self {
        UpdateError::Io(e)
    }
}

/// The release address: `FEDER_UPDATE_URL` or [`RELEASES`], ending in `/`.
pub fn base_url() -> String {
    let mut base = std::env::var("FEDER_UPDATE_URL").unwrap_or_else(|_| RELEASES.to_owned());
    if !base.ends_with('/') {
        base.push('/');
    }
    base
}

fn user_agent() -> String {
    format!("Feder/{}", Version::current())
}

/// Checks `update.txt` against its signature line and `key`, then reads the
/// manifest.
pub fn verified_manifest(file: &[u8], key: &[u8; 64]) -> Result<Manifest, UpdateError> {
    let file = std::str::from_utf8(file).map_err(|e| UpdateError::BadManifest(e.to_string()))?;
    let (body, signature) = update::split_signed(file).ok_or(UpdateError::BadSignature)?;
    if !crypto::verify_p256(key, body.as_bytes(), &signature) {
        return Err(UpdateError::BadSignature);
    }
    Manifest::parse(body).map_err(UpdateError::BadManifest)
}

/// Loads and verifies the manifest of the newest release.
pub fn check(base: &str) -> Result<Manifest, UpdateError> {
    let file = http::get(
        &format!("{base}update.txt"),
        &user_agent(),
        update::MAX_MANIFEST_LEN as u64,
        &mut |_| {},
    )?;
    verified_manifest(&file, &PUBLIC_KEY)
}

/// Whether `data` is the setup `manifest` describes.
fn is_setup(data: &[u8], manifest: &Manifest) -> bool {
    data.len() as u64 == manifest.size && crypto::sha256(data).is_ok_and(|h| h == manifest.sha256)
}

/// Downloads the setup of `manifest` into `dir\<version>` (kept if it is
/// already there and correct) and returns its path. `progress` gets the
/// bytes done and the total.
pub fn download(
    base: &str,
    manifest: &Manifest,
    dir: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, UpdateError> {
    let name = manifest.setup_name();
    let stage = dir.join(manifest.version.to_string());
    std::fs::create_dir_all(&stage)?;
    let target = stage.join(&name);
    if std::fs::read(&target).is_ok_and(|data| is_setup(&data, manifest)) {
        progress(manifest.size, manifest.size);
        return Ok(target);
    }
    let data = http::get(
        &format!("{base}{name}"),
        &user_agent(),
        manifest.size,
        &mut |n| progress(n, manifest.size),
    )?;
    if !is_setup(&data, manifest) {
        return Err(UpdateError::BadFile(name));
    }
    let part = stage.join(format!("{name}.part"));
    std::fs::write(&part, &data)?;
    std::fs::rename(&part, &target)?;
    Ok(target)
}

/// Starts the downloaded `setup` in update mode for the Feder in `target`.
/// The caller then exits so its exe can be replaced; the setup waits for
/// that and starts Feder again afterwards.
pub fn start_setup(setup: &Path, target: &Path) -> Result<(), UpdateError> {
    std::process::Command::new(setup)
        .arg("--update")
        .arg(format!("--dir={}", target.display()))
        .arg(format!("--from={}", Version::current()))
        .spawn()?;
    Ok(())
}

/// Removes `*.old` exes older updates left in `target` and finished
/// downloads in `downloads`. Files still in use stay until the next start.
pub fn cleanup(target: &Path, downloads: Option<&Path>) {
    for name in update::FILES {
        let old = target.join(format!("{name}.old"));
        if old.exists() && std::fs::remove_file(&old).is_ok() {
            log::info!("removed {}", old.display());
        }
    }
    if let Some(dir) = downloads
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            let keep = entry
                .file_name()
                .to_str()
                .and_then(Version::parse)
                .is_some_and(|v| v > Version::current());
            if !keep {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// The folder of the running exe.
pub fn install_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed(manifest: &Manifest, private: &[u8; 96]) -> String {
        let body = manifest.to_text();
        let signature = crypto::sign_p256(private, body.as_bytes()).unwrap();
        body + &update::signature_line(&signature)
    }

    fn manifest_for(setup: &[u8]) -> Manifest {
        Manifest {
            version: Version::parse("99.0.0").unwrap(),
            size: setup.len() as u64,
            sha256: crypto::sha256(setup).unwrap(),
        }
    }

    #[test]
    fn only_signed_manifests_are_trusted() {
        let (private, public) = crypto::generate_p256().unwrap();
        let setup = vec![7u8; 4096];
        let file = signed(&manifest_for(&setup), &private);
        let m = verified_manifest(file.as_bytes(), &public).unwrap();
        assert_eq!(m.setup_name(), "Feder-Setup-99.0.0.exe");
        let forged = file.replace("99.0.0", "99.0.1");
        assert!(matches!(
            verified_manifest(forged.as_bytes(), &public),
            Err(UpdateError::BadSignature)
        ));
        let unsigned = manifest_for(&setup).to_text();
        assert!(matches!(
            verified_manifest(unsigned.as_bytes(), &public),
            Err(UpdateError::BadSignature)
        ));
        let (_, other) = crypto::generate_p256().unwrap();
        assert!(matches!(
            verified_manifest(file.as_bytes(), &other),
            Err(UpdateError::BadSignature)
        ));
    }

    #[test]
    fn only_the_described_setup_matches() {
        let setup = vec![7u8; 4096];
        let m = manifest_for(&setup);
        assert!(is_setup(&setup, &m));
        let mut evil = setup.clone();
        evil[100] ^= 1;
        assert!(!is_setup(&evil, &m));
        assert!(!is_setup(&setup[..4000], &m));
    }

    #[test]
    fn cleanup_removes_old_exes() {
        let dir = std::env::temp_dir().join(format!("feder-update-clean-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("feder-tray.exe.old"), b"old").unwrap();
        std::fs::write(dir.join("feder-tray.exe"), b"new").unwrap();
        cleanup(&dir, None);
        assert!(!dir.join("feder-tray.exe.old").exists());
        assert!(dir.join("feder-tray.exe").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
