//! Release tool for signed updates (not part of any shipped exe).
//!
//! ```text
//! update-sign keygen <private-key-file>
//!     Creates a key pair: writes the private key (hex X||Y||d) to the file
//!     and prints the public key for `feder_win::update::PUBLIC_KEY`.
//! update-sign manifest <version> <folder with the exes> <out folder>
//!     Writes update.txt for the exes and update.sig, signed with the hex
//!     private key in the environment variable FEDER_UPDATE_KEY.
//! ```

use std::path::Path;
use std::process::ExitCode;

use feder_core::update::{self, FileEntry, Manifest, Version};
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
        ["manifest", version, dir, out] => manifest(version, Path::new(dir), Path::new(out)),
        _ => Err("usage: update-sign keygen <file> | manifest <version> <dir> <out>".into()),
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

fn manifest(version: &str, dir: &Path, out: &Path) -> Result<(), String> {
    let version = Version::parse(version).ok_or("bad version")?;
    let key = std::env::var("FEDER_UPDATE_KEY").map_err(|_| "FEDER_UPDATE_KEY is not set")?;
    let key: [u8; 96] = update::unhex(&key)
        .and_then(|k| k.try_into().ok())
        .ok_or("FEDER_UPDATE_KEY is not 192 hex digits")?;
    let mut files = Vec::new();
    for name in update::FILES {
        let data = std::fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
        files.push(FileEntry {
            name: (*name).to_owned(),
            size: data.len() as u64,
            sha256: crypto::sha256(&data).map_err(|e| e.to_string())?,
        });
    }
    let text = Manifest { version, files }.to_text();
    let signature = crypto::sign_p256(&key, text.as_bytes()).map_err(|e| e.to_string())?;
    // Check against the public key in the key before publishing anything.
    let public: [u8; 64] = key[..64].try_into().map_err(|_| "key")?;
    if !crypto::verify_p256(&public, text.as_bytes(), &signature) {
        return Err("the signature does not verify".into());
    }
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    std::fs::write(out.join("update.txt"), &text).map_err(|e| e.to_string())?;
    std::fs::write(out.join("update.sig"), update::hex(&signature) + "\n")
        .map_err(|e| e.to_string())?;
    println!(
        "update.txt and update.sig for {version} written to {}",
        out.display()
    );
    Ok(())
}
