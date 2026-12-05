//! Application state and message handling of the tray daemon.
//!
//! The state lives in a thread-local `RefCell`. The window procedure borrows
//! it per message; blocking calls that pump messages themselves (the popup
//! menu) run *after* the borrow is released, so re-entrant messages never
//! alias the state.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use feder_bt::BtBackend;
use feder_core::mock::MockBackend;
use feder_core::update::{self as core_update, UpdateState, Version};
use feder_core::{Battery, DeviceId, Family, Registry, RegistryEvent, Settings};
use feder_hidpp::backend::HidppBackend;
use feder_razer::backend::{Pause, RazerBackend};
use feder_win::autostart;
use feder_win::bt::BtWatcher;
use feder_win::coordination;
use feder_win::hid::WinHidProvider;
use feder_win::watch::HidWatcher;
use feder_win::{paths, update};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::NIN_SELECT;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, PBT_APMRESUMEAUTOMATIC, PostMessageW, PostQuitMessage, WM_APP,
    WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_POWERBROADCAST,
    WM_SETTINGCHANGE, WM_TIMER,
};

use crate::icon::{self, BatteryIcon, OwnedIcon};
use crate::menu::{self, Item};
use crate::strings::{self, Strings};
use crate::theme::Theme;
use crate::tooltip;
use crate::tray::{self, WM_TRAY};
use crate::window;

const TIMER_ID: usize = 1;
/// Short delay before rescanning, so a burst of device notifications causes one scan.
const TIMER_RESCAN: usize = 2;
const RESCAN_DELAY_MS: u32 = 400;
const RESUME_DELAY_MS: u32 = 3000;
/// Posted by device watchers (from a Windows thread-pool thread).
const WM_DEVICES_CHANGED: u32 = WM_APP + 2;
/// Posted by the update check thread.
const WM_UPDATE_RESULT: u32 = WM_APP + 3;
/// First update check after start, then a look every hour whether one is due.
const TIMER_UPDATE_FIRST: usize = 3;
const TIMER_UPDATE: usize = 4;
const UPDATE_FIRST_DELAY_MS: u32 = 60_000;
const UPDATE_TICK_MS: u32 = 60 * 60 * 1000;
const LOGO_UID: u32 = 1;
const FIRST_DEVICE_UID: u32 = 100;
const CMD_OPEN_CONFIG: u32 = 1;
const CMD_AUTOSTART: u32 = 2;
const CMD_QUIT: u32 = 3;
const CMD_UPDATE: u32 = 4;
const AUTOSTART_NAME: &str = "Feder";
/// A warning is shown again only after the level rose this far above the threshold.
const WARNING_HYSTERESIS: u8 = 5;
/// `NIN_SELECT | NINF_KEY` (keyboard selection); not exported by windows-sys.
const NIN_KEYSELECT: u32 = NIN_SELECT | 0x1;

/// Where the update check thread leaves its result: `Ok(Some(newer))`,
/// `Ok(None)` (up to date) or the error.
type UpdateSlot = Arc<Mutex<Option<Result<Option<Version>, String>>>>;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Creates the window, runs the message loop and cleans up. Returns the exit code.
pub fn run(settings: Settings, demo: bool) -> i32 {
    let Some(hwnd) = window::create_hidden(coordination::TRAY_WINDOW_CLASS, Some(wndproc)) else {
        log::error!("cannot create the hidden window");
        return 1;
    };
    let registry = build_registry(hwnd, demo);
    let app = App::new(hwnd, registry, settings, demo);
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    with_app(App::start);

    let code = window::run_message_loop();

    if let Some(mut app) = APP.with(|cell| cell.borrow_mut().take()) {
        app.shutdown();
    }
    // SAFETY: our own window, destroyed once after the state is gone.
    unsafe { DestroyWindow(hwnd) };
    code
}

fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut()
            && let Some(app) = slot.as_mut()
        {
            f(app);
        }
    });
}

enum Outcome {
    Handled(LRESULT),
    Default,
    Menu { items: Vec<Item>, x: i32, y: i32 },
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let outcome = APP.with(|cell| match cell.try_borrow_mut() {
        Ok(mut slot) => slot
            .as_mut()
            .map_or(Outcome::Default, |app| app.handle(msg, wparam, lparam)),
        // Re-entered while the state is borrowed (from inside a Win32 call).
        Err(_) => Outcome::Default,
    });
    match outcome {
        Outcome::Handled(result) => result,
        // SAFETY: forwarding the unmodified message to the default handler.
        Outcome::Default => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        Outcome::Menu { items, x, y } => {
            let chosen = menu::show(hwnd, &items, x, y);
            with_app(|app| app.on_command(chosen));
            0
        }
    }
}

/// One icon in the notification area.
#[derive(Debug)]
struct Shown {
    uid: u32,
    icon: OwnedIcon,
    /// What the icon currently shows (`None` for the logo or to force a redraw).
    image: Option<BatteryIcon>,
    tip: String,
}

#[derive(Debug)]
struct App {
    hwnd: HWND,
    registry: Registry,
    settings: Settings,
    strings: &'static Strings,
    demo: bool,
    theme: Theme,
    icon_size: u32,
    shown: BTreeMap<DeviceId, Shown>,
    logo: Option<Shown>,
    warned: HashSet<DeviceId>,
    conflicts: Vec<&'static str>,
    conflicts_reported: HashSet<&'static str>,
    taskbar_created: u32,
    /// Sent by the configuration window after writing and when it closes.
    refresh_requested: u32,
    /// Sent by the configuration window before an update replaces the exes.
    quit_requested: u32,
    /// What the update checks found (shared with the configuration window).
    update: UpdateState,
    /// Result of a running update check: `Ok(Some(newer version))`.
    update_result: UpdateSlot,
    update_running: bool,
    exe: Option<PathBuf>,
    _bt_watcher: Option<BtWatcher>,
    _hid_watcher: Option<HidWatcher>,
}

impl App {
    fn new(hwnd: HWND, registry: Registry, settings: Settings, demo: bool) -> Self {
        App {
            hwnd,
            registry,
            strings: strings::for_language(settings.language),
            settings,
            demo,
            theme: Theme::current(),
            icon_size: window::tray_icon_size(),
            shown: BTreeMap::new(),
            logo: None,
            warned: HashSet::new(),
            conflicts: Vec::new(),
            conflicts_reported: HashSet::new(),
            taskbar_created: window::register_message("TaskbarCreated"),
            refresh_requested: coordination::refresh_message(),
            quit_requested: coordination::quit_message(),
            update: update_state_file()
                .map(|p| UpdateState::load(&p))
                .unwrap_or_default(),
            update_result: Arc::new(Mutex::new(None)),
            update_running: false,
            exe: std::env::current_exe().ok(),
            _bt_watcher: (!demo).then(|| watch_bluetooth(hwnd)).flatten(),
            _hid_watcher: (!demo).then(|| watch_hid(hwnd)).flatten(),
        }
    }

    /// Looks for G HUB, Options+ and Synapse; warns once per application.
    fn check_conflicts(&mut self) {
        if self.demo {
            return;
        }
        let names = feder_win::process::running_executables();
        self.conflicts = feder_core::conflict::detect(names.iter().map(String::as_str));
        for app in self.conflicts.clone() {
            if self.conflicts_reported.insert(app) {
                log::info!("vendor software running: {app}");
                self.notify_any(
                    self.strings.conflict_title,
                    &self.strings.conflict_body.replace("{app}", app),
                );
            }
        }
    }

    fn start(&mut self) {
        let events = self.registry.rescan(Instant::now());
        self.process(&events);
        self.check_conflicts();
        if !self.demo {
            if let Some(dir) = update::install_dir() {
                update::cleanup(&dir, update_download_dir().as_deref());
            }
            window::set_timer(self.hwnd, TIMER_UPDATE_FIRST, UPDATE_FIRST_DELAY_MS);
        }
    }

    /// Starts an update check in the background if it is switched on and
    /// due (the last successful one is about a day old).
    fn maybe_check_update(&mut self) {
        let enabled = paths::settings_file()
            .map(|p| Settings::load(&p))
            .unwrap_or_default()
            .update_check;
        if let Some(path) = update_state_file() {
            self.update = UpdateState::load(&path);
        }
        if !enabled || self.demo || self.update_running || !self.update.due(core_update::unix_now())
        {
            return;
        }
        self.update_running = true;
        let slot = self.update_result.clone();
        let target = self.hwnd as isize;
        let spawned = std::thread::Builder::new()
            .name("update check".into())
            .spawn(move || {
                let result = update::check(&update::base_url())
                    .map(|m| (m.version > Version::current()).then_some(m.version))
                    .map_err(|e| e.to_string());
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
                // SAFETY: posting to our own window from another thread.
                unsafe { PostMessageW(target as HWND, WM_UPDATE_RESULT, 0, 0) };
            });
        if spawned.is_err() {
            self.update_running = false;
        }
    }

    fn on_update_result(&mut self) {
        self.update_running = false;
        let Some(result) = self
            .update_result
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        else {
            return;
        };
        match result {
            Ok(newer) => {
                self.update.checked = Some(core_update::unix_now());
                self.update.available = newer.map(|v| v.to_string());
                if let Some(version) = newer {
                    log::info!("update available: {version}");
                    let version = version.to_string();
                    if self.update.notified.as_deref() != Some(version.as_str()) {
                        self.notify_any(
                            self.strings.update_title,
                            &self.strings.update_body.replace("{version}", &version),
                        );
                        self.update.notified = Some(version);
                    }
                } else {
                    log::info!("no update available");
                }
                if let Some(path) = update_state_file()
                    && let Err(e) = self.update.save(&path)
                {
                    log::warn!("cannot save the update state: {e}");
                }
            }
            // Not saved: the next hourly tick tries again.
            Err(e) => log::info!("update check failed: {e}"),
        }
    }

    fn shutdown(&mut self) {
        for shown in self.shown.values() {
            tray::remove(self.hwnd, shown.uid);
        }
        if let Some(logo) = &self.logo {
            tray::remove(self.hwnd, logo.uid);
        }
        self.shown.clear();
        self.logo = None;
    }

    fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Outcome {
        match msg {
            WM_TRAY => self.on_tray(wparam, lparam),
            WM_TIMER if wparam == TIMER_ID => {
                self.on_timer();
                Outcome::Handled(0)
            }
            WM_TIMER if wparam == TIMER_RESCAN => {
                self.on_rescan();
                Outcome::Handled(0)
            }
            WM_DEVICES_CHANGED => {
                window::set_timer(self.hwnd, TIMER_RESCAN, RESCAN_DELAY_MS);
                Outcome::Handled(0)
            }
            WM_TIMER if wparam == TIMER_UPDATE_FIRST => {
                window::kill_timer(self.hwnd, TIMER_UPDATE_FIRST);
                window::set_timer(self.hwnd, TIMER_UPDATE, UPDATE_TICK_MS);
                self.maybe_check_update();
                Outcome::Handled(0)
            }
            WM_TIMER if wparam == TIMER_UPDATE => {
                self.maybe_check_update();
                Outcome::Handled(0)
            }
            WM_UPDATE_RESULT => {
                self.on_update_result();
                Outcome::Handled(0)
            }
            WM_POWERBROADCAST if wparam == PBT_APMRESUMEAUTOMATIC as usize => {
                // Handles opened before sleeping may be stale; look again.
                window::set_timer(self.hwnd, TIMER_RESCAN, RESUME_DELAY_MS);
                Outcome::Handled(1)
            }
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => {
                self.refresh_appearance();
                Outcome::Default
            }
            WM_DESTROY => {
                log::info!("tray window destroyed");
                // SAFETY: posts WM_QUIT to this thread's queue.
                unsafe { PostQuitMessage(0) };
                Outcome::Handled(0)
            }
            m if m != 0 && m == self.taskbar_created => {
                self.readd_icons();
                Outcome::Handled(0)
            }
            m if m != 0 && m == self.quit_requested => {
                log::info!("quit requested by the configuration window (update)");
                // SAFETY: posts WM_QUIT; cleanup happens after the message loop.
                unsafe { PostQuitMessage(0) };
                Outcome::Handled(0)
            }
            m if m != 0 && m == self.refresh_requested => {
                log::info!("refresh requested by the configuration window");
                // The window may have changed the language.
                self.reload_settings();
                self.on_rescan();
                self.sync_icons();
                Outcome::Handled(0)
            }
            _ => Outcome::Default,
        }
    }

    fn on_tray(&mut self, wparam: WPARAM, lparam: LPARAM) -> Outcome {
        // NOTIFYICON_VERSION_4: event in LOWORD(lParam), anchor point in wParam.
        let event = (lparam as u32) & 0xFFFF;
        match event {
            WM_CONTEXTMENU => {
                let x = i32::from((wparam & 0xFFFF) as u16 as i16);
                let y = i32::from(((wparam >> 16) & 0xFFFF) as u16 as i16);
                Outcome::Menu {
                    items: self.menu_items(),
                    x,
                    y,
                }
            }
            NIN_SELECT | NIN_KEYSELECT => {
                self.open_config();
                Outcome::Handled(0)
            }
            _ => Outcome::Handled(0),
        }
    }

    /// Devices changed: rescan and re-read Bluetooth batteries.
    fn on_rescan(&mut self) {
        window::kill_timer(self.hwnd, TIMER_RESCAN);
        self.check_conflicts();
        let now = Instant::now();
        let mut events = self.registry.rescan(now);
        events.extend(self.registry.refresh(Family::Bluetooth, now));
        events.extend(self.registry.refresh(Family::HidPp, now));
        events.extend(self.registry.refresh(Family::Razer, now));
        log::info!("device notification: {} changes", events.len());
        self.process(&events);
    }

    fn on_timer(&mut self) {
        window::kill_timer(self.hwnd, TIMER_ID);
        let events = self.registry.tick(Instant::now());
        self.process(&events);
    }

    fn on_command(&mut self, id: u32) {
        match id {
            CMD_OPEN_CONFIG => self.open_config(),
            CMD_UPDATE => self.open_config_with(&["--update"]),
            CMD_AUTOSTART => self.toggle_autostart(),
            CMD_QUIT => {
                log::info!("quit from the tray menu");
                // SAFETY: posts WM_QUIT; cleanup happens after the message loop.
                unsafe { PostQuitMessage(0) };
            }
            _ => {}
        }
    }

    /// Reacts to registry events: warnings, icons, next wake-up.
    fn process(&mut self, events: &[RegistryEvent]) {
        let warnings = self.check_low_battery(events);
        self.sync_icons();
        for (id, text) in warnings {
            if let Some(shown) = self.shown.get(&id) {
                tray::notify(self.hwnd, shown.uid, self.strings.low_title, &text);
            }
        }
        self.schedule();
    }

    /// Arms the timer for the registry's next deadline, or none at all.
    fn schedule(&self) {
        match self.registry.next_deadline() {
            Some(deadline) => {
                let millis = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis();
                let millis = u32::try_from(millis).unwrap_or(u32::MAX).max(10);
                window::set_timer(self.hwnd, TIMER_ID, millis);
            }
            None => window::kill_timer(self.hwnd, TIMER_ID),
        }
    }

    /// Returns the warnings to show; each device warns once per discharge cycle.
    fn check_low_battery(&mut self, events: &[RegistryEvent]) -> Vec<(DeviceId, String)> {
        let threshold = self.settings.low_battery_percent;
        let mut warnings = Vec::new();
        for event in events {
            match event {
                RegistryEvent::Added(id) | RegistryEvent::BatteryChanged(id) => {
                    let Some(view) = self.registry.get(id) else {
                        continue;
                    };
                    let Some(battery) = view.battery else {
                        continue;
                    };
                    if battery.is_low(threshold) && !battery.stale {
                        if self.warned.insert(id.clone()) {
                            let percent = battery.percent.unwrap_or_default();
                            warnings.push((
                                id.clone(),
                                format!(
                                    "{}: {percent}{}%",
                                    view.info.name, self.strings.percent_sep
                                ),
                            ));
                        }
                    } else if battery.is_on_power()
                        || battery
                            .percent
                            .is_some_and(|p| p > threshold.saturating_add(WARNING_HYSTERESIS))
                    {
                        self.warned.remove(id);
                    }
                }
                RegistryEvent::Removed(id) => {
                    self.warned.remove(id);
                }
            }
        }
        warnings
    }

    /// Brings the icons in line with the registry.
    fn sync_icons(&mut self) {
        let palette = self.theme.palette();
        let threshold = self.settings.low_battery_percent;
        let wanted: Vec<(DeviceId, BatteryIcon, String)> = self
            .registry
            .devices()
            .filter(|v| !self.settings.is_hidden(v.info.id.as_str()))
            .filter_map(|v| {
                let battery = v.battery?;
                Some((
                    v.info.id.clone(),
                    image_of(battery, threshold),
                    tooltip::device_line(&v, self.strings),
                ))
            })
            .collect();

        let gone: Vec<DeviceId> = self
            .shown
            .keys()
            .filter(|id| !wanted.iter().any(|(w, ..)| w == *id))
            .cloned()
            .collect();
        for id in gone {
            if let Some(shown) = self.shown.remove(&id) {
                tray::remove(self.hwnd, shown.uid);
            }
        }

        for (i, (id, image, line)) in wanted.iter().enumerate() {
            let others: Vec<&str> = wanted
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != i)
                .map(|(_, (_, _, l))| l.as_str())
                .collect();
            let tip = tooltip::join(line, &others);

            if let Some(shown) = self.shown.get_mut(id) {
                if shown.image != Some(*image) {
                    if let Some(icon) = icon::battery(self.icon_size, image, &palette) {
                        tray::update(self.hwnd, shown.uid, Some(icon.handle()), &tip);
                        shown.icon = icon;
                        shown.image = Some(*image);
                        shown.tip = tip;
                    }
                } else if shown.tip != tip {
                    tray::update(self.hwnd, shown.uid, None, &tip);
                    shown.tip = tip;
                }
            } else if let Some(icon) = icon::battery(self.icon_size, image, &palette) {
                let uid = self.free_uid(id);
                if tray::add(self.hwnd, uid, icon.handle(), &tip) {
                    self.shown.insert(
                        id.clone(),
                        Shown {
                            uid,
                            icon,
                            image: Some(*image),
                            tip,
                        },
                    );
                }
            }
        }

        self.sync_logo();
    }

    /// A stable icon ID for a device. Windows remembers per icon ID whether the
    /// user pinned it to the taskbar, so the same device must always get the
    /// same ID.
    fn free_uid(&self, id: &DeviceId) -> u32 {
        let mut uid = stable_uid(id);
        while self.shown.values().any(|s| s.uid == uid) {
            uid = uid.wrapping_add(1).max(FIRST_DEVICE_UID);
        }
        uid
    }

    /// Shows the feather while no battery icon is visible, so the menu stays reachable.
    fn sync_logo(&mut self) {
        if !self.shown.is_empty() {
            if let Some(logo) = self.logo.take() {
                tray::remove(self.hwnd, logo.uid);
            }
            return;
        }
        let mut tip = format!("{}\n{}", self.strings.app, self.strings.no_devices);
        if self.demo {
            tip.push_str(&format!("\n({})", self.strings.demo));
        }
        match &mut self.logo {
            Some(logo) if logo.tip != tip => {
                tray::update(self.hwnd, logo.uid, None, &tip);
                logo.tip = tip;
            }
            Some(_) => {}
            None => {
                if let Some(icon) = icon::logo(self.icon_size, &self.theme.palette())
                    && tray::add(self.hwnd, LOGO_UID, icon.handle(), &tip)
                {
                    self.logo = Some(Shown {
                        uid: LOGO_UID,
                        icon,
                        image: None,
                        tip,
                    });
                }
            }
        }
    }

    /// Reads the settings file again (language, warning level, hidden devices).
    fn reload_settings(&mut self) {
        if self.demo {
            return;
        }
        if let Some(path) = paths::settings_file() {
            self.settings = Settings::load(&path);
            self.strings = strings::for_language(self.settings.language);
        }
    }

    /// Re-renders all icons after a theme or DPI change.
    fn refresh_appearance(&mut self) {
        let theme = Theme::current();
        let size = window::tray_icon_size();
        if theme == self.theme && size == self.icon_size {
            return;
        }
        log::info!("appearance changed: {theme:?}, {size} px");
        self.theme = theme;
        self.icon_size = size;
        for shown in self.shown.values_mut() {
            shown.image = None;
        }
        if let Some(logo) = self.logo.take() {
            tray::remove(self.hwnd, logo.uid);
        }
        self.sync_icons();
    }

    /// Explorer restarted: all icons are gone and must be added again.
    fn readd_icons(&mut self) {
        log::info!("taskbar recreated, adding icons again");
        self.theme = Theme::current();
        self.icon_size = window::tray_icon_size();
        self.shown.clear();
        self.logo = None;
        self.sync_icons();
    }

    fn menu_items(&self) -> Vec<Item> {
        let s = self.strings;
        let mut items = vec![Item::Action {
            id: CMD_OPEN_CONFIG,
            label: s.open_config.to_owned(),
            checked: false,
            default: true,
        }];
        if let Some(version) = self.update.newer() {
            items.push(Item::Action {
                id: CMD_UPDATE,
                label: s.update_install.replace("{version}", &version.to_string()),
                checked: false,
                default: false,
            });
        }
        items.push(Item::Separator);
        let before = items.len();
        items.extend(
            self.registry
                .devices()
                .map(|view| Item::Info(tooltip::device_line(&view, s))),
        );
        if items.len() == before {
            items.push(Item::Info(s.no_devices.to_owned()));
        }
        if self.demo {
            items.push(Item::Info(format!("({})", s.demo)));
        }
        for app in &self.conflicts {
            items.push(Item::Info(s.conflict_running.replace("{app}", app)));
        }
        let autostart_on = self
            .exe
            .as_deref()
            .is_some_and(|exe| autostart::is_enabled(AUTOSTART_NAME, exe));
        items.extend([
            Item::Separator,
            Item::Action {
                id: CMD_AUTOSTART,
                label: s.autostart.to_owned(),
                checked: autostart_on,
                default: false,
            },
            Item::Action {
                id: CMD_QUIT,
                label: s.quit.to_owned(),
                checked: false,
                default: false,
            },
        ]);
        items
    }

    fn toggle_autostart(&self) {
        let Some(exe) = self.exe.as_deref() else {
            return;
        };
        let result = if autostart::is_enabled(AUTOSTART_NAME, exe) {
            autostart::disable(AUTOSTART_NAME)
        } else {
            autostart::enable(AUTOSTART_NAME, exe)
        };
        if let Err(e) = result {
            log::warn!("changing autostart failed: {e}");
        }
    }

    fn open_config(&self) {
        self.open_config_with(&[]);
    }

    fn open_config_with(&self, args: &[&str]) {
        let Some(path) = self
            .exe
            .as_deref()
            .and_then(|exe| exe.parent())
            .map(|dir| dir.join("feder-config.exe"))
        else {
            return;
        };
        if !path.exists() {
            log::warn!("{} not found", path.display());
            self.notify_any(self.strings.app, self.strings.config_missing);
            return;
        }
        let mut command = std::process::Command::new(&path);
        if self.demo {
            command.arg("--demo");
        }
        command.args(args);
        if let Err(e) = command.spawn() {
            log::warn!("cannot start {}: {e}", path.display());
        }
    }

    fn notify_any(&self, title: &str, text: &str) {
        let uid = self
            .shown
            .values()
            .next()
            .or(self.logo.as_ref())
            .map(|s| s.uid);
        if let Some(uid) = uid {
            tray::notify(self.hwnd, uid, title, text);
        }
    }
}

/// `%LOCALAPPDATA%\Feder\update.toml`, shared with the configuration window.
pub fn update_state_file() -> Option<PathBuf> {
    paths::data_dir().map(|d| d.join("update.toml"))
}

/// `%LOCALAPPDATA%\Feder\updates`: downloads of the configuration window.
fn update_download_dir() -> Option<PathBuf> {
    paths::data_dir().map(|d| d.join("updates"))
}

fn image_of(battery: Battery, threshold: u8) -> BatteryIcon {
    BatteryIcon {
        percent: battery.percent,
        on_power: battery.is_on_power(),
        low: battery.is_low(threshold),
        stale: battery.stale,
    }
}

/// Wakes the tray window whenever a Bluetooth device connects, disconnects
/// or reports a new battery level.
/// Posts "devices changed" to the tray window; safe to call from any thread.
fn notifier(hwnd: HWND) -> Arc<dyn Fn() + Send + Sync> {
    let target = hwnd as usize;
    Arc::new(move || {
        // SAFETY: posting to our own window; all senders stop before the
        // window is destroyed (watchers are dropped first, workers die with
        // the process).
        unsafe { PostMessageW(target as HWND, WM_DEVICES_CHANGED, 0, 0) };
    })
}

/// The device backends: simulated devices in demo mode, otherwise
/// Bluetooth headphones, Logitech HID++ devices and Razer mice.
fn build_registry(hwnd: HWND, demo: bool) -> Registry {
    let mut registry = Registry::new();
    let now = Instant::now();
    if demo {
        registry.add_backend(Box::new(MockBackend::demo()), now);
    } else {
        let provider = Arc::new(WinHidProvider);
        registry.add_backend(Box::new(BtBackend::windows()), now);
        registry.add_backend(
            Box::new(HidppBackend::new(provider.clone(), notifier(hwnd))),
            now,
        );
        // The configuration window talks to Razer mice itself; meanwhile the
        // tray keeps the last battery level instead of polling.
        registry.add_backend(
            Box::new(
                RazerBackend::new(provider)
                    .with_pause(Pause::new(coordination::config_window_open)),
            ),
            now,
        );
    }
    registry
}

/// Wakes the tray window when HID devices (receivers, cables) come and go.
fn watch_hid(hwnd: HWND) -> Option<HidWatcher> {
    let notify = notifier(hwnd);
    match HidWatcher::new(move |_| notify()) {
        Ok(watcher) => Some(watcher),
        Err(e) => {
            log::warn!("HID change notifications unavailable: {e}");
            None
        }
    }
}

fn watch_bluetooth(hwnd: HWND) -> Option<BtWatcher> {
    let target = hwnd as usize;
    match BtWatcher::new(move || {
        // SAFETY: posting to our own window; the watcher is dropped before
        // the window is destroyed.
        unsafe { PostMessageW(target as HWND, WM_DEVICES_CHANGED, 0, 0) };
    }) {
        Ok(watcher) => Some(watcher),
        Err(e) => {
            log::warn!("Bluetooth change notifications unavailable: {e}");
            None
        }
    }
}

/// Derives an icon ID from a device ID (FNV-1a), never below
/// `FIRST_DEVICE_UID` so it cannot collide with the logo.
fn stable_uid(id: &DeviceId) -> u32 {
    let hash = id.as_str().bytes().fold(0x811c_9dc5u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    FIRST_DEVICE_UID + hash % (u32::MAX - FIRST_DEVICE_UID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_ids_are_stable_and_distinct() {
        let a = DeviceId::new("hidpp:ac646ec2523c2e5b:01");
        let b = DeviceId::new("bt:d055d7ddcf65e577");
        assert_eq!(stable_uid(&a), stable_uid(&a));
        assert_ne!(stable_uid(&a), stable_uid(&b));
        assert!(stable_uid(&a) >= FIRST_DEVICE_UID);
    }
}
