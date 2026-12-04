//! Design probe (`feder-config --demo`): pages generated from the
//! capabilities of the simulated demo devices. Nothing talks to hardware.

use feder_core::mock::{self, MockSpec};
use feder_core::{Capability, Connection, DeviceKind as CoreKind, NoiseMode};
use slint::{Color, ComponentHandle, Model};

use crate::ui::{AppWindow, ButtonItem, Card, CardKind, DeviceItem, DeviceKind};
use crate::{model, texts, view};

/// Fills the window with the demo devices.
pub fn show(app: &AppWindow) {
    let specs = mock::demo_specs();
    let devices: Vec<DeviceItem> = specs.iter().map(device_item).collect();
    let pages: Vec<Vec<Card>> = specs.iter().map(|s| cards_for(&s.capabilities)).collect();

    app.set_demo(true);
    app.set_devices(model(devices));
    let start = std::env::args()
        .find_map(|a| {
            a.strip_prefix("--select=")
                .and_then(|n| n.parse::<usize>().ok())
        })
        .filter(|&n| n < pages.len())
        .unwrap_or(0);
    app.set_selected(start as i32);
    show_page(app, &pages[start]);

    let weak = app.as_weak();
    app.on_select(move |index| {
        if let (Some(app), Some(cards)) = (weak.upgrade(), pages.get(index as usize)) {
            show_page(&app, cards);
        }
    });
}

fn show_page(app: &AppWindow, cards: &[Card]) {
    app.set_edit_stages(model(vec![400.0, 800.0, 1600.0, 3200.0, 6400.0]));
    app.set_edit_active(2);
    app.set_edit_polling(
        cards
            .iter()
            .find(|c| c.kind == CardKind::Polling)
            .map_or(0, |c| c.selected),
    );
    let zones = cards
        .iter()
        .find(|c| c.kind == CardKind::Lighting)
        .map_or(0, |c| c.labels.row_count());
    app.set_edit_light_effect(model(vec![1; zones]));
    app.set_edit_light_color(model(
        [
            Color::from_rgb_u8(0x2E, 0xD5, 0x73),
            Color::from_rgb_u8(0x3B, 0x82, 0xF6),
        ]
        .into_iter()
        .cycle()
        .take(zones)
        .collect(),
    ));
    app.set_edit_light_level(model(vec![100.0; zones]));
    let buttons: Vec<ButtonItem> = cards
        .iter()
        .find(|c| c.kind == CardKind::Buttons)
        .map(|c| {
            c.labels
                .iter()
                .enumerate()
                .map(|(i, label)| ButtonItem {
                    name: format!("Seitentaste {}", i + 1).into(),
                    action: label,
                    locked: false,
                    changed: false,
                })
                .collect()
        })
        .unwrap_or_default();
    app.set_button_grid_count(if buttons.len() == 12 { 12 } else { 0 });
    app.set_button_layers(2);
    app.set_button_items(model(buttons));
    app.set_cards(model(cards.to_vec()));
}

fn device_item(spec: &MockSpec) -> DeviceItem {
    let kind = match spec.kind {
        CoreKind::Mouse => DeviceKind::Mouse,
        CoreKind::Keyboard => DeviceKind::Keyboard,
        CoreKind::Headset | CoreKind::Other => DeviceKind::Headset,
    };
    let kind_label = match spec.kind {
        CoreKind::Mouse => "Maus",
        CoreKind::Keyboard => "Tastatur",
        CoreKind::Headset => "Kopfhörer",
        CoreKind::Other => "Gerät",
    };
    let connection = match spec.connection {
        Connection::Usb => "USB-Kabel",
        Connection::Receiver => "Funkempfänger",
        Connection::Bluetooth => "Bluetooth",
        Connection::Virtual => "Simuliert",
    };
    let (percent, charging) = spec
        .battery
        .map_or((0, false), |b| (i32::from(b.start), b.charging));
    DeviceItem {
        name: spec.name.into(),
        detail: format!("{kind_label} · {connection}").into(),
        kind,
        has_battery: spec.battery.is_some(),
        percent,
        charging,
        low: spec.battery.is_some() && !charging && percent <= 15,
        asleep: false,
    }
}

fn card(kind: CardKind, title: &str, subtitle: &str) -> Card {
    Card {
        kind,
        title: title.into(),
        subtitle: subtitle.into(),
        ..Default::default()
    }
}

/// One card per capability; battery is shown separately as the hero card.
fn cards_for(capabilities: &[Capability]) -> Vec<Card> {
    capabilities
        .iter()
        .filter_map(|cap| {
            Some(match cap {
                Capability::Battery => return None,
                Capability::Dpi {
                    min,
                    max,
                    step,
                    max_stages,
                } => Card {
                    selected: 2,
                    value: f32::from(*max_stages),
                    minimum: *min as f32,
                    maximum: *max as f32,
                    step: *step as f32,
                    ..card(
                        CardKind::Dpi,
                        "Empfindlichkeit",
                        "DPI-Stufen, zwischen denen die DPI-Taste wechselt",
                    )
                },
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
                    Card {
                        options: texts(&refs),
                        selected: rates_hz.iter().position(|r| *r == 1000).unwrap_or(0) as i32,
                        ..card(
                            CardKind::Polling,
                            "Abfragerate",
                            "Wie oft die Maus ihre Position meldet",
                        )
                    }
                }
                Capability::Lighting { zones } => {
                    let refs: Vec<&str> = zones.iter().map(|z| view::zone_label(&z.name)).collect();
                    Card {
                        labels: texts(&refs),
                        values: model(
                            zones
                                .iter()
                                .map(|z| if z.rgb { 1.0 } else { 0.0 })
                                .collect(),
                        ),
                        colors: model(
                            view::PALETTE
                                .iter()
                                .map(|&[r, g, b]| Color::from_rgb_u8(r, g, b))
                                .collect(),
                        ),
                        options: texts(&view::EFFECTS),
                        ..card(
                            CardKind::Lighting,
                            "Beleuchtung",
                            "Effekt, Farbe und Helligkeit je Zone",
                        )
                    }
                }
                Capability::ButtonRemap { .. } => Card {
                    labels: texts(&[
                        "1", "2", "3", "4", "5", "6", "Strg + 1", "Strg + 2", "Strg + 3", "F1",
                        "F2", "Sprint",
                    ]),
                    options: texts(&["Normal", "HyperShift"]),
                    ..card(
                        CardKind::Buttons,
                        "Seitentasten",
                        "12 Tasten, gespeichert im Onboard-Profil der Maus",
                    )
                },
                Capability::OnboardProfiles { count } => {
                    let labels: Vec<String> = (1..=*count).map(|i| format!("Profil {i}")).collect();
                    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                    Card {
                        options: texts(&refs),
                        ..card(
                            CardKind::Profiles,
                            "Onboard-Profil",
                            "Im Gerät gespeichert, funktioniert auch ohne Feder",
                        )
                    }
                }
                Capability::Backlight { levels } => Card {
                    options: texts(&view::BACKLIGHT_MODES),
                    minimum: 1.0,
                    maximum: f32::from(*levels),
                    ..card(
                        CardKind::Backlight,
                        "Tastaturbeleuchtung",
                        "Automatisch nach Umgebungslicht oder eine feste Helligkeit",
                    )
                },
                Capability::FnLock => Card {
                    value: 1.0,
                    ..card(
                        CardKind::Fnlock,
                        "Sonderfunktionen auf F1–F12",
                        "An: Die F-Tasten lösen ohne Fn die aufgedruckten Funktionen aus",
                    )
                },
                Capability::NoiseControl { modes } => {
                    let labels: Vec<&str> = modes
                        .iter()
                        .map(|m| match m {
                            NoiseMode::Off => "Aus",
                            NoiseMode::Anc => "ANC",
                            NoiseMode::AdaptiveAnc => "Adaptiv",
                            NoiseMode::Transparency => "Transparenz",
                            NoiseMode::WindReduction => "Wind",
                        })
                        .collect();
                    Card {
                        options: texts(&labels),
                        selected: 1,
                        ..card(
                            CardKind::Noise,
                            "Geräuschunterdrückung",
                            "Aktive Geräuschunterdrückung und Umgebungsmodus",
                        )
                    }
                }
                Capability::Equalizer {
                    bands_hz,
                    min_db,
                    max_db,
                } => {
                    let labels: Vec<String> = bands_hz
                        .iter()
                        .map(|f| {
                            if *f >= 1000 {
                                format!("{}k", f / 1000)
                            } else {
                                f.to_string()
                            }
                        })
                        .collect();
                    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                    let curve = [3.0, 2.5, 1.5, 0.5, 0.0, -0.5, 0.0, 1.0, 2.0, 2.5];
                    Card {
                        labels: texts(&refs),
                        values: model(curve.iter().take(bands_hz.len()).copied().collect()),
                        minimum: f32::from(*min_db),
                        maximum: f32::from(*max_db),
                        step: 0.5,
                        ..card(CardKind::Equalizer, "Equalizer", "10 Bänder, ±6 dB")
                    }
                }
                Capability::Gestures => Card {
                    labels: texts(&[
                        "Einmal tippen",
                        "Zweimal tippen",
                        "Dreimal tippen",
                        "Lang drücken",
                    ]),
                    options: texts(&[
                        "Play/Pause",
                        "Play/Pause",
                        "Lauter",
                        "Nächster Titel",
                        "Sprachassistent",
                        "Spielmodus",
                        "ANC wechseln",
                        "ANC wechseln",
                    ]),
                    ..card(
                        CardKind::Gestures,
                        "Touch-Gesten",
                        "Aktion je Ohrhörer und Geste",
                    )
                },
                Capability::Keymap { .. } | Capability::RgbMatrix { .. } => return None,
            })
        })
        .collect()
}
