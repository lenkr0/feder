//! VIA keyboards in the configuration window: reading and changing the
//! keymap and the RGB matrix lighting.

use std::path::Path;

use feder_core::db::DeviceDef;
use feder_core::guard::{Policy, WriteGate, hex};
use feder_core::transport::{HidInfo, HidProvider, HidTransport, OpenMode};
use feder_core::write::{
    Backup, ConfigDevice, DeviceSettings, LayoutInfo, LayoutSource, RgbLight, Storage,
    WriteConsent, WritePlan, WriteStep,
};
use feder_core::{
    Capability, Connection, DeviceId, DeviceInfo, DeviceKind, Error, Family, Result, tr, trf,
};

use crate::import::{self, Definition};
use crate::keycode::{self, Keycode};
use crate::layout::{self, Layout};
use crate::protocol::{
    CHANNEL_RGB_MATRIX, RGB_BRIGHTNESS, RGB_COLOR, RGB_EFFECT, RGB_SPEED, custom_save_request,
    custom_set_request, set_keycode_request,
};
use crate::{Via, ViaError, ViaPolicy, ViaWritePolicy, is_via, is_via_collection};

type Session = Via<WriteGate<Box<dyn HidTransport>>>;

/// Longest short name (the tray tooltip is limited).
const MAX_SHORT_NAME: usize = 24;

fn err(e: ViaError) -> Error {
    match e {
        ViaError::Transport(e) => e,
        e => Error::Protocol(e.to_string()),
    }
}

/// Name, matrix and layout of a keyboard: from the device database and
/// Feder's layout file, or from an imported VIA definition.
#[derive(Clone, Debug)]
pub struct KeyboardDef {
    pub name: String,
    pub short_name: String,
    pub db_id: Option<&'static str>,
    pub rows: u8,
    pub cols: u8,
    pub layout: Layout,
    pub info: LayoutInfo,
}

/// `true` if Feder ships a layout for this database entry.
fn has_builtin(def: Option<&'static DeviceDef>) -> bool {
    def.is_some_and(|d| {
        d.via
            .is_some_and(|p| layout::builtin(d.id, p.rows, p.cols).is_some())
    })
}

impl KeyboardDef {
    /// Feder's own definition of a database entry.
    pub fn builtin(def: &'static DeviceDef, vid: u16, pid: u16) -> Option<Self> {
        let params = def.via?;
        Some(KeyboardDef {
            name: def.name.to_owned(),
            short_name: def.short_name.to_owned(),
            db_id: Some(def.id),
            rows: params.rows,
            cols: params.cols,
            layout: layout::builtin(def.id, params.rows, params.cols)?,
            info: LayoutInfo {
                vid,
                pid,
                source: LayoutSource::Builtin,
                builtin: true,
            },
        })
    }

    /// An imported VIA definition. A keyboard the database knows keeps its
    /// name and database ID (and so its backups).
    pub fn imported(d: Definition, def: Option<&'static DeviceDef>) -> Self {
        let short: String = d.name.chars().take(MAX_SHORT_NAME).collect();
        KeyboardDef {
            name: def.map_or_else(|| d.name.clone(), |x| x.name.to_owned()),
            short_name: def.map_or(short, |x| x.short_name.to_owned()),
            db_id: def.map(|x| x.id),
            rows: d.rows,
            cols: d.cols,
            layout: d.layout,
            info: LayoutInfo {
                vid: d.vid,
                pid: d.pid,
                source: LayoutSource::Imported,
                builtin: has_builtin(def),
            },
        }
    }
}

/// Reads an imported definition file.
pub fn read_definition(path: &Path) -> std::result::Result<Definition, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > import::MAX_FILE_LEN {
        return Err(format!(
            "the file is larger than {} MB",
            import::MAX_FILE_LEN >> 20
        ));
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    import::parse(&text)
}

/// The imported definition of `info` in `dir`, if there is a valid one.
fn imported(dir: Option<&Path>, info: &HidInfo) -> Option<Definition> {
    let path = dir?.join(import::file_name(info.vid, info.pid));
    if !path.is_file() {
        return None;
    }
    match read_definition(&path) {
        Ok(d) if (d.vid, d.pid) == (info.vid, info.pid) => Some(d),
        Ok(d) => {
            log::warn!(
                "{} names {:04X}:{:04X}, not this keyboard",
                path.display(),
                d.vid,
                d.pid
            );
            None
        }
        Err(e) => {
            log::warn!("{}: {e}", path.display());
            None
        }
    }
}

/// Opens every VIA keyboard. Its layout comes from an imported definition
/// in `imported_dir`, else from Feder's own layout files; keyboards without
/// either are listed so the user can import one.
pub fn find(provider: &dyn HidProvider, imported_dir: Option<&Path>) -> Vec<Box<dyn ConfigDevice>> {
    let Ok(candidates) = provider.list() else {
        return Vec::new();
    };
    let mut devices: Vec<Box<dyn ConfigDevice>> = Vec::new();
    for c in candidates.into_iter().filter(|c| is_via(&c.info)) {
        let def = crate::device_def(&c.info);
        let keyboard = match imported(imported_dir, &c.info) {
            Some(d) => Some(KeyboardDef::imported(d, def)),
            None => def.and_then(|d| KeyboardDef::builtin(d, c.info.vid, c.info.pid)),
        };
        let Some(keyboard) = keyboard else {
            devices.push(Box::new(ViaMissing::new(&c.key, &c.info, def)));
            continue;
        };
        let transport = match provider.open(&c.key, OpenMode::ReadWrite, &is_via_collection) {
            Ok(t) => t,
            Err(e) => {
                log::warn!("cannot open {}: {e}", keyboard.name);
                continue;
            }
        };
        let id = DeviceId::new(format!("via:{}", c.key));
        let name = keyboard.name.clone();
        match ViaConfig::open(id, keyboard, transport) {
            Ok(device) => devices.push(Box::new(device)),
            Err(e) => log::warn!("{name}: {e}"),
        }
    }
    devices
}

/// A VIA keyboard without a layout: listed so the user can import its VIA
/// definition. It is never opened.
#[derive(Debug)]
pub struct ViaMissing {
    info: DeviceInfo,
    layout: LayoutInfo,
}

impl ViaMissing {
    pub fn new(key: &str, hid: &HidInfo, def: Option<&'static DeviceDef>) -> Self {
        let name = def
            .map(|d| d.name.to_owned())
            .or_else(|| hid.product.clone().filter(|p| !p.trim().is_empty()))
            .unwrap_or_else(|| format!("VIA keyboard {:04X}:{:04X}", hid.vid, hid.pid));
        ViaMissing {
            info: DeviceInfo {
                id: DeviceId::new(format!("via:{key}")),
                short_name: name.chars().take(MAX_SHORT_NAME).collect(),
                name,
                kind: DeviceKind::Keyboard,
                family: Family::Via,
                connection: Connection::Usb,
                db_id: def.map(|d| d.id),
            },
            layout: LayoutInfo {
                vid: hid.vid,
                pid: hid.pid,
                source: LayoutSource::Missing,
                builtin: false,
            },
        }
    }
}

fn no_layout() -> Error {
    Error::Refused("the keyboard has no layout yet".into())
}

impl ConfigDevice for ViaMissing {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn capabilities(&self) -> &[Capability] {
        &[]
    }

    fn layout(&self) -> Option<LayoutInfo> {
        Some(self.layout)
    }

    fn read_settings(&mut self) -> Result<DeviceSettings> {
        Ok(DeviceSettings::default())
    }

    fn backup(&mut self) -> Result<Backup> {
        Err(no_layout())
    }

    fn plan(&mut self, _wanted: &DeviceSettings) -> Result<WritePlan> {
        Err(no_layout())
    }

    fn plan_restore(&mut self, _backup: &Backup) -> Result<WritePlan> {
        Err(no_layout())
    }

    fn execute(&mut self, _plan: &WritePlan, _consent: &WriteConsent) -> Result<DeviceSettings> {
        Err(no_layout())
    }
}

/// A VIA keyboard opened by the configuration window.
#[derive(Debug)]
pub struct ViaConfig {
    info: DeviceInfo,
    session: Session,
    capabilities: Vec<Capability>,
    layout: LayoutInfo,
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
        keyboard: KeyboardDef,
        transport: Box<dyn HidTransport>,
    ) -> Result<Self> {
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
        let layout = keyboard.layout;
        let names = (0..layers)
            .map(|n| {
                layout
                    .layers
                    .get(usize::from(n))
                    .cloned()
                    .unwrap_or_else(|| format!("Layer {n}"))
            })
            .collect();
        let mut capabilities = vec![Capability::Keymap {
            rows: keyboard.rows,
            cols: keyboard.cols,
            layers: names,
            keys: layout.keys,
            keycodes: version,
            custom: layout.custom.into_iter().collect(),
        }];
        if let Some(l) = layout.lighting {
            capabilities.push(Capability::RgbMatrix {
                effects: l.effects,
                max_brightness: l.max_brightness,
            });
        }
        Ok(ViaConfig {
            info: DeviceInfo {
                id,
                name: keyboard.name,
                short_name: keyboard.short_name,
                kind: DeviceKind::Keyboard,
                family: Family::Via,
                connection: Connection::Usb,
                db_id: keyboard.db_id,
            },
            session: Via::new(WriteGate::new(transport, policy)),
            capabilities,
            layout: keyboard.info,
            version,
            writable,
            rows: keyboard.rows,
            cols: keyboard.cols,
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

    /// The RGB matrix values, or `None` (and no lighting capability) if the
    /// firmware does not know custom channel 3.
    fn read_rgb(&mut self) -> Result<Option<RgbLight>> {
        if !self
            .capabilities
            .iter()
            .any(|c| matches!(c, Capability::RgbMatrix { .. }))
        {
            return Ok(None);
        }
        let mut get = |id| {
            self.session
                .custom_value(CHANNEL_RGB_MATRIX, id)
                .map(|r| [r[3], r[4]])
        };
        let values = (|| {
            Ok::<_, ViaError>((
                get(RGB_BRIGHTNESS)?,
                get(RGB_EFFECT)?,
                get(RGB_SPEED)?,
                get(RGB_COLOR)?,
            ))
        })();
        match values {
            Ok((brightness, effect, speed, color)) => Ok(Some(RgbLight {
                effect: effect[0],
                brightness: brightness[0],
                speed: speed[0],
                hue: color[0],
                saturation: color[1],
            })),
            Err(ViaError::Unhandled) => {
                log::warn!("{}: no RGB matrix values on channel 3", self.info.name);
                self.capabilities
                    .retain(|c| !matches!(c, Capability::RgbMatrix { .. }));
                Ok(None)
            }
            Err(e) => Err(err(e)),
        }
    }

    /// Requests for the changed RGB values, then the save to the EEPROM.
    fn rgb_steps(&self, before: Option<RgbLight>, after: Option<RgbLight>) -> Vec<WriteStep> {
        let (Some(b), Some(a)) = (before, after) else {
            return Vec::new();
        };
        if a == b {
            return Vec::new();
        }
        let mut steps = Vec::new();
        let mut set = |changed: bool, id: u8, value: &[u8], what: String| {
            if changed {
                steps.push(WriteStep {
                    label: format!("set lighting {what} (VIA 0x07, channel 3, RAM)"),
                    report: custom_set_request(id, value).to_vec(),
                });
            }
        };
        set(
            a.effect != b.effect,
            RGB_EFFECT,
            &[a.effect],
            format!("effect to {}", a.effect),
        );
        set(
            a.brightness != b.brightness,
            RGB_BRIGHTNESS,
            &[a.brightness],
            format!("brightness to {}", a.brightness),
        );
        set(
            a.speed != b.speed,
            RGB_SPEED,
            &[a.speed],
            format!("speed to {}", a.speed),
        );
        set(
            (a.hue, a.saturation) != (b.hue, b.saturation),
            RGB_COLOR,
            &[a.hue, a.saturation],
            format!("colour to hue {}, saturation {}", a.hue, a.saturation),
        );
        steps.push(WriteStep {
            label: "save lighting (VIA 0x09, channel 3, EEPROM)".into(),
            report: custom_save_request().to_vec(),
        });
        steps
    }

    fn plan_to(&mut self, wanted: &DeviceSettings) -> Result<WritePlan> {
        let before = self.read_settings()?;
        let after = DeviceSettings {
            keymap: if wanted.keymap.is_empty() {
                before.keymap.clone()
            } else {
                wanted.keymap.clone()
            },
            // Backups from before lighting support hold none.
            rgb: wanted.rgb.or(before.rgb),
            ..DeviceSettings::default()
        };
        after.validate(&self.capabilities)?;
        if after != before && !self.writable {
            return Err(Error::Refused(format!(
                "writes are not tested with VIA protocol {}",
                self.version
            )));
        }
        let mut steps = Vec::new();
        for (i, (&old, &new)) in before.keymap.iter().zip(&after.keymap).enumerate() {
            if old == new {
                continue;
            }
            let (layer, row, col) = self.position(i);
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
        let keymap_changed = !steps.is_empty();
        steps.extend(self.rgb_steps(before.rgb, after.rgb));
        let rgb_changed = before.rgb != after.rgb;
        let mut plan = WritePlan::new(before, after, steps, Storage::Persistent);
        if keymap_changed {
            plan = plan.with_note(tr!(
                "Key assignments are stored in the keyboard's EEPROM and work even without Feder. Feder never changes layer keys such as Fn.",
                "Tastenbelegungen landen im EEPROM der Tastatur und gelten auch ohne Feder. Ebenen-Tasten wie Fn ändert Feder nie.",
            ));
        }
        if rgb_changed {
            plan = plan.with_note(tr!(
                "The lighting changes straight away; the last report saves it to the keyboard's EEPROM.",
                "Die Beleuchtung ändert sich sofort; der letzte Report speichert sie im EEPROM der Tastatur.",
            ));
        }
        Ok(plan)
    }
}

impl ConfigDevice for ViaConfig {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn layout(&self) -> Option<LayoutInfo> {
        Some(self.layout)
    }

    fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    fn read_settings(&mut self) -> Result<DeviceSettings> {
        let keymap = self
            .session
            .keymap(self.layers, self.rows, self.cols)
            .map_err(err)?;
        let rgb = self.read_rgb()?;
        Ok(DeviceSettings {
            keymap,
            rgb,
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
        if backup.device != self.info.db_id.unwrap_or(&self.info.name) {
            return Err(Error::InvalidData(format!(
                "backup of {} does not fit {}",
                backup.name, self.info.name
            )));
        }
        Ok(self.plan_to(&backup.settings)?.with_note(trf!(
            "Restores the backup from {}.",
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
