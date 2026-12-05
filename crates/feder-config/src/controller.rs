//! Connects the window with the device thread: shows devices, keeps the
//! edit state, and walks the user through plan → confirm → write.

use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::time::Duration;

use feder_core::button::{Action, ButtonAssign, ButtonInfo};
use feder_core::{Capability, Connection, DeviceKind as CoreKind, LayoutSource};
use feder_core::{tr, trf};
use feder_win::watch::HidWatcher;
use slint::{Color, ComponentHandle, Model, SharedString, Timer, TimerMode};

use crate::buttons;
use crate::keymap::{self, KeymapCap};
use crate::ui::{
    AppWindow, ButtonItem, Card, CardKind, DeviceItem, DeviceKind, KeyView, PlanView, StepView,
};
use crate::view;
use crate::worker::{self, Command, DeviceView, Event, PlanText, Tone};
use crate::{model, texts};

/// Lowest battery level shown as "low" in the window.
const LOW_PERCENT: u8 = 15;

/// Wait after the last plug/unplug notification before reading devices
/// again (one device brings several HID interfaces).
const RELOAD_DELAY: Duration = Duration::from_millis(800);
/// How often sleeping devices are asked whether they answer again.
const WAKE_CHECK: Duration = Duration::from_secs(3);

#[derive(Default)]
struct State {
    devices: Vec<DeviceView>,
    selected: usize,
    commands: Option<Sender<Command>>,
    watcher: Option<HidWatcher>,
    editor: ButtonEditor,
    keys: KeymapEditor,
    /// RGB card: the colour shown for the device's hue and saturation, so an
    /// untouched colour keeps the exact stored values.
    rgb_shown: Option<(Color, u8, u8)>,
}

/// Edit state of the keymap editor for the selected device.
#[derive(Default)]
struct KeymapEditor {
    /// Keycodes as read and as edited (all layers).
    original: Vec<u16>,
    edits: Vec<u16>,
    layer: usize,
    /// Index into the capability's key list.
    selected: Option<usize>,
    /// Kind picked in the editor before a key was recorded.
    pending_kind: Option<i32>,
}

impl KeymapEditor {
    fn load(keymap: &[u16]) -> Self {
        KeymapEditor {
            original: keymap.to_vec(),
            edits: keymap.to_vec(),
            ..KeymapEditor::default()
        }
    }

    /// Keymap index of the selected key on the current layer.
    fn selected_index(&self, cap: &KeymapCap) -> Option<usize> {
        let key = cap.keys.get(self.selected?)?;
        Some(cap.index(self.layer, key.row, key.col)).filter(|&i| i < self.edits.len())
    }

    fn set(&mut self, cap: &KeymapCap, code: u16) {
        let Some(i) = self.selected_index(cap) else {
            return;
        };
        if cap.locked(self.original[i]) {
            return;
        }
        self.edits[i] = code;
        self.pending_kind = None;
    }
}

/// Edit state of the button editor for the selected device.
#[derive(Default)]
struct ButtonEditor {
    /// Controls in display order and how many of them form the side grid.
    infos: Vec<ButtonInfo>,
    grid: usize,
    layers: u8,
    /// Assignments as edited (both layers).
    edits: Vec<ButtonAssign>,
    layer: u8,
    selected: Option<usize>,
    /// Kind picked in the editor before a key was recorded.
    pending_kind: Option<i32>,
}

impl ButtonEditor {
    fn load(capabilities: &[Capability], buttons: &[ButtonAssign]) -> Self {
        let Some((infos, layers)) = capabilities.iter().find_map(|c| match c {
            Capability::ButtonRemap { buttons, layers } => Some((buttons.clone(), *layers)),
            _ => None,
        }) else {
            return ButtonEditor::default();
        };
        let (infos, grid) = buttons::ordered(&infos);
        ButtonEditor {
            infos,
            grid,
            layers,
            edits: buttons.to_vec(),
            ..ButtonEditor::default()
        }
    }

    fn assign(&self, id: u8, layer: u8) -> Option<&ButtonAssign> {
        self.edits
            .iter()
            .find(|a| a.button == id && a.layer == layer)
    }

    fn set(&mut self, action: Action) {
        let Some(info) = self.selected.and_then(|i| self.infos.get(i)) else {
            return;
        };
        if info.locked {
            return;
        }
        let (id, layer) = (info.id, self.layer);
        if let Some(a) = self
            .edits
            .iter_mut()
            .find(|a| a.button == id && a.layer == layer)
        {
            a.function = action.encode();
        }
        self.pending_kind = None;
    }

    /// HyperShift layer of the side buttons = their normal key plus
    /// `modifier` (FF14-style hotbars). Buttons without a key stay as they are.
    fn copy_normal(&mut self, modifier: u8) {
        for id in 0x40..=0x4B {
            let key = match self.assign(id, 0).map(ButtonAssign::action) {
                Some(Action::Key { modifiers, usage }) => Some((modifiers, usage)),
                // Factory short form `02 01 mods usage`.
                Some(Action::Other(f)) if f[0] == 0x02 && f[1] == 1 => Some((f[2], f[3])),
                _ => None,
            };
            if let Some((modifiers, usage)) = key
                && let Some(a) = self
                    .edits
                    .iter_mut()
                    .find(|a| a.button == id && a.layer == 1)
            {
                a.function = Action::Key {
                    modifiers: modifiers | modifier,
                    usage,
                }
                .encode();
            }
        }
        self.pending_kind = None;
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static RELOAD: Timer = Timer::default();
    static WAKE: Timer = Timer::default();
}

/// Starts the device thread and wires up the window.
pub fn start(app: &AppWindow) -> (Sender<Command>, std::thread::JoinHandle<()>) {
    let weak = app.as_weak();
    let (tx, thread) = worker::start(move |event| {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = weak.upgrade() {
                on_event(&app, event);
            }
        });
    });
    app.set_loading(true);
    let _ = tx.send(Command::Load);

    // Read devices again when mice are plugged in or removed.
    let weak = app.as_weak();
    let watcher = HidWatcher::new(move |_| {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = weak.upgrade() {
                schedule_reload(&app);
            }
        });
    })
    .map_err(|e| log::warn!("plug notifications unavailable: {e}"))
    .ok();
    STATE.with(|s| {
        let mut state = s.borrow_mut();
        state.commands = Some(tx.clone());
        state.watcher = watcher;
    });

    let weak = app.as_weak();
    app.on_select(move |index| {
        if let Some(app) = weak.upgrade() {
            show_device(&app, index.max(0) as usize);
        }
    });
    let weak = app.as_weak();
    app.on_edited(move || {
        if let Some(app) = weak.upgrade() {
            update_dirty(&app);
        }
    });
    let weak = app.as_weak();
    app.on_add_stage(move || {
        if let Some(app) = weak.upgrade() {
            edit_stages(&app, true);
        }
    });
    let weak = app.as_weak();
    app.on_remove_stage(move || {
        if let Some(app) = weak.upgrade() {
            edit_stages(&app, false);
        }
    });
    let weak = app.as_weak();
    app.on_discard(move || {
        if let Some(app) = weak.upgrade() {
            show_device(&app, selected());
        }
    });

    let (w, t) = (app.as_weak(), tx.clone());
    app.on_apply(move || {
        let Some(app) = w.upgrade() else { return };
        let Some(wanted) = wanted(&app) else { return };
        app.set_busy(true);
        let _ = t.send(Command::Plan {
            index: selected(),
            wanted,
        });
    });
    let (w, t) = (app.as_weak(), tx.clone());
    app.on_restore(move |original| {
        let Some(app) = w.upgrade() else { return };
        app.set_busy(true);
        let _ = t.send(Command::Restore {
            index: selected(),
            original,
        });
    });
    let (w, t) = (app.as_weak(), tx.clone());
    app.on_confirm(move || {
        let Some(app) = w.upgrade() else { return };
        app.set_busy(true);
        let _ = t.send(Command::Confirm);
    });
    let (w, t) = (app.as_weak(), tx.clone());
    app.on_cancel(move || {
        let Some(app) = w.upgrade() else { return };
        app.set_dialog_open(false);
        let _ = t.send(Command::Cancel);
    });

    let weak = app.as_weak();
    app.on_button_select(move |i| {
        let Some(app) = weak.upgrade() else { return };
        editor(|e| {
            e.selected = usize::try_from(i).ok();
            e.pending_kind = None;
        });
        show_buttons(&app);
    });
    let weak = app.as_weak();
    app.on_button_layer_changed(move |layer| {
        let Some(app) = weak.upgrade() else { return };
        editor(|e| {
            e.layer = u8::try_from(layer).unwrap_or(0);
            e.pending_kind = None;
        });
        show_buttons(&app);
    });
    let weak = app.as_weak();
    app.on_button_kind_changed(move |kind| {
        let Some(app) = weak.upgrade() else { return };
        editor(|e| match buttons::action_for(kind, 0) {
            Some(action) => e.set(action),
            None => e.pending_kind = Some(kind),
        });
        show_buttons(&app);
        update_dirty(&app);
    });
    let weak = app.as_weak();
    app.on_button_choice_changed(move |choice| {
        let Some(app) = weak.upgrade() else { return };
        let kind = app.get_button_kind();
        if let Some(action) = buttons::action_for(kind, usize::try_from(choice).unwrap_or(0)) {
            editor(|e| e.set(action));
        }
        show_buttons(&app);
        update_dirty(&app);
    });
    let weak = app.as_weak();
    app.on_button_key_recorded(move |text, ctrl, shift, alt, meta| {
        let Some(app) = weak.upgrade() else { return };
        if let Some(action) = buttons::recorded_key(&text, ctrl, shift, alt, meta) {
            editor(|e| e.set(action));
            show_buttons(&app);
            update_dirty(&app);
        }
    });

    let weak = app.as_weak();
    app.on_keymap_layer_changed(move |layer| {
        let Some(app) = weak.upgrade() else { return };
        keys(|e, _| {
            e.layer = usize::try_from(layer).unwrap_or(0);
            e.pending_kind = None;
        });
        show_keymap(&app);
    });
    let weak = app.as_weak();
    app.on_keymap_select(move |i| {
        let Some(app) = weak.upgrade() else { return };
        keys(|e, _| {
            e.selected = usize::try_from(i).ok();
            e.pending_kind = None;
        });
        show_keymap(&app);
    });
    let weak = app.as_weak();
    app.on_keymap_kind_changed(move |pos| {
        let Some(app) = weak.upgrade() else { return };
        keys(|e, cap| {
            let Some(&(kind, _)) = keymap::kinds(e.layer).get(usize::try_from(pos).unwrap_or(0))
            else {
                return;
            };
            let has_choices = !keymap::choices(kind).is_empty();
            match keymap::code_for(kind, 0, cap.version) {
                Some(code) if !has_choices => e.set(cap, code),
                _ => e.pending_kind = Some(kind),
            }
        });
        show_keymap(&app);
        update_dirty(&app);
    });
    let weak = app.as_weak();
    app.on_keymap_choice_changed(move |choice| {
        let Some(app) = weak.upgrade() else { return };
        let kind = app.get_keymap_kind();
        keys(|e, cap| {
            if let Some(code) =
                keymap::code_for(kind, usize::try_from(choice).unwrap_or(0), cap.version)
            {
                e.set(cap, code);
            }
        });
        show_keymap(&app);
        update_dirty(&app);
    });
    let weak = app.as_weak();
    app.on_keymap_key_recorded(move |text, ctrl, shift, alt, meta| {
        let Some(app) = weak.upgrade() else { return };
        let mut done = false;
        keys(|e, cap| {
            if let Some(code) = keymap::recorded(&text, ctrl, shift, alt, meta, cap.version) {
                e.set(cap, code);
                done = true;
            }
        });
        if done {
            show_keymap(&app);
            update_dirty(&app);
        }
    });

    let weak = app.as_weak();
    app.on_layout_import(move || {
        let Some(app) = weak.upgrade() else { return };
        let index = selected();
        app.set_busy(true);
        let weak = app.as_weak();
        // The dialog blocks its thread; the window keeps drawing meanwhile.
        let spawned = std::thread::Builder::new()
            .name("file dialog".into())
            .spawn(move || {
                let path = feder_win::dialog::open_file(
                    tr!("Open VIA definition", "VIA-Definition öffnen"),
                    &[
                        (
                            tr!("VIA definition (*.json)", "VIA-Definition (*.json)"),
                            "*.json",
                        ),
                        (tr!("All files", "Alle Dateien"), "*.*"),
                    ],
                );
                let _ = slint::invoke_from_event_loop(move || {
                    let Some(app) = weak.upgrade() else { return };
                    match path {
                        Some(path) => STATE.with(|s| {
                            if let Some(tx) = &s.borrow().commands {
                                let _ = tx.send(Command::ImportLayout { index, path });
                            }
                        }),
                        None => app.set_busy(false),
                    }
                });
            });
        if spawned.is_err() {
            app.set_busy(false);
        }
    });
    let (w, t) = (app.as_weak(), tx.clone());
    app.on_layout_remove(move || {
        let Some(app) = w.upgrade() else { return };
        app.set_busy(true);
        let _ = t.send(Command::RemoveLayout { index: selected() });
    });

    let weak = app.as_weak();
    app.on_button_copy_normal(move |modifier| {
        let Some(app) = weak.upgrade() else { return };
        editor(|e| e.copy_normal(u8::try_from(modifier).unwrap_or(0)));
        show_buttons(&app);
        update_dirty(&app);
    });

    (tx, thread)
}

fn editor(f: impl FnOnce(&mut ButtonEditor)) {
    STATE.with(|s| f(&mut s.borrow_mut().editor));
}

/// Runs `f` with the keymap editor and the selected device's keymap
/// capability.
fn keys(f: impl FnOnce(&mut KeymapEditor, &KeymapCap)) {
    STATE.with(|s| {
        let mut state = s.borrow_mut();
        let state = &mut *state;
        let Some(device) = state.devices.get(state.selected) else {
            return;
        };
        if let Some(cap) = KeymapCap::find(&device.capabilities) {
            f(&mut state.keys, &cap);
        }
    });
}

/// Fills the keymap editor's properties from its state.
fn show_keymap(app: &AppWindow) {
    STATE.with(|s| {
        let state = s.borrow();
        let e = &state.keys;
        let Some(cap) = state
            .devices
            .get(state.selected)
            .and_then(|d| KeymapCap::find(&d.capabilities))
        else {
            return;
        };
        if e.edits.is_empty() {
            return;
        }
        let code_at = |list: &[u16], layer: usize, row: u8, col: u8| {
            list.get(cap.index(layer, row, col)).copied().unwrap_or(0)
        };
        let items: Vec<KeyView> = cap
            .keys
            .iter()
            .map(|k| {
                let code = code_at(&e.edits, e.layer, k.row, k.col);
                let original = code_at(&e.original, e.layer, k.row, k.col);
                let empty = code <= 1;
                // Transparent keys show the base layer in grey.
                let label = if code == 1 && e.layer > 0 {
                    cap.label(code_at(&e.edits, 0, k.row, k.col), true)
                } else {
                    cap.label(code, true)
                };
                KeyView {
                    x: f32::from(k.x) / 4.0,
                    y: f32::from(k.y) / 4.0,
                    w: f32::from(k.w) / 4.0,
                    h: f32::from(k.h) / 4.0,
                    label: label.into(),
                    faint: empty,
                    changed: code != original,
                    locked: cap.locked(original),
                }
            })
            .collect();
        let width = cap
            .keys
            .iter()
            .map(|k| f32::from(k.x + k.w) / 4.0)
            .fold(0.0, f32::max);
        let height = cap
            .keys
            .iter()
            .map(|k| f32::from(k.y + k.h) / 4.0)
            .fold(0.0, f32::max);
        app.set_keymap_keys(model(items));
        app.set_keymap_width(width);
        app.set_keymap_height(height);
        let names: Vec<String> = (0..cap.layers.len()).map(|l| cap.layer_name(l)).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        app.set_keymap_layers(texts(&names));
        app.set_keymap_layer(e.layer as i32);
        app.set_keymap_selected(e.selected.map_or(-1, |i| i as i32));
        let kinds = keymap::kinds(e.layer);
        let kind_names: Vec<&str> = kinds.iter().map(|&(_, n)| n).collect();
        app.set_keymap_kinds(texts(&kind_names));
        let Some((key, i)) = e
            .selected
            .and_then(|k| cap.keys.get(k))
            .zip(e.selected_index(&cap))
        else {
            app.set_keymap_title(SharedString::new());
            return;
        };
        let code = e.edits[i];
        let base = cap.label(code_at(&e.original, 0, key.row, key.col), false);
        let layer = cap.layer_name(e.layer);
        app.set_keymap_title(trf!("Key “{base}” · {layer}", "Taste „{base}“ · {layer}").into());
        app.set_keymap_current(cap.label(code, false).into());
        app.set_keymap_locked(cap.locked(e.original[i]));
        let (kind, choice) = keymap::kind_and_choice(code, cap.version);
        let kind = e.pending_kind.unwrap_or(kind);
        app.set_keymap_kind(kind);
        app.set_keymap_kind_pos(
            kinds
                .iter()
                .position(|&(k, _)| k == kind)
                .map_or(-1, |p| p as i32),
        );
        app.set_keymap_choices(texts(&keymap::choices(kind)));
        app.set_keymap_choice(if e.pending_kind.is_some() { -1 } else { choice });
        app.set_keymap_key_label(if kind == keymap::KIND_KEY && e.pending_kind.is_none() {
            cap.label(code, false).into()
        } else {
            SharedString::new()
        });
    });
}

/// Fills the button editor's properties from its state.
fn show_buttons(app: &AppWindow) {
    STATE.with(|s| {
        let state = s.borrow();
        let e = &state.editor;
        let original: &[ButtonAssign] = state
            .devices
            .get(state.selected)
            .and_then(|d| d.settings.as_ref().ok())
            .map_or(&[], |s| s.buttons.as_slice());
        let items: Vec<ButtonItem> = e
            .infos
            .iter()
            .map(|info| {
                let current = e.assign(info.id, e.layer);
                let action = current.map_or(Action::Disabled, |a| a.action());
                ButtonItem {
                    name: buttons::button_name(info).into(),
                    action: buttons::action_label(action).into(),
                    locked: info.locked,
                    changed: current.is_some_and(|c| !original.contains(c)),
                }
            })
            .collect();
        app.set_button_items(model(items));
        app.set_button_grid_count(e.grid as i32);
        app.set_button_layers(i32::from(e.layers));
        app.set_button_layer(i32::from(e.layer));
        app.set_button_selected(e.selected.map_or(-1, |i| i as i32));
        let action = e
            .selected
            .and_then(|i| e.infos.get(i))
            .and_then(|info| e.assign(info.id, e.layer))
            .map_or(Action::Disabled, |a| a.action());
        let (kind, choice) = buttons::kind_and_choice(action);
        app.set_button_kind(e.pending_kind.unwrap_or(kind));
        app.set_button_choice(if e.pending_kind.is_some() { -1 } else { choice });
        app.set_button_key_label(match action {
            Action::Key { .. } if e.pending_kind.is_none() => buttons::action_label(action).into(),
            _ => SharedString::new(),
        });
    });
}

fn selected() -> usize {
    STATE.with(|s| s.borrow().selected)
}

/// Reads all devices again shortly; waits while the user edits, a plan is
/// shown or a write runs.
fn schedule_reload(app: &AppWindow) {
    let weak = app.as_weak();
    RELOAD.with(|timer| {
        timer.start(TimerMode::SingleShot, RELOAD_DELAY, move || {
            let Some(app) = weak.upgrade() else { return };
            if app.get_busy() || app.get_dialog_open() || app.get_dirty() {
                schedule_reload(&app);
                return;
            }
            log::info!("devices changed; reading them again");
            STATE.with(|s| {
                if let Some(tx) = &s.borrow().commands {
                    app.set_loading(true);
                    let _ = tx.send(Command::Load);
                }
            });
        });
    });
}

fn on_event(app: &AppWindow, event: Event) {
    match event {
        Event::Devices(devices) => {
            let items: Vec<DeviceItem> = devices.iter().map(device_item).collect();
            // Keep the selected device selected if it is still there.
            let index = STATE.with(|s| {
                let mut state = s.borrow_mut();
                let previous = state.devices.get(state.selected).map(|d| d.name.clone());
                state.devices = devices;
                previous
                    .and_then(|name| state.devices.iter().position(|d| d.name == name))
                    .unwrap_or(0)
            });
            app.set_devices(model(items));
            app.set_loading(false);
            show_device(app, index);
            watch_sleeping(app);
        }
        Event::Woke => {
            WAKE.with(Timer::stop);
            schedule_reload(app);
        }
        Event::Planned(None) => {
            app.set_busy(false);
            show_device(app, selected());
            show_message(
                app,
                tr!(
                    "The device already has these values; there is nothing to write.",
                    "Das Gerät hat diese Werte schon; es gibt nichts zu schreiben."
                ),
                Tone::Info,
            );
        }
        Event::Planned(Some(plan)) => {
            app.set_busy(false);
            app.set_dialog(plan_view(plan));
            app.set_dialog_open(true);
        }
        Event::Written {
            index,
            view,
            message,
            tone,
        } => {
            app.set_busy(false);
            app.set_dialog_open(false);
            let item = device_item(&view);
            STATE.with(|s| {
                if let Some(slot) = s.borrow_mut().devices.get_mut(index) {
                    *slot = view;
                }
            });
            app.get_devices().set_row_data(index, item);
            if index == selected() {
                show_device(app, index);
            }
            show_message(app, &message, tone);
            feder_win::coordination::request_tray_refresh();
        }
        Event::LayoutChanged {
            select,
            message,
            tone,
        } => {
            app.set_busy(false);
            let index = select.and_then(|name| {
                STATE.with(|s| s.borrow().devices.iter().position(|d| d.name == name))
            });
            if let Some(index) = index {
                show_device(app, index);
            }
            show_message(app, &message, tone);
        }
        Event::Failed(message) => {
            app.set_busy(false);
            app.set_dialog_open(false);
            show_message(app, &message, Tone::Error);
        }
    }
}

/// After a language switch: the device list and the shown page in the new
/// language. A page with changes not yet applied keeps them.
pub fn retranslate(app: &AppWindow) {
    let items: Vec<DeviceItem> =
        STATE.with(|s| s.borrow().devices.iter().map(device_item).collect());
    if items.is_empty() {
        return;
    }
    app.set_devices(model(items));
    if !app.get_dirty() && !app.get_busy() {
        show_device(app, selected());
    }
}

/// While a device sleeps, asks every few seconds whether it answers again.
fn watch_sleeping(app: &AppWindow) {
    let any = STATE.with(|s| s.borrow().devices.iter().any(|d| d.asleep));
    WAKE.with(|timer| {
        if !any {
            timer.stop();
            return;
        }
        let weak = app.as_weak();
        timer.start(TimerMode::Repeated, WAKE_CHECK, move || {
            let Some(app) = weak.upgrade() else { return };
            if app.get_busy() || app.get_dialog_open() || app.get_loading() {
                return;
            }
            STATE.with(|s| {
                if let Some(tx) = &s.borrow().commands {
                    let _ = tx.send(Command::CheckAwake);
                }
            });
        });
    });
}

fn show_message(app: &AppWindow, text: &str, tone: Tone) {
    app.set_message(text.into());
    app.set_message_kind(match tone {
        Tone::Info => 0,
        Tone::Success => 1,
        Tone::Warning => 2,
        Tone::Error => 3,
    });
}

/// Shows device `index` with its current values and no pending edits.
fn show_device(app: &AppWindow, index: usize) {
    let (editor, keymap_editor, rgb_shown) = STATE.with(|s| {
        let mut state = s.borrow_mut();
        let index = index.min(state.devices.len().saturating_sub(1));
        state.selected = index;
        app.set_selected(index as i32);
        app.set_dirty(false);
        app.set_message(SharedString::new());
        let Some(device) = state.devices.get(index) else {
            app.set_cards(model(Vec::new()));
            app.set_can_restore(false);
            return (ButtonEditor::default(), KeymapEditor::default(), None);
        };
        let mut editor = ButtonEditor::default();
        let mut keymap_editor = KeymapEditor::default();
        let mut rgb_shown = None;
        match &device.settings {
            Ok(settings) => {
                let (stages, active, polling, lights) =
                    view::edit_state(settings, &device.capabilities);
                app.set_edit_stages(model(stages));
                app.set_edit_active(active);
                app.set_edit_polling(polling);
                app.set_edit_light_effect(model(lights.iter().map(|l| l.0).collect()));
                app.set_edit_light_color(model(lights.iter().map(|l| color(l.1)).collect()));
                app.set_edit_light_level(model(lights.iter().map(|l| l.2).collect()));
                let (mode, level, media) = view::keyboard_edit(settings, &device.capabilities);
                app.set_edit_backlight_mode(mode);
                app.set_edit_backlight_level(level);
                app.set_edit_media_keys(media);
                if let Some(rgb) = settings.rgb {
                    let shown = color(view::hue_sat_to_rgb(rgb.hue, rgb.saturation));
                    app.set_edit_rgb_effect(i32::from(rgb.effect));
                    app.set_edit_rgb_level(f32::from(rgb.brightness));
                    app.set_edit_rgb_speed(f32::from(rgb.speed));
                    app.set_edit_rgb_color(shown);
                    rgb_shown = Some((shown, rgb.hue, rgb.saturation));
                }
                let cards = cards(device);
                if cards.is_empty() && device.kind == CoreKind::Headset {
                    show_message(app, view::headset_text(), Tone::Info);
                }
                app.set_cards(model(cards));
                editor = ButtonEditor::load(&device.capabilities, &settings.buttons);
                keymap_editor = KeymapEditor::load(&settings.keymap);
            }
            Err(_) if device.asleep => {
                app.set_cards(model(Vec::new()));
                show_message(app, view::asleep_text(device.kind), Tone::Info);
            }
            Err(e) => {
                app.set_cards(model(Vec::new()));
                show_message(
                    app,
                    &trf!(
                        "The values could not be read ({e}). Move wireless devices briefly or press a key, then open Feder again.",
                        "Die Werte ließen sich nicht lesen ({e}). Funkgeräte kurz bewegen oder eine Taste drücken und Feder neu öffnen."
                    ),
                    Tone::Warning,
                );
            }
        }
        app.set_can_restore(device.newest_backup.is_some() && !device.asleep);
        app.set_can_restore_original(device.oldest_backup.is_some() && !device.asleep);
        app.set_restore_label(
            device
                .newest_backup
                .as_deref()
                .map(view::backup_label)
                .unwrap_or_default()
                .into(),
        );
        (editor, keymap_editor, rgb_shown)
    });
    STATE.with(|s| {
        let mut state = s.borrow_mut();
        state.editor = editor;
        state.keys = keymap_editor;
        state.rgb_shown = rgb_shown;
    });
    show_buttons(app);
    show_keymap(app);
}

/// Settings from the edit state of the selected device.
fn wanted(app: &AppWindow) -> Option<feder_core::DeviceSettings> {
    STATE.with(|s| {
        let state = s.borrow();
        let device = state.devices.get(state.selected)?;
        let current = device.settings.as_ref().ok()?;
        let stages: Vec<f32> = app.get_edit_stages().iter().collect();
        let lights: Vec<view::LightEdit> = app
            .get_edit_light_effect()
            .iter()
            .zip(app.get_edit_light_color().iter())
            .zip(app.get_edit_light_level().iter())
            .map(|((effect, c), level)| (effect, [c.red(), c.green(), c.blue()], level))
            .collect();
        let mut wanted = view::wanted(
            &stages,
            app.get_edit_active(),
            app.get_edit_polling(),
            &lights,
            current,
            &device.capabilities,
        );
        if !state.editor.edits.is_empty() {
            wanted.buttons = state.editor.edits.clone();
        }
        if !state.keys.edits.is_empty() {
            wanted.keymap = state.keys.edits.clone();
        }
        if let (Some(rgb), Some((shown, hue, saturation))) = (current.rgb, state.rgb_shown) {
            let tint = app.get_edit_rgb_color();
            let (hue, saturation) = if tint == shown {
                (hue, saturation)
            } else {
                view::rgb_to_hue_sat([tint.red(), tint.green(), tint.blue()])
            };
            wanted.rgb = Some(feder_core::RgbLight {
                effect: u8::try_from(app.get_edit_rgb_effect()).unwrap_or(rgb.effect),
                brightness: app.get_edit_rgb_level().round().clamp(0.0, 255.0) as u8,
                speed: app.get_edit_rgb_speed().round().clamp(0.0, 255.0) as u8,
                hue,
                saturation,
            });
        }
        (wanted.backlight, wanted.media_keys) = view::keyboard_wanted(
            app.get_edit_backlight_mode(),
            app.get_edit_backlight_level(),
            app.get_edit_media_keys(),
            current,
        );
        Some(wanted)
    })
}

fn update_dirty(app: &AppWindow) {
    let dirty = STATE.with(|s| {
        let state = s.borrow();
        let current = state
            .devices
            .get(state.selected)
            .and_then(|d| d.settings.as_ref().ok().cloned());
        current.is_some_and(|c| wanted(app).is_some_and(|w| w != c))
    });
    app.set_dirty(dirty);
    if dirty {
        app.set_message(SharedString::new());
    }
}

/// Adds a stage (double the last one, within the sensor's range) or removes
/// the active one.
fn edit_stages(app: &AppWindow, add: bool) {
    let Some((min, max, step, max_stages)) = STATE.with(|s| {
        let state = s.borrow();
        state.devices.get(state.selected).and_then(|d| {
            d.capabilities.iter().find_map(|c| match c {
                Capability::Dpi {
                    min,
                    max,
                    step,
                    max_stages,
                } => Some((
                    *min as f32,
                    *max as f32,
                    (*step).max(1) as f32,
                    usize::from(*max_stages),
                )),
                _ => None,
            })
        })
    }) else {
        return;
    };
    let mut stages: Vec<f32> = app.get_edit_stages().iter().collect();
    let mut active = app.get_edit_active().max(0) as usize;
    if add && stages.len() < max_stages {
        let last = stages.last().copied().unwrap_or(min);
        let next = ((last * 2.0 / step).round() * step).clamp(min, max);
        stages.push(next);
        active = stages.len() - 1;
    } else if !add && stages.len() > 1 {
        stages.remove(active.min(stages.len() - 1));
        active = active.min(stages.len() - 1);
    } else {
        return;
    }
    app.set_edit_stages(model(stages));
    app.set_edit_active(active as i32);
    // Recreate the cards so the DPI slider follows the new active stage.
    let cards: Vec<Card> = app.get_cards().iter().collect();
    app.set_cards(model(cards));
    update_dirty(app);
}

fn device_item(d: &DeviceView) -> DeviceItem {
    let kind_label = match d.kind {
        CoreKind::Mouse => tr!("Mouse", "Maus"),
        CoreKind::Keyboard => tr!("Keyboard", "Tastatur"),
        CoreKind::Headset => tr!("Headphones", "Kopfhörer"),
        CoreKind::Other => tr!("Device", "Gerät"),
    };
    let connection = match d.connection {
        Connection::Usb => tr!("USB cable", "USB-Kabel"),
        Connection::Receiver => tr!("Wireless receiver", "Funkempfänger"),
        Connection::Bluetooth => "Bluetooth",
        Connection::Virtual => tr!("Simulated", "Simuliert"),
    };
    let percent = d.battery.and_then(|b| b.percent).unwrap_or(0);
    let state = if d.asleep {
        tr!(" · asleep", " · schläft")
    } else {
        ""
    };
    DeviceItem {
        name: d.name.as_str().into(),
        detail: format!("{kind_label} · {connection}{state}").into(),
        kind: match d.kind {
            CoreKind::Mouse => DeviceKind::Mouse,
            CoreKind::Keyboard => DeviceKind::Keyboard,
            CoreKind::Headset | CoreKind::Other => DeviceKind::Headset,
        },
        has_battery: d.battery.is_some_and(|b| b.percent.is_some()),
        percent: i32::from(percent),
        charging: false,
        low: d.battery.is_some_and(|b| b.percent.is_some()) && percent <= LOW_PERCENT,
        asleep: d.asleep,
    }
}

fn color([r, g, b]: [u8; 3]) -> Color {
    Color::from_rgb_u8(r, g, b)
}

/// The palette plus the colours the zones have now.
fn palette(d: &DeviceView) -> Vec<Color> {
    let mut colors: Vec<[u8; 3]> = d
        .settings
        .as_ref()
        .map(|s| {
            s.lighting
                .iter()
                .filter_map(|l| l.colors.first().map(|&c| view::to_screen(c)))
                .collect()
        })
        .unwrap_or_default();
    for c in view::PALETTE {
        if !colors.contains(&c) {
            colors.push(c);
        }
    }
    colors.into_iter().map(color).collect()
}

/// The palette plus the keyboard's current colour.
fn rgb_palette(d: &DeviceView) -> Vec<Color> {
    let mut colors: Vec<[u8; 3]> = d
        .settings
        .as_ref()
        .ok()
        .and_then(|s| s.rgb)
        .map(|rgb| vec![view::hue_sat_to_rgb(rgb.hue, rgb.saturation)])
        .unwrap_or_default();
    for c in view::PALETTE {
        if !colors.contains(&c) {
            colors.push(c);
        }
    }
    colors.into_iter().map(color).collect()
}

fn cards(d: &DeviceView) -> Vec<Card> {
    let mut cards = capability_cards(d);
    if let Some(layout) = d.layout {
        let subtitle = match layout.source {
            LayoutSource::Missing => tr!(
                "Feder doesn't have a layout for this keyboard yet. Load the manufacturer's VIA definition (JSON file) and Feder will show the key assignment and lighting.",
                "Feder kennt für diese Tastatur noch kein Layout. Lade die VIA-Definition (JSON-Datei) des Herstellers, dann zeigt Feder Tastenbelegung und Beleuchtung."
            ),
            LayoutSource::Builtin => tr!(
                "Feder comes with its own layout for this keyboard. The manufacturer's VIA definition (JSON file) replaces it, e.g. if your keyboard looks different.",
                "Feder bringt ein eigenes Layout für diese Tastatur mit. Eine VIA-Definition (JSON-Datei) des Herstellers ersetzt es, z. B. wenn deine Tastatur anders aussieht."
            ),
            LayoutSource::Imported if layout.builtin => tr!(
                "The layout comes from an imported VIA definition. “Remove” restores Feder's own layout.",
                "Das Layout kommt aus einer importierten VIA-Definition. „Entfernen“ stellt Feders eigenes Layout wieder her."
            ),
            LayoutSource::Imported => tr!(
                "The layout comes from an imported VIA definition.",
                "Das Layout kommt aus einer importierten VIA-Definition."
            ),
        };
        cards.push(Card {
            kind: CardKind::Layout,
            title: tr!("VIA definition", "VIA-Definition").into(),
            subtitle: subtitle.into(),
            // 0 missing, 1 Feder's own, 2 imported.
            selected: match layout.source {
                LayoutSource::Missing => 0,
                LayoutSource::Builtin => 1,
                LayoutSource::Imported => 2,
            },
            ..Default::default()
        });
    }
    cards
}

fn capability_cards(d: &DeviceView) -> Vec<Card> {
    d.capabilities
        .iter()
        .filter_map(|c| match c {
            Capability::Dpi {
                min,
                max,
                step,
                max_stages,
            } => Some(Card {
                kind: CardKind::Dpi,
                title: tr!("Sensitivity", "Empfindlichkeit").into(),
                subtitle: tr!(
                    "DPI stages the DPI button switches between. The highlighted stage is active.",
                    "DPI-Stufen, zwischen denen die DPI-Taste wechselt. Die markierte Stufe ist aktiv."
                )
                .into(),
                minimum: *min as f32,
                maximum: *max as f32,
                step: *step as f32,
                value: f32::from(*max_stages),
                ..Default::default()
            }),
            Capability::PollingRate { rates_hz } => {
                let labels: Vec<String> = rates_hz
                    .iter()
                    .map(|r| {
                        if *r >= 1000 {
                            format!("{} kHz", r / 1000)
                        } else {
                            format!("{r} Hz")
                        }
                    })
                    .collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                Some(Card {
                    kind: CardKind::Polling,
                    title: tr!("Polling rate", "Abfragerate").into(),
                    subtitle: tr!(
                        "How often the mouse reports its position",
                        "Wie oft die Maus ihre Position meldet"
                    )
                    .into(),
                    options: texts(&refs),
                    ..Default::default()
                })
            }
            Capability::ButtonRemap { .. } => Some(Card {
                kind: CardKind::Buttons,
                title: tr!("Buttons", "Tasten").into(),
                subtitle: tr!(
                    "Assignment stored in the mouse; it also works without Feder and on other PCs",
                    "Belegung im Speicher der Maus; gilt auch ohne Feder und an anderen PCs"
                )
                .into(),
                ..Default::default()
            }),
            Capability::Backlight { levels } => Some(Card {
                kind: CardKind::Backlight,
                title: tr!("Keyboard backlight", "Tastaturbeleuchtung").into(),
                subtitle: tr!(
                    "Automatic based on ambient light, or a fixed brightness; the keyboard stores the setting itself",
                    "Automatisch nach Umgebungslicht oder eine feste Helligkeit; die Tastatur speichert die Einstellung selbst"
                )
                .into(),
                options: texts(&view::backlight_modes()),
                minimum: 1.0,
                maximum: f32::from(*levels),
                ..Default::default()
            }),
            Capability::RgbMatrix {
                effects,
                max_brightness,
            } => {
                let names: Vec<String> = effects.iter().map(|e| view::rgb_effect_label(e)).collect();
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                Some(Card {
                    kind: CardKind::Rgb,
                    title: tr!("Lighting", "Beleuchtung").into(),
                    subtitle: tr!(
                        "Effect, colour, brightness and speed; the keyboard stores them itself",
                        "Effekt, Farbe, Helligkeit und Tempo; die Tastatur speichert sie selbst"
                    )
                    .into(),
                    options: texts(&refs),
                    maximum: f32::from(*max_brightness),
                    colors: model(rgb_palette(d)),
                    ..Default::default()
                })
            }
            Capability::Keymap { .. } => Some(Card {
                kind: CardKind::Keymap,
                title: tr!("Key assignment", "Tastenbelegung").into(),
                subtitle: tr!(
                    "Click a key to reassign it. The keyboard stores the assignment itself; it also works without Feder.",
                    "Klick auf eine Taste, um sie neu zu belegen. Die Tastatur speichert die Belegung selbst; sie gilt auch ohne Feder."
                )
                .into(),
                ..Default::default()
            }),
            Capability::FnLock => Some(Card {
                kind: CardKind::Fnlock,
                title: tr!("Special functions on F1–F12", "Sonderfunktionen auf F1–F12").into(),
                subtitle: tr!(
                    "On: without Fn, the F keys trigger the functions printed on them (media, brightness …); with Fn you get F1–F12 (factory setting). Applies to the current Easy-Switch channel; Fn+Esc toggles it on the keyboard.",
                    "An: Die F-Tasten lösen ohne Fn die aufgedruckten Funktionen aus (Medien, Helligkeit …), mit Fn kommen F1–F12 (Werkseinstellung). Gilt für den aktuellen Easy-Switch-Kanal; Fn+Esc schaltet an der Tastatur um."
                )
                .into(),
                ..Default::default()
            }),
            Capability::Lighting { zones } => {
                let names: Vec<&str> = zones.iter().map(|z| view::zone_label(&z.name)).collect();
                Some(Card {
                    kind: CardKind::Lighting,
                    title: tr!("Lighting", "Beleuchtung").into(),
                    subtitle: tr!(
                        "Effect, colour and brightness per zone; the mouse stores them itself",
                        "Effekt, Farbe und Helligkeit je Zone; die Maus speichert sie selbst"
                    )
                    .into(),
                    labels: texts(&names),
                    values: model(zones.iter().map(|z| if z.rgb { 1.0 } else { 0.0 }).collect()),
                    options: texts(&view::effects()),
                    colors: model(palette(d)),
                    ..Default::default()
                })
            }
            _ => None,
        })
        .collect()
}

fn plan_view(plan: PlanText) -> PlanView {
    PlanView {
        title: plan.title.into(),
        changes: model(plan.changes.into_iter().map(SharedString::from).collect()),
        storage: plan.storage.into(),
        flash: plan.flash,
        backup: plan.backup.into(),
        notes: model(plan.notes.into_iter().map(SharedString::from).collect()),
        steps: model(
            plan.steps
                .into_iter()
                .map(|(label, bytes)| StepView {
                    label: label.into(),
                    bytes: bytes.into(),
                })
                .collect(),
        ),
    }
}
