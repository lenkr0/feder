//! Connects the window with the device thread: shows devices, keeps the
//! edit state, and walks the user through plan → confirm → write.

use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::time::Duration;

use feder_core::{Capability, Connection, DeviceKind as CoreKind};
use feder_win::watch::HidWatcher;
use slint::{Color, ComponentHandle, Model, SharedString, Timer, TimerMode};

use crate::ui::{AppWindow, Card, CardKind, DeviceItem, DeviceKind, PlanView, StepView};
use crate::view;
use crate::worker::{self, Command, DeviceView, Event, PlanText, Tone};
use crate::{model, texts};

/// Lowest battery level shown as "low" in the window.
const LOW_PERCENT: u8 = 15;

/// Wait after the last plug/unplug notification before reading devices
/// again (one device brings several HID interfaces).
const RELOAD_DELAY: Duration = Duration::from_millis(800);

#[derive(Default)]
struct State {
    devices: Vec<DeviceView>,
    selected: usize,
    commands: Option<Sender<Command>>,
    watcher: Option<HidWatcher>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static RELOAD: Timer = Timer::default();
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

    (tx, thread)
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
        }
        Event::Planned(None) => {
            app.set_busy(false);
            show_device(app, selected());
            show_message(
                app,
                "Die Maus hat diese Werte schon; es gibt nichts zu schreiben.",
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
        Event::Failed(message) => {
            app.set_busy(false);
            app.set_dialog_open(false);
            show_message(app, &message, Tone::Error);
        }
    }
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
    STATE.with(|s| {
        let mut state = s.borrow_mut();
        let index = index.min(state.devices.len().saturating_sub(1));
        state.selected = index;
        app.set_selected(index as i32);
        app.set_dirty(false);
        app.set_message(SharedString::new());
        let Some(device) = state.devices.get(index) else {
            app.set_cards(model(Vec::new()));
            app.set_can_restore(false);
            return;
        };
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
                app.set_cards(model(cards(device)));
            }
            Err(e) => {
                app.set_cards(model(Vec::new()));
                show_message(
                    app,
                    &format!(
                        "Die Werte ließen sich nicht lesen ({e}). Funkmäuse kurz bewegen und Feder neu öffnen."
                    ),
                    Tone::Warning,
                );
            }
        }
        app.set_can_restore(device.newest_backup.is_some());
        app.set_can_restore_original(device.oldest_backup.is_some());
        app.set_restore_label(
            device
                .newest_backup
                .as_deref()
                .map(view::backup_label)
                .unwrap_or_default()
                .into(),
        );
    });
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
        Some(view::wanted(
            &stages,
            app.get_edit_active(),
            app.get_edit_polling(),
            &lights,
            current,
            &device.capabilities,
        ))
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
        CoreKind::Mouse => "Maus",
        CoreKind::Keyboard => "Tastatur",
        CoreKind::Headset => "Kopfhörer",
        CoreKind::Other => "Gerät",
    };
    let connection = match d.connection {
        Connection::Usb => "USB-Kabel",
        Connection::Receiver => "Funkempfänger",
        Connection::Bluetooth => "Bluetooth",
        Connection::Virtual => "Simuliert",
    };
    let percent = d.battery.and_then(|b| b.percent).unwrap_or(0);
    DeviceItem {
        name: d.name.as_str().into(),
        detail: format!("{kind_label} · {connection}").into(),
        kind: match d.kind {
            CoreKind::Mouse => DeviceKind::Mouse,
            CoreKind::Keyboard => DeviceKind::Keyboard,
            CoreKind::Headset | CoreKind::Other => DeviceKind::Headset,
        },
        has_battery: d.battery.is_some_and(|b| b.percent.is_some()),
        percent: i32::from(percent),
        charging: false,
        low: d.battery.is_some_and(|b| b.percent.is_some()) && percent <= LOW_PERCENT,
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

fn cards(d: &DeviceView) -> Vec<Card> {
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
                title: "Empfindlichkeit".into(),
                subtitle: "DPI-Stufen, zwischen denen die DPI-Taste wechselt. Die markierte Stufe ist aktiv.".into(),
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
                    title: "Abfragerate".into(),
                    subtitle: "Wie oft die Maus ihre Position meldet".into(),
                    options: texts(&refs),
                    ..Default::default()
                })
            }
            Capability::Lighting { zones } => {
                let names: Vec<&str> = zones.iter().map(|z| view::zone_label(&z.name)).collect();
                Some(Card {
                    kind: CardKind::Lighting,
                    title: "Beleuchtung".into(),
                    subtitle: "Effekt, Farbe und Helligkeit je Zone; die Maus speichert sie selbst".into(),
                    labels: texts(&names),
                    values: model(zones.iter().map(|z| if z.rgb { 1.0 } else { 0.0 }).collect()),
                    options: texts(&view::EFFECTS),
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
