//! Names of running processes (for detecting vendor software).

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

/// Executable names of all running processes, e.g. `lghub_agent.exe`.
pub fn running_executables() -> Vec<String> {
    // SAFETY: a process snapshot has no preconditions; closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let mut names = Vec::new();
    // SAFETY: PROCESSENTRY32W is a plain C struct; dwSize is set as required.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: `snapshot` is valid and `entry` is initialized.
    let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while ok {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        names.push(String::from_utf16_lossy(&entry.szExeFile[..len]));
        // SAFETY: as above.
        ok = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: we own the snapshot handle.
    unsafe { CloseHandle(snapshot) };
    names
}

#[cfg(test)]
mod tests {
    #[test]
    fn lists_at_least_this_process() {
        let names = super::running_executables();
        assert!(names.iter().any(|n| n.to_lowercase().ends_with(".exe")));
    }
}
