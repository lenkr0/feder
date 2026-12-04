//! Updating the portable exes from Feder's GitHub releases.
//!
//! 1. [`check`] loads `update.txt` and `update.sig` of the latest release and
//!    trusts the manifest only if the signature matches [`PUBLIC_KEY`].
//! 2. [`download`] loads every listed file into a staging folder and checks
//!    its size and SHA-256 against the signed manifest.
//! 3. [`install`] renames each running exe to `*.old` (Windows allows that)
//!    and copies the new one in its place; on any error it puts the old
//!    files back. [`cleanup`] removes the `*.old` files on the next start.
//!
//! `FEDER_UPDATE_URL` replaces the GitHub address for tests.

use std::path::{Path, PathBuf};

use feder_core::update::{self, FileEntry, Manifest, Version};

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
    /// `update.sig` does not match the manifest.
    BadSignature,
    BadManifest(String),
    /// A downloaded file does not match the manifest.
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

/// Checks a manifest against its signature and `key`, then reads it.
pub fn verified_manifest(text: &[u8], sig: &[u8], key: &[u8; 64]) -> Result<Manifest, UpdateError> {
    let signature = std::str::from_utf8(sig)
        .ok()
        .and_then(update::parse_signature)
        .ok_or(UpdateError::BadSignature)?;
    if !crypto::verify_p256(key, text, &signature) {
        return Err(UpdateError::BadSignature);
    }
    let text = std::str::from_utf8(text).map_err(|e| UpdateError::BadManifest(e.to_string()))?;
    Manifest::parse(text).map_err(UpdateError::BadManifest)
}

/// Loads and verifies the manifest of the newest release.
pub fn check(base: &str) -> Result<Manifest, UpdateError> {
    let agent = user_agent();
    let text = http::get(
        &format!("{base}update.txt"),
        &agent,
        update::MAX_MANIFEST_LEN as u64,
        &mut |_| {},
    )?;
    let sig = http::get(&format!("{base}update.sig"), &agent, 1024, &mut |_| {})?;
    verified_manifest(&text, &sig, &PUBLIC_KEY)
}

fn matches(path: &Path, entry: &FileEntry) -> bool {
    std::fs::read(path).is_ok_and(|data| {
        data.len() as u64 == entry.size && crypto::sha256(&data).is_ok_and(|h| h == entry.sha256)
    })
}

/// Downloads the files of `manifest` into `dir\<version>` (files already
/// there and correct are kept) and returns that folder. `progress` gets the
/// bytes done and the total.
pub fn download(
    base: &str,
    manifest: &Manifest,
    dir: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, UpdateError> {
    let stage = dir.join(manifest.version.to_string());
    std::fs::create_dir_all(&stage)?;
    let total: u64 = manifest.files.iter().map(|f| f.size).sum();
    let mut done = 0u64;
    let agent = user_agent();
    for entry in &manifest.files {
        let target = stage.join(&entry.name);
        if !matches(&target, entry) {
            let data = http::get(
                &format!("{base}{}", entry.name),
                &agent,
                entry.size,
                &mut |n| progress(done + n, total),
            )?;
            if data.len() as u64 != entry.size || crypto::sha256(&data).ok() != Some(entry.sha256) {
                return Err(UpdateError::BadFile(entry.name.clone()));
            }
            let part = stage.join(format!("{}.part", entry.name));
            std::fs::write(&part, &data)?;
            std::fs::rename(&part, &target)?;
        }
        done += entry.size;
        progress(done, total);
    }
    Ok(stage)
}

fn old_name(name: &str) -> String {
    format!("{name}.old")
}

/// Replaces the exes in `target` with the verified files in `stage`. On an
/// error every file already replaced is put back.
pub fn install(stage: &Path, manifest: &Manifest, target: &Path) -> Result<(), UpdateError> {
    for entry in &manifest.files {
        if !matches(&stage.join(&entry.name), entry) {
            return Err(UpdateError::BadFile(entry.name.clone()));
        }
    }
    let mut replaced: Vec<&str> = Vec::new();
    let result = (|| -> std::io::Result<()> {
        for entry in &manifest.files {
            let dest = target.join(&entry.name);
            let old = target.join(old_name(&entry.name));
            let _ = std::fs::remove_file(&old);
            if dest.exists() {
                std::fs::rename(&dest, &old)?;
            }
            replaced.push(&entry.name);
            std::fs::copy(stage.join(&entry.name), &dest)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        for name in replaced {
            let dest = target.join(name);
            let old = target.join(old_name(name));
            if old.exists() {
                let _ = std::fs::remove_file(&dest);
                let _ = std::fs::rename(&old, &dest);
            }
        }
        return Err(e.into());
    }
    // An installed copy (Feder Setup) shows the new version under
    // "Installed apps".
    crate::install::update_version(target, &manifest.version.to_string());
    Ok(())
}

/// Removes the `*.old` exes an update left in `target` and finished
/// downloads in `downloads`. Files still in use stay until the next start.
pub fn cleanup(target: &Path, downloads: Option<&Path>) {
    for name in update::FILES {
        let old = target.join(old_name(name));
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

    fn manifest_for(files: &[(&str, &[u8])]) -> Manifest {
        Manifest {
            version: Version::parse("99.0.0").unwrap(),
            files: files
                .iter()
                .map(|(name, data)| FileEntry {
                    name: (*name).to_owned(),
                    size: data.len() as u64,
                    sha256: crypto::sha256(data).unwrap(),
                })
                .collect(),
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("feder-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_signed_manifests_are_trusted() {
        let (private, public) = crypto::generate_p256().unwrap();
        let text = manifest_for(&[("feder-tray.exe", b"new tray")]).to_text();
        let sig = update::hex(&crypto::sign_p256(&private, text.as_bytes()).unwrap());
        let m = verified_manifest(text.as_bytes(), sig.as_bytes(), &public).unwrap();
        assert_eq!(m.files[0].name, "feder-tray.exe");
        let forged = text.replace("99.0.0", "99.0.1");
        assert!(matches!(
            verified_manifest(forged.as_bytes(), sig.as_bytes(), &public),
            Err(UpdateError::BadSignature)
        ));
        assert!(matches!(
            verified_manifest(text.as_bytes(), b"nonsense", &public),
            Err(UpdateError::BadSignature)
        ));
    }

    #[test]
    fn install_replaces_and_cleanup_removes_the_old_files() {
        let (stage, target) = (temp("stage"), temp("target"));
        let m = manifest_for(&[
            ("feder-tray.exe", b"new tray"),
            ("feder-config.exe", b"new cfg"),
        ]);
        std::fs::write(stage.join("feder-tray.exe"), b"new tray").unwrap();
        std::fs::write(stage.join("feder-config.exe"), b"new cfg").unwrap();
        std::fs::write(target.join("feder-tray.exe"), b"old tray").unwrap();
        install(&stage, &m, &target).unwrap();
        assert_eq!(
            std::fs::read(target.join("feder-tray.exe")).unwrap(),
            b"new tray"
        );
        assert_eq!(
            std::fs::read(target.join("feder-config.exe")).unwrap(),
            b"new cfg"
        );
        assert_eq!(
            std::fs::read(target.join("feder-tray.exe.old")).unwrap(),
            b"old tray"
        );
        cleanup(&target, None);
        assert!(!target.join("feder-tray.exe.old").exists());
        let _ = std::fs::remove_dir_all(&stage);
        let _ = std::fs::remove_dir_all(&target);
    }

    #[test]
    fn a_wrong_file_is_never_installed() {
        let (stage, target) = (temp("stage-bad"), temp("target-bad"));
        let m = manifest_for(&[("feder-tray.exe", b"new tray")]);
        std::fs::write(stage.join("feder-tray.exe"), b"evil tray").unwrap();
        std::fs::write(target.join("feder-tray.exe"), b"old tray").unwrap();
        assert!(matches!(
            install(&stage, &m, &target),
            Err(UpdateError::BadFile(_))
        ));
        assert_eq!(
            std::fs::read(target.join("feder-tray.exe")).unwrap(),
            b"old tray"
        );
        let _ = std::fs::remove_dir_all(&stage);
        let _ = std::fs::remove_dir_all(&target);
    }
}
