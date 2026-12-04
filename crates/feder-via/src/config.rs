//! VIA keyboards in the configuration window: reading and changing the
//! keymap.

use feder_core::db::DeviceDef;
use feder_core::guard::{Policy, WriteGate, hex};
use feder_core::transport::{HidProvider, HidTransport, OpenMode};
use feder_core::write::{
    Backup, ConfigDevice, DeviceSettings, Storage, WriteConsent, WritePlan, WriteStep,
};
use feder_core::{Capability, Connection, DeviceId, DeviceInfo, DeviceKind, Error, Family, Result};

use crate::keycode::{self, Keycode};
use crate::layout::{self, Layout};
use crate::protocol::set_keycode_request;
use crate::{Via, ViaError, ViaPolicy, ViaWritePolicy, is_via, is_via_collection};

type Session = Via<WriteGate<Box<dyn HidTransport>>>;

fn err(e: ViaError) -> Error {
    match e {
        ViaError::Transport(e) => e,
        e => Error::Protocol(e.to_string()),
    }
}

/// Opens every VIA keyboard that has a database entry and a layout.
pub fn find(provider: &dyn HidProvider) -> Vec<Box<dyn ConfigDevice>> {
    let Ok(candidates) = provider.list() else {
        return Vec::new();
    };
    let mut devices: Vec<Box<dyn ConfigDevice>> = Vec::new();
    for c in candidates.into_iter().filter(|c| is_via(&c.info)) {
        let Some(def) = crate::device_def(&c.info) else {
            continue;
        };
        let Some(params) = def.via else {
            continue;
        };
        let Some(layout) = layout::builtin(def.id, params.rows, params.cols) else {
            log::warn!("no layout for {}", def.name);
            continue;
        };
        let transport = match provider.open(&c.key, OpenMode::ReadWrite, &is_via_collection) {
            Ok(t) => t,
            Err(e) => {
                log::warn!("cannot open {}: {e}", def.name);
                continue;
            }
        };
        let id = DeviceId::new(format!("via:{}", c.key));
        match ViaConfig::open(id, def, layout, transport) {
            Ok(device) => devices.push(Box::new(device)),
            Err(e) => log::warn!("{}: {e}", def.name),
        }
    }
    devices
}

/// A VIA keyboard opened by the configuration window.
#[derive(Debug)]
pub struct ViaConfig {
    info: DeviceInfo,
    session: Session,
    capabilities: Vec<Capability>,
    version: u16,
    writable: bool,
    rows: u8,
    cols: u8,
    layers: u8,
}

impl ViaConfig {
    /// Reads the protocol version and the layer count, then opens the
    /// transport for writes if Feder has tested this protocol version.
    pub fn open(
        id: DeviceId,
        def: &'static DeviceDef,
        layout: Layout,
        transport: Box<dyn HidTransport>,
    ) -> Result<Self> {
        let params = def.via.ok_or(Error::Unsupported)?;
        let mut probe = Via::new(WriteGate::new(transport, Box::new(ViaPolicy)));
        let version = probe.protocol_version().map_err(err)?;
        let layers = probe.layer_count().map_err(err)?;
        let transport = probe.into_inner().into_inner();
        let write_policy = ViaWritePolicy::new(version);
        let writable = write_policy.is_some();
        let policy: Box<dyn Policy> = match write_policy {
            Some(p) => Box::new(p),
            None => Box::new(ViaPolicy),
        };
        let names = (0..layers)
            .map(|n| {
                layout
                    .layers
                    .get(usize::from(n))
                    .cloned()
                    .unwrap_or_else(|| format!("Layer {n}"))
            })
            .collect();
        Ok(ViaConfig {
            info: DeviceInfo {
                id,
                name: def.name.to_owned(),
                short_name: def.short_name.to_owned(),
                kind: DeviceKind::Keyboard,
                family: Family::Via,
                connection: Connection::Usb,
                db_id: Some(def.id),
            },
            session: Via::new(WriteGate::new(transport, policy)),
            capabilities: vec![Capability::Keymap {
                rows: params.rows,
                cols: params.cols,
                layers: names,
                keys: layout.keys,
                keycodes: version,
                custom: layout.custom.into_iter().collect(),
            }],
            version,
            writable,
            rows: params.rows,
            cols: params.cols,
            layers,
        })
    }

    /// Layer, row and column of a keymap index.
    fn position(&self, index: usize) -> (u8, u8, u8) {
        let per_layer = usize::from(self.rows) * usize::from(self.cols);
        let rest = index % per_layer;
        (
            (index / per_layer) as u8,
            (rest / usize::from(self.cols)) as u8,
            (rest % usize::from(self.cols)) as u8,
        )
    }

    fn plan_to(&mut self, wanted: &DeviceSettings) -> Result<WritePlan> {
        let before = self.read_settings()?;
        if wanted.keymap.is_empty() {
            return Ok(WritePlan::new(
                before.clone(),
                before,
                Vec::new(),
                Storage::Persistent,
            ));
        }
        wanted.validate(&self.capabilities)?;
        let mut steps = Vec::new();
        for (i, (&old, &new)) in before.keymap.iter().zip(&wanted.keymap).enumerate() {
            if old == new {
                continue;
            }
            let (layer, row, col) = self.position(i);
            if !self.writable {
                return Err(Error::Refused(format!(
                    "keymap writes are not tested with VIA protocol {}",
                    self.version
                )));
            }
            if matches!(Keycode::decode(old, self.version), Keycode::Layer { .. }) {
                return Err(Error::Refused(
                    "Feder never changes layer keys such as Fn".into(),
                ));
            }
            if keycode::is_forbidden(new, self.version) {
                return Err(Error::Refused(format!(
                    "keycode {new:#06X} is a firmware function"
                )));
            }
            steps.push(WriteStep {
                label: format!(
                    "set key {row},{col} on layer {layer} to {new:#06X} (VIA 0x05, EEPROM)"
                ),
                report: set_keycode_request(layer, row, col, new).to_vec(),
            });
        }
        let after = DeviceSettings {
            keymap: wanted.keymap.clone(),
            ..DeviceSettings::default()
        };
        let mut plan = WritePlan::new(before, after, steps, Storage::Persistent);
        if !plan.steps.is_empty() {
            plan = plan.with_note(
                "Tastenbelegungen landen im EEPROM der Tastatur und gelten auch ohne Feder. Ebenen-Tasten wie Fn ändert Feder nie.",
            );
        }
        Ok(plan)
    }
}

impl ConfigDevice for ViaConfig {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    fn read_settings(&mut self) -> Result<DeviceSettings> {
        let keymap = self
            .session
            .keymap(self.layers, self.rows, self.cols)
            .map_err(err)?;
        Ok(DeviceSettings {
            keymap,
            ..DeviceSettings::default()
        })
    }

    fn backup(&mut self) -> Result<Backup> {
        let settings = self.read_settings()?;
        Ok(Backup::new(&self.info, settings))
    }

    fn plan(&mut self, wanted: &DeviceSettings) -> Result<WritePlan> {
        self.plan_to(wanted)
    }

    fn plan_restore(&mut self, backup: &Backup) -> Result<WritePlan> {
        if Some(backup.device.as_str()) != self.info.db_id {
            return Err(Error::InvalidData(format!(
                "backup of {} does not fit {}",
                backup.name, self.info.name
            )));
        }
        Ok(self.plan_to(&backup.settings)?.with_note(format!(
            "Stellt die Sicherung vom {} wieder her.",
            backup.created
        )))
    }

    fn execute(&mut self, plan: &WritePlan, consent: &WriteConsent) -> Result<DeviceSettings> {
        if !consent.covers(plan) {
            return Err(Error::Refused(
                "the confirmation is for another plan".into(),
            ));
        }
        self.session.transport().arm(consent);
        let mut result = Ok(());
        for step in &plan.steps {
            let reply = self.session.call(step.report[1], &step.report[2..]);
            match reply {
                Ok(r) if r[..6] == step.report[1..7] => {}
                Ok(r) => {
                    result = Err(Error::Protocol(format!(
                        "{}: unexpected reply {}",
                        step.label,
                        hex(&r[..8])
                    )));
                    break;
                }
                Err(e) => {
                    result = Err(Error::Protocol(format!("{}: {e}", step.label)));
                    break;
                }
            }
        }
        self.session.transport().disarm();
        result?;
        self.read_settings()
    }
}
