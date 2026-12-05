//! The program files inside the setup: deflate-compressed and appended to
//! the setup program itself. Windows loads only the PE part; the appendix is
//! left alone when the program starts.
//!
//! Layout: `<setup program> <compressed archive> <trailer, 32 bytes>`. The
//! trailer holds `FEDERSTP`, the length of the program part, the length of
//! the archive and an FNV-1a checksum of the archive. The archive is a
//! sequence of entries `u16 path length, path (UTF-8, with /), u64 length,
//! data`.
//!
//! Without an appendix the same file is the uninstaller (`uninstall.exe`).
//!
//! Adapted from Hora (https://github.com/lenkr0/hora, crates/setup/src/
//! payload.rs), MIT License, by the same author; Hora uses xz, Feder deflate.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"FEDERSTP";
const TRAILER: u64 = 32;
/// Largest unpacked archive the setup accepts.
const MAX_UNPACKED: usize = 256 * 1024 * 1024;

fn damaged() -> String {
    feder_core::tr!(
        "The setup file is damaged. Please download it again.",
        "Die Setup-Datei ist beschädigt. Bitte lade sie noch einmal herunter."
    )
    .to_owned()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Relative path with `/`.
    pub path: String,
    pub data: Vec<u8>,
}

/// What a setup file carries.
#[derive(Debug)]
pub struct Payload {
    pub files: Vec<File>,
    /// Length of the program part (copied as the uninstaller).
    pub stub_len: u64,
}

impl Payload {
    pub fn total_size(&self) -> u64 {
        self.files.iter().map(|f| f.data.len() as u64).sum()
    }
}

fn fnv1a(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in data {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn archive(files: &[File]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for f in files {
        let path = f.path.as_bytes();
        let len = u16::try_from(path.len()).map_err(|_| format!("path too long: {}", f.path))?;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(path);
        out.extend_from_slice(&(f.data.len() as u64).to_le_bytes());
        out.extend_from_slice(&f.data);
    }
    Ok(out)
}

fn unarchive(mut data: &[u8]) -> Result<Vec<File>, String> {
    let mut files = Vec::new();
    let take = |data: &mut &[u8], n: usize| -> Result<Vec<u8>, String> {
        if data.len() < n {
            return Err(damaged());
        }
        let (head, rest) = data.split_at(n);
        *data = rest;
        Ok(head.to_vec())
    };
    while !data.is_empty() {
        let len = u16::from_le_bytes(take(&mut data, 2)?.try_into().unwrap_or_default());
        let path = String::from_utf8(take(&mut data, usize::from(len))?).map_err(|_| damaged())?;
        if path.is_empty()
            || path.contains("..")
            || path.starts_with('/')
            || path.contains(':')
            || path.contains('\\')
        {
            return Err(format!("invalid path in the setup: {path}"));
        }
        let size = u64::from_le_bytes(take(&mut data, 8)?.try_into().unwrap_or_default());
        let size = usize::try_from(size).map_err(|_| damaged())?;
        files.push(File {
            path,
            data: take(&mut data, size)?,
        });
    }
    Ok(files)
}

/// All files directly in `dir`, sorted by name.
pub fn collect(dir: &Path) -> Result<Vec<File>, String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(File { path: name, data })
        })
        .collect()
}

/// Builds a setup file: the program part `stub` plus the compressed `files`.
pub fn pack(stub: &[u8], files: &[File]) -> Result<Vec<u8>, String> {
    let raw = archive(files)?;
    let compressed = miniz_oxide::deflate::compress_to_vec(&raw, 10);
    let mut out = Vec::with_capacity(stub.len() + compressed.len() + TRAILER as usize);
    out.extend_from_slice(stub);
    out.extend_from_slice(&compressed);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(stub.len() as u64).to_le_bytes());
    out.extend_from_slice(&(compressed.len() as u64).to_le_bytes());
    out.extend_from_slice(&fnv1a(&compressed).to_le_bytes());
    Ok(out)
}

/// `feder-setup --pack <folder> <target.exe>`: this program plus the files
/// in the folder as a new setup file.
pub fn pack_command(dir: &Path, target: &Path) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let stub_len = match trailer(&exe)? {
        Some((len, _)) => len,
        None => std::fs::metadata(&exe).map_err(|e| e.to_string())?.len(),
    };
    let stub = stub_bytes(&exe, stub_len)?;
    let files = collect(dir)?;
    let raw: u64 = files.iter().map(|f| f.data.len() as u64).sum();
    let packed = pack(&stub, &files)?;
    std::fs::write(target, &packed).map_err(|e| format!("{}: {e}", target.display()))?;
    Ok(format!(
        "{} files, {:.1} MB -> {:.1} MB (setup program {:.1} MB)",
        files.len(),
        raw as f64 / 1e6,
        packed.len() as f64 / 1e6,
        stub_len as f64 / 1e6
    ))
}

/// (length of the program part, length of the archive), if there is an
/// appendix.
fn trailer(exe: &Path) -> Result<Option<(u64, u64)>, String> {
    let mut file = std::fs::File::open(exe).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    if len < TRAILER {
        return Ok(None);
    }
    let mut tail = [0u8; TRAILER as usize];
    file.seek(SeekFrom::Start(len - TRAILER))
        .and_then(|_| file.read_exact(&mut tail))
        .map_err(|e| e.to_string())?;
    if &tail[..8] != MAGIC {
        return Ok(None);
    }
    let num = |i: usize| u64::from_le_bytes(tail[i..i + 8].try_into().unwrap_or_default());
    let (stub_len, packed_len) = (num(8), num(16));
    if stub_len
        .checked_add(packed_len)
        .and_then(|n| n.checked_add(TRAILER))
        != Some(len)
    {
        return Err(damaged());
    }
    Ok(Some((stub_len, packed_len)))
}

/// The appendix of `exe`; `None` without one (the uninstaller).
pub fn read(exe: &Path) -> Result<Option<Payload>, String> {
    let Some((stub_len, packed_len)) = trailer(exe)? else {
        return Ok(None);
    };
    let mut file = std::fs::File::open(exe).map_err(|e| e.to_string())?;
    let mut packed = vec![0u8; usize::try_from(packed_len).map_err(|_| damaged())?];
    file.seek(SeekFrom::Start(stub_len))
        .and_then(|_| file.read_exact(&mut packed))
        .map_err(|e| e.to_string())?;
    let mut sum = [0u8; 8];
    file.seek(SeekFrom::End(-8))
        .and_then(|_| file.read_exact(&mut sum))
        .map_err(|e| e.to_string())?;
    if fnv1a(&packed) != u64::from_le_bytes(sum) {
        return Err(damaged());
    }
    let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, MAX_UNPACKED)
        .map_err(|_| damaged())?;
    Ok(Some(Payload {
        files: unarchive(&raw)?,
        stub_len,
    }))
}

/// The program part of `exe` (becomes `uninstall.exe`).
pub fn stub_bytes(exe: &Path, stub_len: u64) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    std::fs::File::open(exe)
        .map_err(|e| e.to_string())?
        .take(stub_len)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("feder-setup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trip_through_a_file() {
        let dir = temp("payload");
        let files = vec![
            File {
                path: "feder-tray.exe".into(),
                data: (0..200_000u32)
                    .flat_map(|n| (n % 251).to_le_bytes())
                    .collect(),
            },
            File {
                path: "LICENSE".into(),
                data: b"GPL\n".repeat(1000),
            },
        ];
        let stub = b"MZ-stub-bytes".to_vec();
        let packed = pack(&stub, &files).unwrap();
        assert!(packed.len() < 200_000, "compressed");
        let exe = dir.join("setup.exe");
        std::fs::write(&exe, &packed).unwrap();
        let payload = read(&exe).unwrap().unwrap();
        assert_eq!(payload.files, files);
        assert_eq!(payload.stub_len, stub.len() as u64);
        assert_eq!(stub_bytes(&exe, payload.stub_len).unwrap(), stub);

        // Without an appendix: no payload (the uninstaller).
        std::fs::write(&exe, &stub).unwrap();
        assert!(read(&exe).unwrap().is_none());

        // A flipped byte is noticed.
        let mut broken = packed.clone();
        broken[stub.len() + 10] ^= 0xff;
        std::fs::write(&exe, &broken).unwrap();
        assert!(read(&exe).unwrap_err().contains("damaged"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paths_outside_the_folder_are_refused() {
        for path in ["../evil.exe", "C:evil.exe", "sub\\evil.exe", "/evil.exe"] {
            let bad = archive(&[File {
                path: path.into(),
                data: vec![1],
            }])
            .unwrap();
            assert!(unarchive(&bad).is_err(), "{path}");
        }
    }
}
