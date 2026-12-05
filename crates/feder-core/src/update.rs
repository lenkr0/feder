//! Updates: version numbers and the manifest of a release.
//!
//! A release carries `update.txt`: the manifest below (TOML) followed by a
//! last line `signature = "<128 hex digits>"`, an ECDSA P-256 signature
//! (`r || s`) over the exact bytes above that line. Feder checks the
//! signature with the public key built into it before it trusts the
//! version, size or hash in the manifest (see `feder_win::update`).
//!
//! The manifest describes the release's setup (`Feder-Setup-<version>.exe`):
//! an update loads it, checks size and SHA-256 and lets it replace the
//! files, for installed and portable copies alike.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Feder's exes (leftover `*.old` files of older updates are removed).
pub const FILES: &[&str] = &["feder-tray.exe", "feder-config.exe", "feder-probe.exe"];
/// Largest setup an update loads.
pub const MAX_SETUP_SIZE: u64 = 128 * 1024 * 1024;
/// Largest manifest Feder reads.
pub const MAX_MANIFEST_LEN: usize = 16 * 1024;
/// Format number of the manifest (1 listed the exes, up to Feder 0.1.0).
const FORMAT: u32 = 2;
/// Start of the signature line, the last line of `update.txt`.
const SIGNATURE: &str = "signature = \"";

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

/// The signed description of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: Version,
    /// Size of the setup in bytes.
    pub size: u64,
    /// SHA-256 of the setup.
    pub sha256: [u8; 32],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    format: u32,
    version: String,
    setup: String,
    size: u64,
    sha256: String,
}

/// File name of a release's setup.
pub fn setup_name(version: Version) -> String {
    format!("Feder-Setup-{version}.exe")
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

/// A signature as 128 hex digits.
pub fn parse_signature(text: &str) -> Option<[u8; 64]> {
    unhex(text)?.try_into().ok()
}

/// Splits `update.txt` into the signed part (everything above the last
/// line, as it is) and the signature in that last line.
pub fn split_signed(file: &str) -> Option<(&str, [u8; 64])> {
    let file = file.strip_suffix('\n').unwrap_or(file);
    let start = file.rfind('\n').map_or(0, |i| i + 1);
    let (body, last) = file.split_at(start);
    let digits = last
        .trim_end_matches('\r')
        .strip_prefix(SIGNATURE)?
        .strip_suffix('"')?;
    Some((body, parse_signature(digits)?))
}

/// The last line of `update.txt` for `signature`.
pub fn signature_line(signature: &[u8; 64]) -> String {
    format!("{SIGNATURE}{}\"\n", hex(signature))
}

impl Manifest {
    /// File name of the setup in the release.
    pub fn setup_name(&self) -> String {
        setup_name(self.version)
    }

    /// Reads and checks a manifest (the signed part of `update.txt`): known
    /// format, the setup of this version with a plausible size and a
    /// SHA-256.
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
        if raw.setup != setup_name(version) {
            return Err(format!("`{}` is not the setup of {version}", raw.setup));
        }
        if raw.size < 1024 || raw.size > MAX_SETUP_SIZE {
            return Err("the setup has an odd size".into());
        }
        let sha256 = unhex(&raw.sha256)
            .and_then(|b| <[u8; 32]>::try_from(b).ok())
            .ok_or("the setup has no valid SHA-256")?;
        Ok(Manifest {
            version,
            size: raw.size,
            sha256,
        })
    }

    /// The signed part of `update.txt`; [`signature_line`] follows it.
    pub fn to_text(&self) -> String {
        format!(
            "# Feder update manifest. The last line signs everything above it.\n\
             format = {FORMAT}\nversion = \"{}\"\nsetup = \"{}\"\nsize = {}\nsha256 = \"{}\"\n",
            self.version,
            self.setup_name(),
            self.size,
            hex(&self.sha256)
        )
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
            size: 14_000_000,
            sha256: [0xAB; 32],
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
        assert!(m.to_text().contains("setup = \"Feder-Setup-0.2.0.exe\""));
    }

    #[test]
    fn foreign_files_and_odd_entries_are_refused() {
        let text = manifest().to_text();
        for (from, to, why) in [
            ("Feder-Setup-0.2.0.exe", "..\\\\evil.exe", "path"),
            (
                "Feder-Setup-0.2.0.exe",
                "Feder-Setup-0.1.0.exe",
                "other version",
            ),
            ("size = 14000000", "size = 0", "empty"),
            ("size = 14000000", "size = 999999999999", "huge"),
            ("format = 2", "format = 1", "format"),
            ("version = \"0.2.0\"", "version = \"next\"", "version"),
        ] {
            let broken = text.replacen(from, to, 1);
            assert!(Manifest::parse(&broken).is_err(), "{why}");
        }
        let short = text.replacen(&"ab".repeat(32), "ab", 1);
        assert!(Manifest::parse(&short).is_err(), "short hash");
        let extra = format!("{text}\n[[file]]\nname = \"feder-tray.exe\"\n");
        assert!(Manifest::parse(&extra).is_err(), "unknown fields");
    }

    #[test]
    fn the_signature_is_the_last_line() {
        let body = manifest().to_text();
        let file = format!("{body}{}", signature_line(&[0x0F; 64]));
        assert_eq!(split_signed(&file), Some((body.as_str(), [0x0F; 64])));
        // Without the final newline, and with Windows line ends in the line.
        let crlf = file.trim_end().to_owned() + "\r\n";
        assert_eq!(split_signed(&crlf).map(|(_, s)| s), Some([0x0F; 64]));
        assert_eq!(split_signed(&body), None, "no signature line");
        let moved = format!("{}{body}", signature_line(&[0x0F; 64]));
        assert_eq!(split_signed(&moved), None, "not the last line");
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
        assert_eq!(parse_signature("0f0f"), None);
        assert_eq!(parse_signature(&"zz".repeat(64)), None);
    }
}
