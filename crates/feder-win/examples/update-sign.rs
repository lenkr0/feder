//! Release tool for signed updates (not part of any shipped exe).
//!
//! ```text
//! update-sign keygen <private-key-file>
//!     Creates a key pair: writes the private key (hex X||Y||d) to the file
//!     and prints the public key for `feder_win::update::PUBLIC_KEY`.
//! update-sign manifest <version> <Feder-Setup-<version>.exe> <update.txt>
//!     Writes update.txt for the setup, signed (last line) with the hex
//!     private key in the environment variable FEDER_UPDATE_KEY.
//! ```

use std::path::Path;
use std::process::ExitCode;

use feder_core::update::{self, Manifest, Version};
use feder_win::crypto;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["keygen", file] => keygen(Path::new(file)),
        ["manifest", version, setup, out] => manifest(version, Path::new(setup), Path::new(out)),
        _ => Err(
            "usage: update-sign keygen <file> | manifest <version> <setup.exe> <update.txt>".into(),
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("update-sign: {e}");
            ExitCode::FAILURE
        }
    }
}

fn keygen(file: &Path) -> Result<(), String> {
    if file.exists() {
        return Err(format!("{} exists; not overwriting a key", file.display()));
    }
    let (private, public) = crypto::generate_p256().map_err(|e| e.to_string())?;
    std::fs::write(file, update::hex(&private) + "\n").map_err(|e| e.to_string())?;
    println!("private key written to {}", file.display());
    println!("pub const PUBLIC_KEY: [u8; 64] = {public:#04x?};");
    Ok(())
}

fn manifest(version: &str, setup: &Path, out: &Path) -> Result<(), String> {
    let version = Version::parse(version).ok_or("bad version")?;
    let key = std::env::var("FEDER_UPDATE_KEY").map_err(|_| "FEDER_UPDATE_KEY is not set")?;
    let key: [u8; 96] = update::unhex(&key)
        .and_then(|k| k.try_into().ok())
        .ok_or("FEDER_UPDATE_KEY is not 192 hex digits")?;
    let name = setup
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if name != update::setup_name(version) {
        return Err(format!("{name} is not {}", update::setup_name(version)));
    }
    let data = std::fs::read(setup).map_err(|e| format!("{}: {e}", setup.display()))?;
    let manifest = Manifest {
        version,
        size: data.len() as u64,
        sha256: crypto::sha256(&data).map_err(|e| e.to_string())?,
    };
    let body = manifest.to_text();
    // The manifest must read back exactly (size limits and all).
    if Manifest::parse(&body).as_ref() != Ok(&manifest) {
        return Err("the manifest does not read back".into());
    }
    let signature = crypto::sign_p256(&key, body.as_bytes()).map_err(|e| e.to_string())?;
    // Check against the public key in the key before publishing anything.
    let public: [u8; 64] = key[..64].try_into().map_err(|_| "key")?;
    if !crypto::verify_p256(&public, body.as_bytes(), &signature) {
        return Err("the signature does not verify".into());
    }
    let file = body + &update::signature_line(&signature);
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(out, file).map_err(|e| e.to_string())?;
    println!("{} for {version} written", out.display());
    Ok(())
}
