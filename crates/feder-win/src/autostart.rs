//! "Start with Windows" via the per-user `Run` key. Off by default; the user
//! switches it on in the tray menu.

use std::io;
use std::path::Path;

use crate::registry;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// `true` if autostart is on *and* points to `exe`. An entry that points to
/// an old location (the portable exe was moved) counts as off.
pub fn is_enabled(name: &str, exe: &Path) -> bool {
    registry::read_string(RUN_KEY, name)
        .is_some_and(|cmd| executable_of(&cmd).eq_ignore_ascii_case(&exe.to_string_lossy()))
}

/// Turns autostart on for `exe`.
pub fn enable(name: &str, exe: &Path) -> io::Result<()> {
    registry::write_string(RUN_KEY, name, &format!("\"{}\"", exe.display()))
}

/// Turns autostart off.
pub fn disable(name: &str) -> io::Result<()> {
    registry::delete_value(RUN_KEY, name)
}

/// Extracts the program path from a `Run` command line.
fn executable_of(cmd: &str) -> &str {
    let cmd = cmd.trim();
    match cmd.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => cmd.split(' ').next().unwrap_or(cmd),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_run_commands() {
        assert_eq!(
            executable_of(r#""C:\Tools\Feder\feder-tray.exe" --demo"#),
            r"C:\Tools\Feder\feder-tray.exe"
        );
        assert_eq!(executable_of(r"C:\feder.exe -x"), r"C:\feder.exe");
    }
}
