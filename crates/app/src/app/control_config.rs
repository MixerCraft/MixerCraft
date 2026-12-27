//! The settings window for a channel's fader and buttons, and for a spare button: how a button acts and
//! when its light is on, and how a fader's travel maps to volume. (A child module of `app`, so it can use
//! the app's private state.)
//!
//! The settings are kept beside the profile (see `Prefs`), never inside it, so profiles stay in MIDI
//! Mixer's format. The window edits copies and applies them on Save.

use super::*;
use crate::style::Palette;
use egui::Sense;
use mixercraft_core::config::{self, ButtonConfig, ButtonMode, Curve, FaderConfig, FaderOutput};
use mixercraft_core::{Feed, FeedConfig, LightMode, MidiAddress, MidiKind, OutputMode, Pickup};

/// What is being edited in one tab of the window.
#[derive(Clone)]
pub(super) enum Draft {
    Button(ButtonConfig),
    Fader(FaderConfig),
}

/// One tab of the settings window: one button or fader of the channel.
#[derive(Clone)]
pub(super) struct Tab {
    pub label: String,
    /// The profile control the settings belong to.
    pub control_id: String,
    pub draft: Draft,
}

/// The open window.
pub(super) struct ConfigWin {
    pub title: String,
    /// The channel it was opened from, for the live readout.
    pub group: Option<usize>,
    pub tabs: Vec<Tab>,
    pub current: usize,
}

/// Which address a MIDI "learn" is waiting to fill in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LearnSlot {
    ButtonLight,
    FaderFeedback,
    FaderOutput(usize),
}

/// The short name of a MIDI message type.
fn kind_name(k: MidiKind) -> &'static str {
    match k {
        MidiKind::Note => "Note",
        MidiKind::ControlChange => "CC",
        MidiKind::PitchBend => "Pitch bend",
        MidiKind::ChannelPressure => "Pressure",
    }
}

/// A MIDI address as text, such as "CC 7, channel 1".
fn describe(a: MidiAddress) -> String {
    match a.kind {
        MidiKind::PitchBend | MidiKind::ChannelPressure => {
            format!("{} ch {}", kind_name(a.kind), a.channel + 1)
        }
        _ => format!("{} ch {} #{}", kind_name(a.kind), a.channel + 1, a.number),
    }
}

impl MixerCraft {
    /// The settings key of a profile control.
    fn control_key(&self, control_id: &str) -> String {
        format!("{}|{}", self.engine.profile().id, control_id)
    }

    /// Give the engine the saved settings of the current profile.
    pub(super) fn push_configs(&mut self) {
        let prefix = format!("{}|", self.engine.profile().id);
        let prefs = self.store.get();
        let take = |m: &std::collections::BTreeMap<String, String>| {
            m.iter()
                .filter_map(|(k, v)| {
                    k.strip_prefix(&prefix)
                        .map(|id| (id.to_string(), v.clone()))
                })
                .collect::<Vec<_>>()
        };
        let buttons = take(&prefs.mixer.button_config)
            .into_iter()
            .map(|(k, v)| (k, ButtonConfig::from_text(&v)))
            .collect();
        let faders = take(&prefs.mixer.fader_config)
            .into_iter()
            .map(|(k, v)| (k, FaderConfig::from_text(&v)))
            .collect();
        self.engine.set_configs(buttons, faders);
        self.feedback.invalidate();
        self.scribble.invalidate();
    }

    /// The stored settings of a button, or the defaults.
    fn saved_button(&self, control_id: &str) -> ButtonConfig {
        self.store
            .get()
            .mixer
            .button_config
            .get(&self.control_key(control_id))
            .map(|t| ButtonConfig::from_text(t))
            .unwrap_or_default()
    }

    /// The stored settings of a fader, or the defaults.
    fn saved_fader(&self, control_id: &str) -> FaderConfig {
        self.store
            .get()
            .mixer
            .fader_config
            .get(&self.control_key(control_id))
            .map(|t| FaderConfig::from_text(t))
            .unwrap_or_default()
    }

    /// Open the settings of a channel: its fader and its mute, assign and run buttons.
    pub(super) fn open_channel_config(&mut self, g: usize) {
        let profile = self.engine.profile();
        let Some(group) = profile.groups.get(g) else {
            return;
        };
        let mut tabs = Vec::new();
        fn first<'a>(profile: &Profile, ids: &'a [String], want_fader: bool) -> Option<&'a String> {
            ids.iter().find(|id| {
                profile.control(id).is_some_and(|c| {
                    if want_fader {
                        matches!(c.kind, ControlKind::Fader(_))
                    } else {
                        matches!(c.kind, ControlKind::Button(_))
                    }
                })
            })
        }
        if let Some(id) = first(profile, &group.volume, true) {
            tabs.push(("Fader".to_string(), id.clone(), true));
        }
        let switch = if self.is_monitor(g) {
            "Dim button"
        } else if self.is_light(g) {
            "On/off button"
        } else {
            "Mute button"
        };
        for (label, ids) in [
            (switch, &group.mute),
            ("Assign button", &group.assign),
            ("Make default button", &group.run),
        ] {
            if let Some(id) = first(profile, ids, false) {
                tabs.push((label.to_string(), id.clone(), false));
            }
        }
        let name = self.label_of(g);
        let tabs: Vec<Tab> = tabs
            .into_iter()
            .map(|(label, control_id, fader)| Tab {
                draft: if fader {
                    Draft::Fader(self.saved_fader(&control_id))
                } else {
                    Draft::Button(self.saved_button(&control_id))
                },
                label,
                control_id,
            })
            .collect();
        if tabs.is_empty() {
            self.notify(
                "This channel has no fader or buttons on the controller to configure.".into(),
            );
            return;
        }
        self.config_win = Some(ConfigWin {
            title: format!("{name}: settings"),
            group: Some(g),
            tabs,
            current: 0,
        });
    }

    /// Open the settings of one button (a spare button on the Buttons page).
    pub(super) fn open_button_config(&mut self, control: usize) {
        let Some(c) = self.engine.profile().controls.get(control) else {
            return;
        };
        let (id, name) = (c.id.clone(), c.name.clone());
        self.config_win = Some(ConfigWin {
            title: format!("{name}: button settings"),
            group: None,
            tabs: vec![Tab {
                label: "Button".into(),
                draft: Draft::Button(self.saved_button(&id)),
                control_id: id,
            }],
            current: 0,
        });
    }

    /// Store the settings window's contents and close it.
    pub(super) fn save_config_win(&mut self) {
        let Some(win) = self.config_win.take() else {
            return;
        };
        self.cfg_learn = None;
        let pid = self.engine.profile().id.clone();
        self.store.update(|p| {
            for t in &win.tabs {
                let key = format!("{pid}|{}", t.control_id);
                match &t.draft {
                    Draft::Button(c) if c.is_default() => {
                        p.mixer.button_config.remove(&key);
                    }
                    Draft::Button(c) => {
                        p.mixer.button_config.insert(key, c.to_text());
                    }
                    Draft::Fader(c) if c.is_default() => {
                        p.mixer.fader_config.remove(&key);
                    }
                    Draft::Fader(c) => {
                        p.mixer.fader_config.insert(key, c.to_text());
                    }
                }
            }
        });
        self.push_configs();
    }

    /// A MIDI message arrived while "learn" was waiting: put its address in the draft.
    pub(super) fn apply_learned(&mut self, slot: LearnSlot, address: MidiAddress) {
        let Some(win) = self.config_win.as_mut() else {
            return;
        };
        let Some(tab) = win.tabs.get_mut(win.current) else {
            return;
        };
        match (&mut tab.draft, slot) {
            (Draft::Button(c), LearnSlot::ButtonLight) => c.indicator = Some(address),
            (Draft::Fader(c), LearnSlot::FaderFeedback) => c.feedback = Some(address),
            (Draft::Fader(c), LearnSlot::FaderOutput(i)) => {
                if let Some(o) = c.outputs.get_mut(i) {
                    o.address = address;
                }
            }
            _ => {}
        }
    }

    /// Draw the settings window of a channel or button, if it is open.
    pub(super) fn control_config_window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.config_win.is_none() {
            return;
        }
        let pal = self.style.palette.clone();
        let (mut save, mut cancel) = (false, false);
        let mut win = self.config_win.take().expect("checked above");
        let mut learn = self.cfg_learn;
        let live = self.live_view(&win);
        // Lights and monitors have brightness and are switched off, rather than volume and mute.
        let dims = win.group.is_some_and(|g| self.is_monitor(g));
        let lights = win.group.is_some_and(|g| self.is_light(g));
        let sound = !dims && !lights;
        let muted_word = match (dims, lights) {
            (true, _) => ", dimmed",
            (_, true) => ", off",
            _ => ", muted",
        };
        let modal = egui::Modal::new(ui.make_persistent_id("control_config")).show(&ctx, |ui| {
            // As wide as the program window allows, and the same size on every tab.
            let screen = ui.ctx().content_rect().size();
            ui.set_width((screen.x - 48.0).clamp(560.0, 860.0));
            if crate::widgets::dialog_header(ui, &win.title) {
                cancel = true;
            }
            if win.tabs.len() > 1 {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    for (i, t) in win.tabs.iter().enumerate() {
                        let tab = egui::Button::selectable(win.current == i, &t.label);
                        if ui.add_sized([130.0, 30.0], tab).clicked() {
                            win.current = i;
                            learn = None;
                        }
                    }
                });
            }
            ui.separator();
            let current = win.current;
            let height = (screen.y - 190.0).clamp(240.0, 640.0);
            egui::ScrollArea::vertical()
                .id_salt(current)
                // Always there, so the columns don't shift from one tab to the next.
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .min_scrolled_height(height)
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if let Some(tab) = win.tabs.get_mut(current) {
                        match &mut tab.draft {
                            Draft::Button(c) => {
                                button_tab(ui, c, &mut learn, &live, &pal, muted_word)
                            }
                            Draft::Fader(c) => fader_tab(ui, c, &mut learn, &live, &pal, sound),
                        }
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add(crate::widgets::primary("Save", pal.accent, pal.on_accent))
                    .clicked()
                {
                    save = true;
                }
                if ui.add(crate::widgets::secondary("Cancel")).clicked() {
                    cancel = true;
                }
                ui.label(
                    RichText::new("Changes apply when you save.")
                        .small()
                        .color(pal.muted),
                );
            });
        });
        if modal.should_close() {
            cancel = true;
        }
        self.cfg_learn = learn;
        self.config_win = Some(win);
        if save {
            self.save_config_win();
        } else if cancel {
            self.config_win = None;
            self.cfg_learn = None;
        }
    }

    /// What the window shows live: the held / switched state of a button, the fader's position and volume.
    fn live_view(&self, win: &ConfigWin) -> Live {
        let Some(tab) = win.tabs.get(win.current) else {
            return Live::default();
        };
        let profile = self.engine.profile();
        let ci = profile.controls.iter().position(|c| c.id == tab.control_id);
        let mut live = Live {
            address: ci.map(|i| describe(profile.controls[i].address)),
            name: ci.map(|i| profile.controls[i].name.clone()),
            ..Live::default()
        };
        if let Some(i) = ci {
            live.held = self.engine.is_pressed(i);
            live.switch_on = self.engine.is_toggled(i);
        }
        if let Some(g) = win.group {
            let (volume, muted, running, _) = self.engine.view(g);
            live.volume = Some(volume);
            live.muted = muted;
            live.running = running;
            live.assigned = *self.engine.target(g) != Target::Unassigned;
            live.device = matches!(self.engine.target(g), Target::Device(_));
            live.hardware = self.engine.hardware_fader(g).map(|h| h.0);
            live.position = self.engine.fader_position(g);
        }
        live.last_midi = self.activity.front().cloned();
        live
    }
}

/// What the controller is doing right now, shown inside the settings window.
#[derive(Default)]
pub(super) struct Live {
    address: Option<String>,
    name: Option<String>,
    held: bool,
    switch_on: bool,
    volume: Option<f32>,
    hardware: Option<f32>,
    position: Option<f32>,
    muted: bool,
    running: bool,
    device: bool,
    assigned: bool,
    last_midi: Option<String>,
}

/// A titled box of related settings.
pub(super) fn group_box<R>(
    ui: &mut egui::Ui,
    pal: &Palette,
    title: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(pal.raised)
        .stroke(Stroke::new(1.0, pal.divider))
        .corner_radius(f32::from(pal.radius) + 2.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong());
            ui.add_space(4.0);
            add(ui)
        })
        .inner
}

/// An address editor: type, channel, control, learn and reset. `kinds` lists the types offered.
fn address_row(
    ui: &mut egui::Ui,
    id: String,
    a: &mut MidiAddress,
    kinds: &[MidiKind],
    slot: LearnSlot,
    learn: &mut Option<LearnSlot>,
    pal: &Palette,
) {
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(format!("addr_kind_{id}"))
            .icon(crate::widgets::chevron)
            .width(96.0)
            .selected_text(kind_name(a.kind))
            .show_ui(ui, |ui| {
                for k in kinds {
                    ui.selectable_value(&mut a.kind, *k, kind_name(*k));
                }
            });
        let mut ch = u32::from(a.channel) + 1;
        ui.label(RichText::new("Channel").small().color(pal.muted));
        if ui
            .add(egui::DragValue::new(&mut ch).range(1..=16))
            .changed()
        {
            a.channel = (ch.clamp(1, 16) - 1) as u8;
        }
        if matches!(a.kind, MidiKind::Note | MidiKind::ControlChange) {
            let mut n = u32::from(a.number);
            ui.label(RichText::new("Control").small().color(pal.muted));
            if ui
                .add(egui::DragValue::new(&mut n).range(0..=127))
                .changed()
            {
                a.number = n.clamp(0, 127) as u8;
            }
        } else {
            a.number = 0;
        }
        let waiting = *learn == Some(slot);
        if ui
            .selectable_label(
                waiting,
                if waiting {
                    "Press it on the controller…"
                } else {
                    "Detect"
                },
            )
            .on_hover_text(
                "Press or move the control on your controller and this is filled in for you",
            )
            .clicked()
        {
            *learn = if waiting { None } else { Some(slot) };
        }
    });
}

/// Width of the column that shows what the controller is doing.
const LIVE_W: f32 = 240.0;

/// Width of the settings column: everything beside the live column.
fn main_column(ui: &egui::Ui) -> f32 {
    ui.available_width() - LIVE_W - ui.spacing().item_spacing.x
}

/// The settings of one button: when it acts and when its light is on.
fn button_tab(
    ui: &mut egui::Ui,
    c: &mut ButtonConfig,
    learn: &mut Option<LearnSlot>,
    live: &Live,
    pal: &Palette,
    muted_word: &str,
) {
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(main_column(ui));
            group_box(ui, pal, "Behaviour", |ui| {
                ui.label(RichText::new("Act on").small().color(pal.muted));
                egui::ComboBox::from_id_salt("button_mode").icon(crate::widgets::chevron)
                    .width(260.0)
                    .selected_text(c.mode.label())
                    .show_ui(ui, |ui| {
                        for m in ButtonMode::ALL {
                            ui.selectable_value(&mut c.mode, m, m.label());
                        }
                    });
                ui.label(RichText::new(c.mode.help()).small().color(pal.muted));
            });
            ui.add_space(6.0);
            group_box(ui, pal, "Light", |ui| {
                ui.label(RichText::new("Button light").small().color(pal.muted));
                egui::ComboBox::from_id_salt("button_light").icon(crate::widgets::chevron)
                    .width(260.0)
                    .selected_text(c.light.label())
                    .show_ui(ui, |ui| {
                        for m in LightMode::ALL {
                            ui.selectable_value(&mut c.light, m, m.label());
                        }
                    });
                ui.label(RichText::new(c.light.help()).small().color(pal.muted));
                ui.add_space(8.0);
                let mut own = c.indicator.is_some();
                if ui
                    .checkbox(&mut own, "Use a different light on the controller")
                    .on_hover_text("Some controllers light a button with a different note or controller than the one it sends")
                    .changed()
                {
                    c.indicator = own.then_some(MidiAddress {
                        kind: MidiKind::Note,
                        channel: 0,
                        number: 0,
                    });
                    if !own && *learn == Some(LearnSlot::ButtonLight) {
                        *learn = None;
                    }
                }
                if let Some(a) = c.indicator.as_mut() {
                    address_row(
                        ui,
                        "light".to_string(),
                        a,
                        &[MidiKind::Note, MidiKind::ControlChange],
                        LearnSlot::ButtonLight,
                        learn,
                        pal,
                    );
                    ui.label(
                        RichText::new("The controller's output must be chosen in Settings so it can receive the light.")
                            .small()
                            .color(pal.muted),
                    );
                } else {
                    ui.label(RichText::new("Using the light named in the profile.").small().color(pal.muted));
                }
            });
        });
        ui.vertical(|ui| {
            ui.set_width(LIVE_W);
            group_box(ui, pal, "Live", |ui| {
                if let Some(n) = &live.name {
                    ui.label(RichText::new(n).strong());
                }
                if let Some(a) = &live.address {
                    ui.label(RichText::new(format!("Sends: {a}")).small().color(pal.muted));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Button");
                    ui.label(
                        RichText::new(if live.held { "held down" } else { "released" })
                            .color(if live.held { pal.accent } else { pal.muted }),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Its own switch");
                    ui.label(RichText::new(if live.switch_on { "on" } else { "off" }).color(
                        if live.switch_on { pal.accent } else { pal.muted },
                    ));
                });
                if live.volume.is_some() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "Channel: {}{}{}",
                            if live.assigned { "assigned" } else { "not assigned" },
                            if live.muted { muted_word } else { "" },
                            match (live.running, live.device) {
                                (true, true) => ", the Windows default",
                                (true, false) => ", running",
                                (false, _) => "",
                            },
                        ))
                        .small()
                        .color(pal.muted),
                    );
                }
                ui.label(
                    RichText::new("Press the button to test it.")
                        .small()
                        .color(pal.faint),
                );
            });
        });
    });
}

/// A small picture of a curve, for the preset cards and the editor background.
fn draw_curve(painter: &egui::Painter, rect: egui::Rect, curve: &Curve, stroke: Stroke) {
    let pts: Vec<egui::Pos2> = (0..=48)
        .map(|i| {
            let x = i as f32 / 48.0;
            egui::pos2(
                rect.left() + x * rect.width(),
                rect.bottom() - curve.apply(x) * rect.height(),
            )
        })
        .collect();
    painter.add(egui::Shape::line(pts, stroke));
}

/// The row of fader curves to choose from, each drawn as a small graph.
fn curve_cards(ui: &mut egui::Ui, curve: &mut Curve, pal: &Palette) {
    let cards: [(Curve, bool); 5] = [
        (Curve::Linear, matches!(curve, Curve::Linear)),
        (Curve::Exponential, matches!(curve, Curve::Exponential)),
        (Curve::Logarithmic, matches!(curve, Curve::Logarithmic)),
        (Curve::SCurve, matches!(curve, Curve::SCurve)),
        (Curve::Custom(Vec::new()), matches!(curve, Curve::Custom(_))),
    ];
    ui.horizontal_wrapped(|ui| {
        for (c, selected) in cards {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(104.0, 88.0), Sense::click());
            let p = ui.painter();
            p.rect(
                rect,
                f32::from(pal.radius) + 2.0,
                if resp.hovered() {
                    pal.hover
                } else {
                    pal.sunken
                },
                Stroke::new(
                    if selected { 2.0 } else { 1.0 },
                    if selected { pal.accent } else { pal.divider },
                ),
                egui::StrokeKind::Inside,
            );
            p.text(
                rect.left_top() + egui::vec2(8.0, 6.0),
                egui::Align2::LEFT_TOP,
                c.label(),
                egui::FontId::proportional(12.0),
                pal.text,
            );
            let area = egui::Rect::from_min_max(
                rect.left_top() + egui::vec2(12.0, 26.0),
                rect.right_bottom() - egui::vec2(12.0, 10.0),
            );
            p.rect_stroke(
                area,
                2.0,
                Stroke::new(1.0, pal.divider),
                egui::StrokeKind::Inside,
            );
            let shown = match &c {
                Curve::Custom(_) => match curve {
                    Curve::Custom(pts) => Curve::Custom(pts.clone()),
                    _ => Curve::Custom(Curve::straight()),
                },
                other => other.clone(),
            };
            draw_curve(
                p,
                area,
                &shown,
                Stroke::new(1.6, if selected { pal.accent } else { pal.muted }),
            );
            if resp.on_hover_text(c.help()).clicked() && !selected {
                *curve = match c {
                    // A custom curve starts from the shape that was showing, so it can be bent from there.
                    Curve::Custom(_) => Curve::Custom(
                        (0..=4)
                            .map(|i| {
                                let x = i as f32 / 4.0;
                                [x, curve.apply(x)]
                            })
                            .collect(),
                    ),
                    other => other,
                };
            }
        }
    });
}

/// Drag the dots of a custom curve; double-click the line to add one, right-click a dot to remove it.
fn curve_editor(
    ui: &mut egui::Ui,
    points: &mut Vec<[f32; 2]>,
    live_pos: Option<f32>,
    pal: &Palette,
) {
    let size = egui::vec2(260.0, 260.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let area = rect.shrink(10.0);
    let to_screen = |p: [f32; 2]| {
        egui::pos2(
            area.left() + p[0] * area.width(),
            area.bottom() - p[1] * area.height(),
        )
    };
    let to_curve = |s: egui::Pos2| {
        [
            ((s.x - area.left()) / area.width()).clamp(0.0, 1.0),
            ((area.bottom() - s.y) / area.height()).clamp(0.0, 1.0),
        ]
    };
    *points = config::clean_points(points);
    let painter = ui.painter();
    painter.rect(
        rect,
        f32::from(pal.radius),
        pal.sunken,
        Stroke::new(1.0, pal.divider),
        egui::StrokeKind::Inside,
    );
    for i in 1..4 {
        let f = i as f32 / 4.0;
        painter.line_segment(
            [
                egui::pos2(area.left() + f * area.width(), area.top()),
                egui::pos2(area.left() + f * area.width(), area.bottom()),
            ],
            Stroke::new(1.0, pal.divider.gamma_multiply(0.6)),
        );
        painter.line_segment(
            [
                egui::pos2(area.left(), area.bottom() - f * area.height()),
                egui::pos2(area.right(), area.bottom() - f * area.height()),
            ],
            Stroke::new(1.0, pal.divider.gamma_multiply(0.6)),
        );
    }
    let id = resp.id.with("drag");
    let near = |pos: egui::Pos2, pts: &[[f32; 2]]| {
        pts.iter()
            .enumerate()
            .map(|(i, p)| (i, to_screen(*p).distance(pos)))
            .filter(|(_, d)| *d < 11.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    if let Some(pos) = resp.interact_pointer_pos() {
        if resp.drag_started() {
            let hit = near(pos, points);
            ui.data_mut(|d| d.insert_temp(id, hit));
        }
        let dragging: Option<usize> = ui.data(|d| d.get_temp::<Option<usize>>(id)).flatten();
        if resp.dragged()
            && let Some(i) = dragging
        {
            let n = points.len();
            let mut p = to_curve(pos);
            if i == 0 || i + 1 == n {
                p[0] = points[i][0];
            } else {
                p[0] = p[0].clamp(points[i - 1][0] + 0.01, points[i + 1][0] - 0.01);
            }
            // Keep the curve rising, so every volume has exactly one place on the fader.
            let lo = if i > 0 { points[i - 1][1] } else { 0.0 };
            let hi = if i + 1 < n { points[i + 1][1] } else { 1.0 };
            p[1] = p[1].clamp(lo, hi);
            points[i] = p;
        }
        if resp.double_clicked() && near(pos, points).is_none() {
            let x = to_curve(pos)[0];
            let y = Curve::Custom(points.clone()).apply(x);
            points.push([x, y]);
            *points = config::clean_points(points);
        }
        if resp.secondary_clicked()
            && let Some(i) = near(pos, points)
            && i > 0
            && i + 1 < points.len()
        {
            points.remove(i);
        }
    }
    let painter = ui.painter();
    draw_curve(
        painter,
        area,
        &Curve::Custom(points.clone()),
        Stroke::new(2.0, pal.accent),
    );
    if let Some(x) = live_pos {
        let y = Curve::Custom(points.clone()).apply(x);
        painter.circle_filled(to_screen([x, y]), 4.0, pal.good);
    }
    for (i, p) in points.iter().enumerate() {
        let hot = resp.hovered()
            && ui
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|h| to_screen(*p).distance(h) < 11.0);
        painter.circle(
            to_screen(*p),
            if hot { 6.5 } else { 5.0 },
            pal.raised,
            Stroke::new(
                2.0,
                if i == 0 || i + 1 == points.len() {
                    pal.muted
                } else {
                    pal.accent
                },
            ),
        );
    }
}

/// A slider for a 0 to 1 value shown as a percentage. Returns true when changed.
fn percent_slider(ui: &mut egui::Ui, label: &str, value: &mut f32) -> bool {
    let mut pct = *value * 100.0;
    ui.label(RichText::new(label).small());
    let changed = ui
        .add(
            egui::Slider::new(&mut pct, 0.0..=100.0)
                .suffix("%")
                .fixed_decimals(0),
        )
        .changed();
    if changed {
        *value = pct / 100.0;
    }
    changed
}

/// "volume" -> "Volume", for the start of a label.
fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// The settings of one fader: curve, range, pickup and feedback.
fn fader_tab(
    ui: &mut egui::Ui,
    c: &mut FaderConfig,
    learn: &mut Option<LearnSlot>,
    live: &Live,
    pal: &Palette,
    sound: bool,
) {
    let what = if sound { "volume" } else { "brightness" };
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(main_column(ui));
            group_box(ui, pal, "Curve", |ui| {
                ui.label(
                    RichText::new(format!("Choose how the {what} changes as you move the fader. Move it to try it under Live."))
                        .small()
                        .color(pal.muted),
                );
                ui.add_space(4.0);
                curve_cards(ui, &mut c.curve, pal);
                ui.label(RichText::new(c.curve.help()).small().color(pal.muted));
                if let Curve::Custom(points) = &mut c.curve {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        curve_editor(ui, points, live.position, pal);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Drag a dot to move it.").small().color(pal.muted));
                            ui.label(RichText::new("Double-click the line to add a dot.").small().color(pal.muted));
                            ui.label(RichText::new("Right-click a dot to remove it.").small().color(pal.muted));
                            if ui.button("Reset").clicked() {
                                *points = Curve::straight();
                            }
                        });
                    });
                }
            });
            ui.add_space(6.0);
            group_box(ui, pal, "Behaviour", |ui| {
                let reverse = if sound {
                    "Reverse the fader (pushing it up makes it quieter)"
                } else {
                    "Reverse the fader (pushing it up makes it darker)"
                };
                crate::widgets::toggle(ui, &mut c.invert, reverse);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(210.0);
                        percent_slider(ui, &format!("{} at the bottom of the fader", capital(what)), &mut c.floor);
                    });
                    ui.vertical(|ui| {
                        ui.set_width(210.0);
                        percent_slider(ui, &format!("{} at the top of the fader", capital(what)), &mut c.ceiling);
                    });
                });
                if c.ceiling < c.floor + 0.01 {
                    ui.label(RichText::new("The top is kept just above the bottom.").small().color(pal.warn));
                }
                ui.add_space(4.0);
                ui.label(RichText::new("Avoid volume jumps").small());
                egui::ComboBox::from_id_salt("fader_pickup").icon(crate::widgets::chevron)
                    .width(280.0)
                    .selected_text(match c.pickup {
                        Pickup::Default => "Same as the Mixer page",
                        Pickup::On => "On: the fader must reach the volume first",
                        Pickup::Off => "Off: the volume jumps to the fader",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.pickup, Pickup::Default, "Same as the Mixer page");
                        ui.selectable_value(&mut c.pickup, Pickup::On, "On: the fader must reach the volume first");
                        ui.selectable_value(&mut c.pickup, Pickup::Off, "Off: the volume jumps to the fader");
                    });
            });
        });
        ui.vertical(|ui| {
            ui.set_width(LIVE_W);
            group_box(ui, pal, "Live", |ui| {
                if let Some(n) = &live.name {
                    ui.label(RichText::new(n).strong());
                }
                if let Some(a) = &live.address {
                    ui.label(RichText::new(format!("Sends: {a}")).small().color(pal.muted));
                }
                ui.add_space(4.0);
                if let Some(v) = live.volume {
                    ui.label(RichText::new(format!("{:.0}%", v * 100.0)).size(26.0).strong());
                    ui.label(RichText::new(if live.assigned { what } else { "not assigned" }).small().color(pal.muted));
                }
                match live.hardware {
                    Some(h) => {
                        ui.label(RichText::new(format!("Fader gives {:.0}%", h * 100.0)).small());
                    }
                    None => {
                        ui.label(RichText::new("Move the fader to see its value.").small().color(pal.faint));
                    }
                }
                if let Some(m) = &live.last_midi {
                    ui.label(RichText::new(m).small().color(pal.faint));
                }
            });
        });
    });
    ui.add_space(6.0);
    group_box(ui, pal, "Lights, rings and meters", |ui| {
        ui.label(
            RichText::new("Choose what the controller's lights for this channel show.")
                .small()
                .color(pal.muted),
        );
        ui.add_space(4.0);
        feed_row(
            ui,
            "Volume lights (rings, LED bars)",
            &mut c.ring,
            pal,
            "Profile default",
        );
        if sound {
            feed_row(
                ui,
                "Level lights (meters)",
                &mut c.meter,
                pal,
                "Profile default",
            );
        }
    });
    ui.add_space(6.0);
    group_box(ui, pal, "More lights", |ui| {
        ui.label(
            RichText::new(
                "Send this channel to motor faders, rings, meters and lights on the controller.",
            )
            .small()
            .color(pal.muted),
        );
        ui.add_space(4.0);
        let mut own = c.feedback.is_some();
        if ui
            .checkbox(
                &mut own,
                "Show the fader's position somewhere else on the controller",
            )
            .on_hover_text("Replaces the profile's motor fader or ring output for this channel")
            .changed()
        {
            c.feedback = own.then_some(MidiAddress {
                kind: MidiKind::PitchBend,
                channel: 0,
                number: 0,
            });
            if !own && *learn == Some(LearnSlot::FaderFeedback) {
                *learn = None;
            }
        }
        if let Some(a) = c.feedback.as_mut() {
            address_row(
                ui,
                "feedback".to_string(),
                a,
                &[MidiKind::Note, MidiKind::ControlChange, MidiKind::PitchBend],
                LearnSlot::FaderFeedback,
                learn,
                pal,
            );
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Extra lights").small());
        let mut remove = None;
        for (i, o) in c.outputs.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                crate::widgets::toggle(ui, &mut o.enabled, "");
                egui::ComboBox::from_id_salt(("out_mode", i))
                    .icon(crate::widgets::chevron)
                    .width(130.0)
                    .selected_text(o.mode.label())
                    .show_ui(ui, |ui| {
                        for m in OutputMode::ALL {
                            ui.selectable_value(&mut o.mode, m, m.label());
                        }
                    });
                crate::widgets::toggle(ui, &mut o.invert, "Reverse")
                    .on_hover_text("Full when the level is low, dark when it is high");
                if ui.button("Remove").clicked() {
                    remove = Some(i);
                }
            });
            address_row(
                ui,
                format!("out{i}"),
                &mut o.address,
                &[MidiKind::Note, MidiKind::ControlChange, MidiKind::PitchBend],
                LearnSlot::FaderOutput(i),
                learn,
                pal,
            );
            ui.horizontal(|ui| {
                ui.label(RichText::new("Value when off").small().color(pal.muted));
                range_edit(ui, &mut o.low, o.address);
                ui.label(RichText::new("Value when full").small().color(pal.muted));
                range_edit(ui, &mut o.high, o.address);
            });
            ui.add_space(4.0);
        }
        if let Some(i) = remove {
            c.outputs.remove(i);
            *learn = None;
        }
        if c.outputs.len() < 8 && ui.button("+ Add a light").clicked() {
            c.outputs.push(FaderOutput::default());
        }
    });
}

/// One row: what a set of the profile's lights shows, and whether it is inverted.
/// One "what does this light show" row. `unset` names the first choice, the one that leaves it
/// to the level above.
pub(super) fn feed_row(
    ui: &mut egui::Ui,
    label: &str,
    f: &mut FeedConfig,
    pal: &Palette,
    unset: &str,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(pal.text));
    });
    let name = |m: Feed| {
        if m == Feed::Default {
            unset.to_string()
        } else {
            m.label().to_string()
        }
    };
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(("feed", label))
            .icon(crate::widgets::chevron)
            .width(280.0)
            .selected_text(name(f.feed))
            .show_ui(ui, |ui| {
                for m in Feed::ALL {
                    ui.selectable_value(&mut f.feed, m, name(m));
                }
            });
        crate::widgets::toggle(ui, &mut f.invert, "Reverse")
            .on_hover_text("Full when the level is low, dark when it is high");
    });
    ui.add_space(4.0);
}

/// An optional value to send ("auto" means the whole range of the address).
fn range_edit(ui: &mut egui::Ui, v: &mut Option<u16>, address: MidiAddress) {
    let max: u16 = if address.kind == MidiKind::PitchBend {
        16383
    } else {
        127
    };
    let mut auto = v.is_none();
    if crate::widgets::toggle(ui, &mut auto, "auto").changed() {
        *v = if auto { None } else { Some(0) };
    }
    if let Some(x) = v.as_mut() {
        ui.add(egui::DragValue::new(x).range(0..=max));
    }
}
