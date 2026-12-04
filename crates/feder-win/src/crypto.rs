//! SHA-256 and ECDSA P-256 with the cryptography built into Windows (CNG),
//! for checking signed updates without a crypto library.
//!
//! Keys and signatures use plain byte layouts: a public key is `X || Y`
//! (64 bytes), a private key `X || Y || d` (96 bytes), a signature `r || s`
//! (64 bytes), all big-endian.

use std::ptr;

use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_ALG_HANDLE, BCRYPT_ECCKEY_BLOB, BCRYPT_ECCPRIVATE_BLOB, BCRYPT_ECCPUBLIC_BLOB,
    BCRYPT_ECDSA_P256_ALGORITHM, BCRYPT_ECDSA_PRIVATE_P256_MAGIC, BCRYPT_ECDSA_PUBLIC_P256_MAGIC,
    BCRYPT_KEY_HANDLE, BCRYPT_SHA256_ALGORITHM, BCryptCloseAlgorithmProvider, BCryptDestroyKey,
    BCryptExportKey, BCryptFinalizeKeyPair, BCryptGenerateKeyPair, BCryptHash, BCryptImportKeyPair,
    BCryptOpenAlgorithmProvider, BCryptSignHash, BCryptVerifySignature,
};
use windows_sys::core::PCWSTR;

/// Length of one coordinate or scalar of P-256.
const LEN: usize = 32;
const HEADER: usize = std::mem::size_of::<BCRYPT_ECCKEY_BLOB>();

/// A CNG call failed (NTSTATUS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CryptoError(pub i32);

impl std::fmt::Display for CryptoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Windows cryptography error {:#010X}", self.0 as u32)
    }
}

impl std::error::Error for CryptoError {}

fn check(status: i32) -> Result<(), CryptoError> {
    if status >= 0 {
        Ok(())
    } else {
        Err(CryptoError(status))
    }
}

struct Algorithm(BCRYPT_ALG_HANDLE);

impl Algorithm {
    fn open(id: PCWSTR) -> Result<Self, CryptoError> {
        let mut handle: BCRYPT_ALG_HANDLE = ptr::null_mut();
        // SAFETY: `handle` is written by the call; `id` is a static string.
        check(unsafe { BCryptOpenAlgorithmProvider(&mut handle, id, ptr::null(), 0) })?;
        Ok(Algorithm(handle))
    }
}

impl Drop for Algorithm {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `open` and is closed once.
        unsafe { BCryptCloseAlgorithmProvider(self.0, 0) };
    }
}

struct Key(BCRYPT_KEY_HANDLE);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from CNG and is destroyed once.
        unsafe { BCryptDestroyKey(self.0) };
    }
}

/// SHA-256 of `data`.
pub fn sha256(data: &[u8]) -> Result<[u8; 32], CryptoError> {
    let alg = Algorithm::open(BCRYPT_SHA256_ALGORITHM)?;
    let mut out = [0u8; 32];
    let len = u32::try_from(data.len()).map_err(|_| CryptoError(-1))?;
    // SAFETY: input and output buffers are valid for the lengths passed.
    check(unsafe {
        BCryptHash(
            alg.0,
            ptr::null(),
            0,
            data.as_ptr(),
            len,
            out.as_mut_ptr(),
            out.len() as u32,
        )
    })?;
    Ok(out)
}

fn blob(magic: u32, parts: &[&[u8]]) -> Vec<u8> {
    let mut b = Vec::with_capacity(HEADER + parts.iter().map(|p| p.len()).sum::<usize>());
    b.extend_from_slice(&magic.to_le_bytes());
    b.extend_from_slice(&(LEN as u32).to_le_bytes());
    for p in parts {
        b.extend_from_slice(p);
    }
    b
}

fn import(alg: &Algorithm, kind: PCWSTR, blob: &[u8]) -> Result<Key, CryptoError> {
    let mut key: BCRYPT_KEY_HANDLE = ptr::null_mut();
    // SAFETY: `blob` is a complete key blob of the given kind; `key` is
    // written by the call.
    check(unsafe {
        BCryptImportKeyPair(
            alg.0,
            ptr::null_mut(),
            kind,
            &mut key,
            blob.as_ptr(),
            blob.len() as u32,
            0,
        )
    })?;
    Ok(Key(key))
}

/// `true` if `signature` is a valid ECDSA P-256 signature of the SHA-256 of
/// `message` under `public_key`. Any error counts as invalid.
pub fn verify_p256(public_key: &[u8; 64], message: &[u8], signature: &[u8; 64]) -> bool {
    let run = || -> Result<bool, CryptoError> {
        let hash = sha256(message)?;
        let alg = Algorithm::open(BCRYPT_ECDSA_P256_ALGORITHM)?;
        let key = import(
            &alg,
            BCRYPT_ECCPUBLIC_BLOB,
            &blob(BCRYPT_ECDSA_PUBLIC_P256_MAGIC, &[public_key]),
        )?;
        // SAFETY: hash and signature buffers are valid for their lengths.
        let status = unsafe {
            BCryptVerifySignature(
                key.0,
                ptr::null(),
                hash.as_ptr(),
                hash.len() as u32,
                signature.as_ptr(),
                signature.len() as u32,
                0,
            )
        };
        Ok(status == 0)
    };
    run().unwrap_or(false)
}

/// A new P-256 key pair: (private `X || Y || d`, public `X || Y`).
pub fn generate_p256() -> Result<([u8; 96], [u8; 64]), CryptoError> {
    let alg = Algorithm::open(BCRYPT_ECDSA_P256_ALGORITHM)?;
    let mut handle: BCRYPT_KEY_HANDLE = ptr::null_mut();
    // SAFETY: `handle` is written by the call.
    check(unsafe { BCryptGenerateKeyPair(alg.0, &mut handle, 256, 0) })?;
    let key = Key(handle);
    // SAFETY: the key was just generated.
    check(unsafe { BCryptFinalizeKeyPair(key.0, 0) })?;
    let mut out = vec![0u8; HEADER + 3 * LEN];
    let mut written = 0u32;
    // SAFETY: `out` is large enough for a P-256 private blob.
    check(unsafe {
        BCryptExportKey(
            key.0,
            ptr::null_mut(),
            BCRYPT_ECCPRIVATE_BLOB,
            out.as_mut_ptr(),
            out.len() as u32,
            &mut written,
            0,
        )
    })?;
    if written as usize != out.len() {
        return Err(CryptoError(-2));
    }
    let mut private = [0u8; 96];
    private.copy_from_slice(&out[HEADER..]);
    let mut public = [0u8; 64];
    public.copy_from_slice(&private[..64]);
    Ok((private, public))
}

/// Signs the SHA-256 of `message` with a private key `X || Y || d`.
pub fn sign_p256(private_key: &[u8; 96], message: &[u8]) -> Result<[u8; 64], CryptoError> {
    let hash = sha256(message)?;
    let alg = Algorithm::open(BCRYPT_ECDSA_P256_ALGORITHM)?;
    let key = import(
        &alg,
        BCRYPT_ECCPRIVATE_BLOB,
        &blob(BCRYPT_ECDSA_PRIVATE_P256_MAGIC, &[private_key]),
    )?;
    let mut signature = [0u8; 64];
    let mut written = 0u32;
    // SAFETY: buffers are valid for the lengths passed.
    check(unsafe {
        BCryptSignHash(
            key.0,
            ptr::null(),
            hash.as_ptr(),
            hash.len() as u32,
            signature.as_mut_ptr(),
            signature.len() as u32,
            &mut written,
            0,
        )
    })?;
    if written as usize != signature.len() {
        return Err(CryptoError(-3));
    }
    Ok(signature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_of_abc() {
        // FIPS 180-2 test vector.
        let expected = [
            0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
            0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
            0xf2, 0x00, 0x15, 0xad,
        ];
        assert_eq!(sha256(b"abc").unwrap(), expected);
    }

    #[test]
    fn signatures_verify_and_tampering_is_caught() {
        let (private, public) = generate_p256().unwrap();
        let message = b"version = \"0.2.0\"";
        let signature = sign_p256(&private, message).unwrap();
        assert!(verify_p256(&public, message, &signature));
        assert!(!verify_p256(&public, b"version = \"9.9.9\"", &signature));
        let mut bad = signature;
        bad[10] ^= 1;
        assert!(!verify_p256(&public, message, &bad));
        let (_, other) = generate_p256().unwrap();
        assert!(!verify_p256(&other, message, &signature));
        assert!(
            !verify_p256(&[0; 64], message, &signature),
            "not a curve point"
        );
    }
}
