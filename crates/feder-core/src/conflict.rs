//! Vendor software that talks to the same devices as Feder.
//!
//! G HUB, Logi Options+ and Razer Synapse may overwrite settings and answer
//! requests in parallel. Feder detects them by process name and asks the
//! user to quit them.

/// Known vendor applications and their process names (lower case).
const KNOWN: &[(&str, &[&str])] = &[
    (
        "Logitech G HUB",
        &["lghub.exe", "lghub_agent.exe", "lghub_system_tray.exe"],
    ),
    (
        "Logi Options+",
        &["logioptionsplus.exe", "logioptionsplus_agent.exe"],
    ),
    (
        "Razer Synapse",
        &[
            "razer synapse 3.exe",
            "razer synapse service.exe",
            "razer synapse service process.exe",
            "razerappengine.exe",
            "rzsynapse.exe",
        ],
    ),
];

/// Names of the vendor applications among the running processes.
pub fn detect<'a>(processes: impl IntoIterator<Item = &'a str>) -> Vec<&'static str> {
    let running: Vec<String> = processes.into_iter().map(str::to_lowercase).collect();
    KNOWN
        .iter()
        .filter(|(_, exes)| exes.iter().any(|exe| running.iter().any(|r| r == exe)))
        .map(|(name, _)| *name)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_vendor_software_case_insensitively() {
        let found = detect(["explorer.exe", "LGHUB_Agent.exe", "RazerAppEngine.exe"]);
        assert_eq!(found, vec!["Logitech G HUB", "Razer Synapse"]);
        assert!(detect(["logi_lamparray_service.amd64.exe"]).is_empty());
    }
}
