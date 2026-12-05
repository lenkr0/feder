//! The device thread: owns all opened devices, reads them, plans and runs
//! writes. The window only sees plain data ([`DeviceView`], [`PlanText`]).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use feder_core::write::{self, Backup, ConfigDevice, WriteConsent, WritePlan};
use feder_core::{
    Battery, Capability, Connection, DeviceKind, DeviceSettings, LayoutInfo, tr, trf,
};
use feder_win::hid::WinHidProvider;

use crate::view;

/// What the window asks the device thread to do.
#[derive(Debug)]
pub enum Command {
    /// Find devices and read them.
    Load,
    /// Plan the change of device `index` to `wanted`.
    Plan {
        index: usize,
        wanted: DeviceSettings,
    },
    /// Plan restoring a backup of device `index`: the oldest one (the state
    /// before Feder changed anything) or the newest one (undo the last write).
    Restore { index: usize, original: bool },
    /// The user confirmed the plan shown in the dialog.
    Confirm,
    /// The user closed the dialog without writing.
    Cancel,
    /// Ask sleeping devices whether they answer again.
    CheckAwake,
    /// Import the VIA definition file `path` for keyboard `index`.
    ImportLayout { index: usize, path: PathBuf },
    /// Remove the imported VIA definition of keyboard `index`.
    RemoveLayout { index: usize },
    /// The window closed: end the thread.
    Quit,
}

/// A device as the window shows it.
#[derive(Clone, Debug)]
pub struct DeviceView {
    pub name: String,
    pub kind: DeviceKind,
    pub connection: Connection,
    pub battery: Option<Battery>,
    pub capabilities: Vec<Capability>,
    /// Current settings, or why they could not be read.
    pub settings: Result<DeviceSettings, String>,
    /// Creation time of the newest backup, if there is one.
    pub newest_backup: Option<String>,
    /// Creation time of the oldest backup, if it differs from the newest.
    pub oldest_backup: Option<String>,
    /// Known but asleep or switched off: no settings until it wakes.
    pub asleep: bool,
    /// Keyboards that take VIA definition files: where the layout comes from.
    pub layout: Option<LayoutInfo>,
}

/// A plan, worded for the confirmation dialog.
#[derive(Clone, Debug, Default)]
pub struct PlanText {
    pub title: String,
    pub changes: Vec<String>,
    pub storage: String,
    pub flash: bool,
    pub backup: String,
    pub notes: Vec<String>,
    pub steps: Vec<(String, String)>,
}

/// How a result line is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Success,
    Warning,
    Error,
}

/// What the device thread reports back.
#[derive(Debug)]
pub enum Event {
    Devices(Vec<DeviceView>),
    /// A plan waits for confirmation (`None`: nothing to write).
    Planned(Option<PlanText>),
    /// A write (or restore) finished; `view` is the device read again.
    Written {
        index: usize,
        view: DeviceView,
        message: String,
        tone: Tone,
    },
    /// Something failed before anything was written.
    Failed(String),
    /// A sleeping device answers again: read the devices again.
    Woke,
    /// A VIA definition was imported or removed; the devices were read
    /// again (see [`Event::Devices`]). `select` names the keyboard.
    LayoutChanged {
        select: Option<String>,
        message: String,
        tone: Tone,
    },
}

/// Starts the device thread. `notify` is called on that thread for every
/// event. The thread ends when the sender is dropped.
pub fn start(notify: impl Fn(Event) + Send + 'static) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = mpsc::channel();
    let thread = thread::Builder::new()
        .name("devices".into())
        .spawn(move || run(&rx, &notify))
        .expect("spawning the device thread");
    (tx, thread)
}

fn backup_dir() -> PathBuf {
    feder_win::paths::backup_dir().unwrap_or_else(|| PathBuf::from("backups"))
}

fn layout_dir() -> PathBuf {
    feder_win::paths::layout_dir().unwrap_or_else(|| PathBuf::from("layouts"))
}

/// Opens all configurable devices.
fn find_devices(provider: &WinHidProvider) -> Vec<Box<dyn ConfigDevice>> {
    let mut devices = feder_razer::config::find(provider);
    devices.extend(feder_hidpp::config::find(provider));
    devices.extend(feder_via::config::find(provider, Some(&layout_dir())));
    // Headphones: battery from Windows, no connection to the headset.
    devices.extend(feder_bt::config::find());
    devices
}

/// Name of the keyboard with these USB IDs after a reload.
fn keyboard_named(devices: &[Box<dyn ConfigDevice>], vid: u16, pid: u16) -> Option<String> {
    devices
        .iter()
        .find(|d| d.layout().is_some_and(|l| (l.vid, l.pid) == (vid, pid)))
        .map(|d| d.info().name.clone())
}

/// Copies a VIA definition into the layout folder after checking that it
/// fits the keyboard. Returns the success message.
fn import_layout(info: LayoutInfo, path: &Path) -> Result<String, String> {
    let definition = feder_via::config::read_definition(path).map_err(|e| {
        trf!(
            "The file isn't a readable VIA definition ({e}).",
            "Die Datei ist keine lesbare VIA-Definition ({e})."
        )
    })?;
    if (definition.vid, definition.pid) != (info.vid, info.pid) {
        return Err(trf!(
            "The file describes “{}” ({:04X}:{:04X}), but this keyboard reports itself as {:04X}:{:04X}.",
            "Die Datei beschreibt „{}“ ({:04X}:{:04X}), diese Tastatur meldet sich als {:04X}:{:04X}.",
            definition.name,
            definition.vid,
            definition.pid,
            info.vid,
            info.pid
        ));
    }
    let dir = layout_dir();
    let target = dir.join(feder_via::import::file_name(info.vid, info.pid));
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::copy(path, &target))
        .map_err(|e| {
            trf!(
                "Couldn't save the definition ({e}).",
                "Die Definition ließ sich nicht speichern ({e})."
            )
        })?;
    log::info!(
        "imported VIA definition {} as {}",
        path.display(),
        target.display()
    );
    Ok(trf!(
        "VIA definition “{}” imported ({} keys).",
        "VIA-Definition „{}“ übernommen ({} Tasten).",
        definition.name,
        definition.layout.keys.len()
    ))
}

fn backup_key(device: &dyn ConfigDevice) -> String {
    let info = device.info();
    info.db_id.unwrap_or(&info.name).to_owned()
}

/// The oldest (`original`) or newest readable backup of `device`.
fn find_backup(dir: &Path, device: &dyn ConfigDevice, original: bool) -> Option<(PathBuf, Backup)> {
    let mut paths = Backup::list(dir, &backup_key(device));
    if !original {
        paths.reverse();
    }
    let mut backups = paths
        .into_iter()
        .filter_map(|path| Backup::load(&path).ok().map(|b| (path, b)));
    let (path, mut first) = backups.next()?;
    if original {
        // Backups from before lighting and button support hold neither; their
        // original state is in the oldest backup that has it.
        let rest: Vec<Backup> = backups.map(|(_, b)| b).collect();
        if first.settings.lighting.is_empty()
            && let Some(b) = rest.iter().find(|b| !b.settings.lighting.is_empty())
        {
            first.settings.lighting = b.settings.lighting.clone();
        }
        if first.settings.buttons.is_empty()
            && let Some(b) = rest.iter().find(|b| !b.settings.buttons.is_empty())
        {
            first.settings.buttons = b.settings.buttons.clone();
        }
        if first.settings.keymap.is_empty()
            && let Some(b) = rest.iter().find(|b| !b.settings.keymap.is_empty())
        {
            first.settings.keymap = b.settings.keymap.clone();
        }
        if first.settings.rgb.is_none()
            && let Some(b) = rest.iter().find(|b| b.settings.rgb.is_some())
        {
            first.settings.rgb = b.settings.rgb;
        }
    }
    Some((path, first))
}

fn view_of(dir: &Path, device: &mut dyn ConfigDevice) -> DeviceView {
    let settings = device.read_settings().map_err(|e| e.to_string());
    let info = device.info().clone();
    let newest = find_backup(dir, device, false);
    let oldest = find_backup(dir, device, true);
    DeviceView {
        name: info.name,
        kind: info.kind,
        connection: info.connection,
        battery: device.battery(),
        capabilities: device.capabilities().to_vec(),
        settings,
        newest_backup: newest.as_ref().map(|(_, b)| b.created.clone()),
        oldest_backup: oldest
            .filter(|(path, _)| newest.as_ref().is_some_and(|(p, _)| p != path))
            .map(|(_, b)| b.created),
        asleep: device.asleep(),
        layout: device.layout(),
    }
}

fn run(rx: &Receiver<Command>, notify: &dyn Fn(Event)) {
    let dir = backup_dir();
    let provider = WinHidProvider;
    let mut devices: Vec<Box<dyn ConfigDevice>> = Vec::new();
    // The plan shown in the dialog and the device it belongs to.
    let mut pending: Option<(usize, WritePlan)> = None;

    while let Ok(command) = rx.recv() {
        match command {
            Command::Load => {
                pending = None;
                log::info!("reading devices");
                // Close the old handles first, then open the devices again.
                devices.clear();
                log::info!("old devices closed");
                devices = find_devices(&provider);
                log::info!("{} configurable devices", devices.len());
                let views = devices
                    .iter_mut()
                    .map(|d| view_of(&dir, d.as_mut()))
                    .collect();
                notify(Event::Devices(views));
            }
            Command::Plan { index, wanted } => {
                pending = None;
                let Some(device) = devices.get_mut(index) else {
                    continue;
                };
                match device.plan(&wanted) {
                    Ok(plan) if plan.is_empty() => notify(Event::Planned(None)),
                    Ok(plan) => {
                        let name = &device.info().name;
                        let title = trf!(
                            "Write changes to “{name}”?",
                            "Änderungen auf „{name}“ schreiben?"
                        );
                        let text = view::plan_text(
                            &plan,
                            device.info(),
                            device.capabilities(),
                            &dir,
                            title,
                        );
                        pending = Some((index, plan));
                        notify(Event::Planned(Some(text)));
                    }
                    Err(e) => notify(Event::Failed(trf!(
                        "Planning failed: {e}",
                        "Planen fehlgeschlagen: {e}"
                    ))),
                }
            }
            Command::Restore { index, original } => {
                pending = None;
                let Some(device) = devices.get_mut(index) else {
                    continue;
                };
                let Some((_, backup)) = find_backup(&dir, device.as_ref(), original) else {
                    notify(Event::Failed(
                        tr!(
                            "There's no backup for this device.",
                            "Für dieses Gerät gibt es keine Sicherung."
                        )
                        .into(),
                    ));
                    continue;
                };
                match device.plan_restore(&backup) {
                    Ok(plan) if plan.is_empty() => notify(Event::Planned(None)),
                    Ok(plan) => {
                        let name = &device.info().name;
                        let title = if original {
                            trf!(
                                "Restore the original state of “{name}”?",
                                "Ursprünglichen Zustand von „{name}“ wiederherstellen?"
                            )
                        } else {
                            trf!(
                                "Undo the last change to “{name}”?",
                                "Letzte Änderung an „{name}“ rückgängig machen?"
                            )
                        };
                        let text = view::plan_text(
                            &plan,
                            device.info(),
                            device.capabilities(),
                            &dir,
                            title,
                        );
                        pending = Some((index, plan));
                        notify(Event::Planned(Some(text)));
                    }
                    Err(e) => notify(Event::Failed(trf!(
                        "Can't restore: {e}",
                        "Wiederherstellen nicht möglich: {e}"
                    ))),
                }
            }
            Command::Cancel => pending = None,
            Command::CheckAwake => {
                if devices.iter_mut().any(|d| d.asleep() && d.woke_up()) {
                    log::info!("a sleeping device answers again");
                    notify(Event::Woke);
                }
            }
            Command::ImportLayout { index, path } => {
                pending = None;
                let Some(info) = devices.get(index).and_then(|d| d.layout()) else {
                    notify(Event::Failed(
                        tr!(
                            "This device doesn't take a VIA definition.",
                            "Dieses Gerät nimmt keine VIA-Definition."
                        )
                        .into(),
                    ));
                    continue;
                };
                match import_layout(info, &path) {
                    Err(message) => notify(Event::Failed(message)),
                    Ok(message) => {
                        // Close the keyboard, then open it with the new layout.
                        devices.clear();
                        devices = find_devices(&provider);
                        let select = keyboard_named(&devices, info.vid, info.pid);
                        let views = devices
                            .iter_mut()
                            .map(|d| view_of(&dir, d.as_mut()))
                            .collect();
                        notify(Event::Devices(views));
                        notify(Event::LayoutChanged {
                            select,
                            message,
                            tone: Tone::Success,
                        });
                    }
                }
            }
            Command::RemoveLayout { index } => {
                pending = None;
                let Some(info) = devices.get(index).and_then(|d| d.layout()) else {
                    continue;
                };
                let file = layout_dir().join(feder_via::import::file_name(info.vid, info.pid));
                if let Err(e) = std::fs::remove_file(&file) {
                    notify(Event::Failed(trf!(
                        "Couldn't remove the imported definition ({e}).",
                        "Die importierte Definition ließ sich nicht entfernen ({e})."
                    )));
                    continue;
                }
                log::info!("removed imported VIA definition {}", file.display());
                devices.clear();
                devices = find_devices(&provider);
                let select = keyboard_named(&devices, info.vid, info.pid);
                let views = devices
                    .iter_mut()
                    .map(|d| view_of(&dir, d.as_mut()))
                    .collect();
                notify(Event::Devices(views));
                let message = if info.builtin {
                    tr!(
                        "Imported VIA definition removed; Feder uses its own layout again.",
                        "Importierte VIA-Definition entfernt; Feder nutzt wieder sein eigenes Layout."
                    )
                } else {
                    tr!(
                        "Imported VIA definition removed.",
                        "Importierte VIA-Definition entfernt."
                    )
                };
                notify(Event::LayoutChanged {
                    select,
                    message: message.into(),
                    tone: Tone::Info,
                });
            }
            Command::Quit => {
                log::info!("device thread ends");
                break;
            }
            Command::Confirm => {
                let Some((index, plan)) = pending.take() else {
                    continue;
                };
                let Some(device) = devices.get_mut(index) else {
                    continue;
                };
                // The user confirmed exactly this plan in the dialog.
                let consent = WriteConsent::confirmed_by_user(&plan);
                let result = write::apply(device.as_mut(), &plan, consent, &dir);
                let view = view_of(&dir, device.as_mut());
                match result {
                    Err(e) => notify(Event::Failed(trf!(
                        "Nothing written: {e}",
                        "Nichts geschrieben: {e}"
                    ))),
                    Ok(applied) => {
                        let (message, tone) =
                            view::outcome_text(&applied, &plan, device.capabilities());
                        notify(Event::Written {
                            index,
                            view,
                            message,
                            tone,
                        });
                    }
                }
            }
        }
    }
}
