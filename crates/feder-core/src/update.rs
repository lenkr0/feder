//! Updates: version numbers and the manifest of a release.
//!
//! A release carries `update.txt` (the manifest below, TOML) and
//! `update.sig` (an ECDSA P-256 signature over the exact bytes of
//! `update.txt`, as 128 hex digits `r || s`). Feder checks the signature
//! with the public key built into it before it trusts any name, size or
//! hash in the manifest (see `feder_win::update`).

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Files an update may replace; nothing else is ever written.
pub const FILES: &[&str] = &["feder-tray.exe", "feder-config.exe", "feder-probe.exe"];
/// Largest file of an update.
pub const MAX_FILE_SIZE: u64 = 64 * 1024 * 1024;
/// Largest manifest Feder reads.
pub const MAX_MANIFEST_LEN: usize = 16 * 1024;
/// Format number of the manifest.
const FORMAT: u32 = 1;

/// A version number `major.minor.patch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// Parses "1.2.3" (an optional leading "v" is accepted).
    pub fn parse(s: &str) -> Option<Version> {
        let mut parts = s.trim().trim_start_matches('v').split('.');
        let mut next = || parts.next()?.parse().ok();
        let version = Version {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        parts.next().is_none().then_some(version)
    }

    /// The version of this build.
    pub fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version {
            major: 0,
            minor: 0,
            patch: 0,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// One file of an update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub size: u64,
    pub sha256: [u8; 32],
}

/// The signed description of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: Version,
    pub files: Vec<FileEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    format: u32,
    version: String,
    file: Vec<RawFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    name: String,
    size: u64,
    sha256: String,
}

/// Lower-case hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Bytes from hex (either case); `None` for anything else.
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// The signature from the text of `update.sig`.
pub fn parse_signature(text: &str) -> Option<[u8; 64]> {
    unhex(text)?.try_into().ok()
}

impl Manifest {
    /// Reads and checks a manifest: known format, only the files in
    /// [`FILES`], each once, with a plausible size and a SHA-256.
    pub fn parse(text: &str) -> Result<Manifest, String> {
        if text.len() > MAX_MANIFEST_LEN {
            return Err("the manifest is too large".into());
        }
        let raw: RawManifest = toml::from_str(text).map_err(|e| e.to_string())?;
        if raw.format != FORMAT {
            return Err(format!("unknown manifest format {}", raw.format));
        }
        let version =
            Version::parse(&raw.version).ok_or_else(|| format!("bad version `{}`", raw.version))?;
        if raw.file.is_empty() {
            return Err("the manifest lists no files".into());
        }
        let mut files: Vec<FileEntry> = Vec::new();
        for f in raw.file {
            if !FILES.contains(&f.name.as_str()) {
                return Err(format!("`{}` is not a Feder file", f.name));
            }
            if files.iter().any(|e| e.name == f.name) {
                return Err(format!("`{}` is listed twice", f.name));
            }
            if f.size == 0 || f.size > MAX_FILE_SIZE {
                return Err(format!("`{}` has an odd size", f.name));
            }
            let sha256 = unhex(&f.sha256)
                .and_then(|b| <[u8; 32]>::try_from(b).ok())
                .ok_or_else(|| format!("`{}` has no valid SHA-256", f.name))?;
            files.push(FileEntry {
                name: f.name,
                size: f.size,
                sha256,
            });
        }
        Ok(Manifest { version, files })
    }

    /// The manifest as written into a release.
    pub fn to_text(&self) -> String {
        let mut s = format!(
            "# Feder update manifest, signed by update.sig\nformat = {FORMAT}\nversion = \"{}\"\n",
            self.version
        );
        for f in &self.files {
            s.push_str(&format!(
                "\n[[file]]\nname = \"{}\"\nsize = {}\nsha256 = \"{}\"\n",
                f.name,
                f.size,
                hex(&f.sha256)
            ));
        }
        s
    }
}

/// How old the last successful check may get before the next one.
pub const CHECK_INTERVAL_SECS: u64 = 20 * 60 * 60;

/// What the tray and the configuration window know about updates, kept in
/// `%LOCALAPPDATA%\Feder\update.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct UpdateState {
    /// Unix time of the last successful check.
    pub checked: Option<u64>,
    /// A newer version found by that check.
    pub available: Option<String>,
    /// The version the tray has already announced.
    pub notified: Option<String>,
}

impl UpdateState {
    /// The state from `path`; missing or broken files give the default.
    pub fn load(path: &Path) -> UpdateState {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }

    /// The available version, if it is newer than this build.
    pub fn newer(&self) -> Option<Version> {
        self.available
            .as_deref()
            .and_then(Version::parse)
            .filter(|v| *v > Version::current())
    }

    /// Is a check due at `now` (also after the clock was set back)?
    pub fn due(&self, now: u64) -> bool {
        self.checked
            .is_none_or(|t| now < t || now - t >= CHECK_INTERVAL_SECS)
    }
}

/// Seconds since 1970.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest {
            version: Version::parse("0.2.0").unwrap(),
            files: vec![
                FileEntry {
                    name: "feder-tray.exe".into(),
                    size: 600_000,
                    sha256: [0xAB; 32],
                },
                FileEntry {
                    name: "feder-config.exe".into(),
                    size: 6_000_000,
                    sha256: [0x01; 32],
                },
            ],
        }
    }

    #[test]
    fn versions_compare_by_number() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert_eq!(v("v1.2.3").to_string(), "1.2.3");
        assert_eq!(Version::parse("1.2"), None);
        assert_eq!(Version::parse("1.2.3.4"), None);
        assert_eq!(Version::parse("1.x.3"), None);
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn manifests_round_trip() {
        let m = manifest();
        assert_eq!(Manifest::parse(&m.to_text()).unwrap(), m);
    }

    #[test]
    fn foreign_files_and_odd_entries_are_refused() {
        let text = manifest().to_text();
        for (from, to, why) in [
            ("feder-tray.exe", "..\\\\evil.exe", "path"),
            ("feder-config.exe", "feder-tray.exe", "twice"),
            ("size = 600000", "size = 0", "empty"),
            ("format = 1", "format = 2", "format"),
            ("version = \"0.2.0\"", "version = \"next\"", "version"),
        ] {
            let broken = text.replacen(from, to, 1);
            assert!(Manifest::parse(&broken).is_err(), "{why}");
        }
        let short = text.replacen(&"ab".repeat(32), "ab", 1);
        assert!(Manifest::parse(&short).is_err(), "short hash");
    }

    #[test]
    fn checks_once_a_day_and_after_clock_changes() {
        let hour = 60 * 60;
        let now = 1_800_000_000;
        let at = |t| UpdateState {
            checked: Some(t),
            ..UpdateState::default()
        };
        assert!(UpdateState::default().due(now));
        assert!(!at(now - hour).due(now));
        assert!(!at(now - 19 * hour).due(now));
        assert!(at(now - 20 * hour).due(now));
        assert!(at(now + hour).due(now), "clock set back");
    }

    #[test]
    fn only_newer_versions_count() {
        let state = |v: &str| UpdateState {
            available: Some(v.into()),
            ..UpdateState::default()
        };
        assert_eq!(state("999.0.0").newer(), Version::parse("999.0.0"));
        assert_eq!(state(env!("CARGO_PKG_VERSION")).newer(), None);
        assert_eq!(state("0.0.1").newer(), None);
        assert_eq!(state("garbage").newer(), None);
    }

    #[test]
    fn signatures_are_128_hex_digits() {
        let sig = "0f".repeat(64);
        assert_eq!(parse_signature(&sig), Some([0x0F; 64]));
        assert_eq!(parse_signature(&format!("{sig}\n")), Some([0x0F; 64]));
        assert_eq!(parse_signature("0f0f"), None);
        assert_eq!(parse_signature(&"zz".repeat(64)), None);
    }
}
