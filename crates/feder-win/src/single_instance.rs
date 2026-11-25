use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;

use crate::to_wide;

/// Holds a named mutex for as long as the process should count as "running".
#[derive(Debug)]
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    /// Returns `None` if another process already holds `name`.
    ///
    /// If the mutex cannot be created at all, Feder still starts: a second
    /// instance is a smaller problem than no instance.
    pub fn acquire(name: &str) -> Option<Self> {
        let name = to_wide(name);
        // SAFETY: `name` is NUL-terminated; default security attributes.
        let handle = unsafe { CreateMutexW(ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            log::warn!("CreateMutexW failed; single-instance check skipped");
            return Some(SingleInstance(handle));
        }
        // SAFETY: called directly after CreateMutexW on the same thread.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // SAFETY: `handle` is a valid handle we own.
            unsafe { CloseHandle(handle) };
            return None;
        }
        Some(SingleInstance(handle))
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: we own the handle and close it exactly once.
            unsafe { CloseHandle(self.0) };
        }
    }
}
