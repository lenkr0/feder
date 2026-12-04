//! Minimal registry access. Writes go to `HKEY_CURRENT_USER` only: Feder
//! never needs admin rights. The only machine-wide read is the Windows version.

use std::ffi::c_void;
use std::io;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_DWORD, REG_SZ, RRF_RT_REG_BINARY,
    RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW,
    RegSetKeyValueW,
};

use crate::to_wide;

/// Windows version for bug reports, e.g. "Windows 10.0.26100 (24H2)".
pub fn windows_version() -> Option<String> {
    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = read_string_in(HKEY_LOCAL_MACHINE, KEY, "CurrentBuild")?;
    let display = read_string_in(HKEY_LOCAL_MACHINE, KEY, "DisplayVersion");
    let major = read_dword_in(HKEY_LOCAL_MACHINE, KEY, "CurrentMajorVersionNumber").unwrap_or(10);
    let minor = read_dword_in(HKEY_LOCAL_MACHINE, KEY, "CurrentMinorVersionNumber").unwrap_or(0);
    Some(match display {
        Some(d) => format!("Windows {major}.{minor}.{build} ({d})"),
        None => format!("Windows {major}.{minor}.{build}"),
    })
}

fn read_dword_in(root: HKEY, subkey: &str, value: &str) -> Option<u32> {
    let subkey = to_wide(subkey);
    let value = to_wide(value);
    let mut data: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: all pointers are valid for the call; `size` matches `data`.
    let rc = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&raw mut data).cast::<c_void>(),
            &mut size,
        )
    };
    (rc == ERROR_SUCCESS).then_some(data)
}

fn read_string_in(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let subkey = to_wide(subkey);
    let value = to_wide(value);
    let mut buf = [0u16; 256];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: `buf` holds `size` bytes.
    let rc = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buf.as_mut_ptr().cast::<c_void>(),
            &mut size,
        )
    };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Reads a `REG_DWORD` value below `HKEY_CURRENT_USER`.
pub fn read_dword(subkey: &str, value: &str) -> Option<u32> {
    let subkey = to_wide(subkey);
    let value = to_wide(value);
    let mut data: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: all pointers are valid for the duration of the call and `size`
    // matches the buffer behind `data`.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&raw mut data).cast::<c_void>(),
            &mut size,
        )
    };
    (rc == ERROR_SUCCESS).then_some(data)
}

/// Reads a `REG_SZ` value.
pub fn read_string(subkey: &str, value: &str) -> Option<String> {
    let subkey = to_wide(subkey);
    let value = to_wide(value);
    let mut size: u32 = 0;
    // SAFETY: a null data pointer asks only for the required size.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut size,
        )
    };
    if rc != ERROR_SUCCESS || size == 0 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    // SAFETY: `buf` holds at least `size` bytes.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buf.as_mut_ptr().cast::<c_void>(),
            &mut size,
        )
    };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Reads a `REG_BINARY` value.
pub fn read_binary(subkey: &str, value: &str) -> Option<Vec<u8>> {
    let subkey = to_wide(subkey);
    let value = to_wide(value);
    let mut size: u32 = 0;
    // SAFETY: a null data pointer asks only for the required size.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_BINARY,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut size,
        )
    };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    // SAFETY: `buf` holds exactly `size` bytes.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_BINARY,
            ptr::null_mut(),
            buf.as_mut_ptr().cast::<c_void>(),
            &mut size,
        )
    };
    (rc == ERROR_SUCCESS).then(|| {
        buf.truncate(size as usize);
        buf
    })
}

/// Writes a `REG_SZ` value, creating the key if needed.
pub fn write_string(subkey: &str, value: &str, data: &str) -> io::Result<()> {
    let subkey = to_wide(subkey);
    let value = to_wide(value);
    let data = to_wide(data);
    let bytes = u32::try_from(data.len() * 2).map_err(|_| io::Error::other("value too long"))?;
    // SAFETY: all pointers are valid; `bytes` is the size of `data` including the NUL.
    let rc = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            REG_SZ,
            data.as_ptr().cast::<c_void>(),
            bytes,
        )
    };
    check(rc)
}

/// Writes a `REG_DWORD` value, creating the key if needed.
pub fn write_dword(subkey: &str, value: &str, data: u32) -> io::Result<()> {
    let subkey = to_wide(subkey);
    let value = to_wide(value);
    // SAFETY: all pointers are valid; the data is one u32.
    let rc = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            REG_DWORD,
            (&data as *const u32).cast::<c_void>(),
            4,
        )
    };
    check(rc)
}

/// Deletes a key with all its values and subkeys. A missing key is not an
/// error.
pub fn delete_tree(subkey: &str) -> io::Result<()> {
    let subkey = to_wide(subkey);
    // SAFETY: `subkey` is NUL-terminated.
    let rc = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, subkey.as_ptr()) };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(rc)
}

/// Deletes a value. Deleting a value that does not exist is not an error.
pub fn delete_value(subkey: &str, value: &str) -> io::Result<()> {
    let subkey = to_wide(subkey);
    let value = to_wide(value);
    // SAFETY: both strings are valid and NUL-terminated.
    let rc = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, subkey.as_ptr(), value.as_ptr()) };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(rc)
}

fn check(rc: u32) -> io::Result<()> {
    if rc == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(rc as i32))
    }
}
