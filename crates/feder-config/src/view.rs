//! Texts and conversions between device data and the window (German UI).

use std::path::Path;

use feder_core::write::{Applied, DpiConfig, Storage, WritePlan};
use feder_core::{Capability, DeviceInfo, DeviceSettings};

use crate::worker::{PlanText, Tone};

/// "400 · 800 · 1600"
fn stages_text(dpi: &DpiConfig) -> String {
    dpi.stages
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The changes of a plan, one line each.
pub fn changes(before: &DeviceSettings, after: &DeviceSettings) -> Vec<String> {
    let mut lines = Vec::new();
    if let (Some(b), Some(a)) = (&before.dpi, &after.dpi) {
        if b.stages != a.stages {
            lines.push(format!(
                "DPI-Stufen: {} → {}",
                stages_text(b),
                stages_text(a)
            ));
        }
        if b.current() != a.current() || b.active != a.active {
            lines.push(format!(
                "Aktive Stufe: {} ({} DPI) → {} ({} DPI)",
                b.active + 1,
                b.current().unwrap_or(0),
                a.active + 1,
                a.current().unwrap_or(0)
            ));
        }
    }
    if let (Some(b), Some(a)) = (before.polling_hz, after.polling_hz)
        && a != b
    {
        lines.push(format!("Abfragerate: {b} Hz → {a} Hz"));
    }
    lines
}

/// Words a plan for the confirmation dialog.
pub fn plan_text(
    plan: &WritePlan,
    info: &DeviceInfo,
    backup_dir: &Path,
    title: String,
) -> PlanText {
    let storage = match plan.storage {
        Storage::Volatile => "Die Werte gelten bis zum Ausschalten des Geräts.",
        Storage::Persistent => {
            "Die Maus speichert die Werte selbst und behält sie auch nach dem Ausschalten und an anderen PCs."
        }
        Storage::Flash => {
            "Das Onboard-Profil im Flash-Speicher der Maus wird neu geschrieben. Die Werte gelten danach an jedem PC, auch ohne Feder."
        }
    };
    let device_dir = backup_dir.join(info.db_id.unwrap_or(&info.name));
    PlanText {
        title,
        changes: changes(&plan.before, &plan.after),
        storage: storage.into(),
        flash: plan.storage == Storage::Flash,
        backup: format!(
            "Vorher sichert Feder die aktuellen Werte in {}. Mit „Letzte Änderung rückgängig“ kommen sie zurück.",
            device_dir.display()
        ),
        notes: plan.notes.clone(),
        steps: plan
            .steps
            .iter()
            .map(|s| (s.label.clone(), s.short_hex()))
            .collect(),
    }
}

/// Result line after a write.
pub fn outcome_text(applied: &Applied, plan: &WritePlan) -> (String, Tone) {
    let backup = applied.backup.display();
    match &applied.outcome {
        Ok(_) if applied.verified(plan) => (
            format!(
                "Geschrieben und zurückgelesen: Die Maus meldet die neuen Werte. Sicherung: {backup}"
            ),
            Tone::Success,
        ),
        Ok(read) => {
            let differs = changes(&plan.after, read).join("; ");
            (
                format!(
                    "Geschrieben, aber die Maus meldet andere Werte ({differs}). Die alten Werte lassen sich mit „Letzte Änderung rückgängig“ zurückschreiben."
                ),
                Tone::Warning,
            )
        }
        Err(e) => (
            format!(
                "Schreiben fehlgeschlagen: {e}. Die alten Werte lassen sich mit „Letzte Änderung rückgängig“ zurückschreiben."
            ),
            Tone::Error,
        ),
    }
}

/// "27.11.2026, 15:40 UTC" from an RFC 3339 UTC stamp.
pub fn backup_label(created: &str) -> String {
    let (date, time) = created.split_once('T').unwrap_or((created, ""));
    let mut parts = date.split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
        return format!("Letzte Sicherung: {created}");
    };
    let hm: String = time.chars().take(5).collect();
    format!("Letzte Sicherung vom {d}.{m}.{y}, {hm} UTC")
}

/// Polling rates a device offers.
pub fn rates(capabilities: &[Capability]) -> Vec<u16> {
    capabilities
        .iter()
        .find_map(|c| match c {
            Capability::PollingRate { rates_hz } => Some(rates_hz.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Values for the window's edit properties: stages, active stage, rate index.
pub fn edit_state(settings: &DeviceSettings, capabilities: &[Capability]) -> (Vec<f32>, i32, i32) {
    let (stages, active) = settings.dpi.as_ref().map_or((Vec::new(), 0), |d| {
        (
            d.stages.iter().map(|&v| v as f32).collect(),
            d.active as i32,
        )
    });
    let polling = settings
        .polling_hz
        .and_then(|hz| rates(capabilities).iter().position(|&r| r == hz))
        .map_or(-1, |i| i as i32);
    (stages, active, polling)
}

/// Settings from the window's edit properties.
pub fn wanted(
    stages: &[f32],
    active: i32,
    polling: i32,
    current: &DeviceSettings,
    capabilities: &[Capability],
) -> DeviceSettings {
    let dpi = current.dpi.as_ref().map(|_| DpiConfig {
        stages: stages.iter().map(|&v| v.round().max(0.0) as u32).collect(),
        active: usize::try_from(active).unwrap_or(0),
    });
    let polling_hz = usize::try_from(polling)
        .ok()
        .and_then(|i| rates(capabilities).get(i).copied())
        .or(current.polling_hz);
    DeviceSettings { dpi, polling_hz }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(stages: &[u32], active: usize, hz: u16) -> DeviceSettings {
        DeviceSettings {
            dpi: Some(DpiConfig {
                stages: stages.to_vec(),
                active,
            }),
            polling_hz: Some(hz),
        }
    }

    #[test]
    fn change_lines() {
        let lines = changes(
            &settings(&[400, 800, 1600], 2, 1000),
            &settings(&[400, 1200], 1, 500),
        );
        assert_eq!(
            lines,
            [
                "DPI-Stufen: 400 · 800 · 1600 → 400 · 1200",
                "Aktive Stufe: 3 (1600 DPI) → 2 (1200 DPI)",
                "Abfragerate: 1000 Hz → 500 Hz",
            ]
        );
        assert!(changes(&settings(&[400], 0, 500), &settings(&[400], 0, 500)).is_empty());
    }

    #[test]
    fn edit_round_trip() {
        let caps = vec![Capability::PollingRate {
            rates_hz: vec![125, 500, 1000],
        }];
        let s = settings(&[400, 800, 1600], 2, 500);
        let (stages, active, polling) = edit_state(&s, &caps);
        assert_eq!((stages.len(), active, polling), (3, 2, 1));
        assert_eq!(wanted(&stages, active, polling, &s, &caps), s);
    }

    #[test]
    fn backup_labels() {
        assert_eq!(
            backup_label("2026-11-27T15:40:12Z"),
            "Letzte Sicherung vom 27.11.2026, 15:40 UTC"
        );
    }
}
