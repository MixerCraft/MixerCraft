//! The Buttons page, where spare controller buttons are given actions.

use super::*;

impl MixerCraft {
    /// A device as a choice in a list of device ids ("" = a placeholder entry).
    pub(super) fn device_choice(&self, id: &str) -> Entry<String> {
        match self.devices.iter().find(|d| d.id == id) {
            Some(d) => Entry {
                key: d.id.clone(),
                label: d.name.clone(),
                sub: if d.is_default {
                    "Default".into()
                } else {
                    String::new()
                },
                kind: if d.flow == Flow::Input {
                    IconKind::Input
                } else {
                    IconKind::Output
                },
                exe_path: None,
                available: true,
                extra: Vec::new(),
            },
            None => Entry {
                key: id.to_string(),
                label: if id.is_empty() {
                    "Device".into()
                } else {
                    "Device (not connected)".into()
                },
                sub: String::new(),
                kind: IconKind::Cycle,
                exe_path: None,
                available: id.is_empty(),
                extra: Vec::new(),
            },
        }
    }

    /// How an action is shown in the picker.
    pub(super) fn action_entry(&self, action: &Action) -> Entry<String> {
        let key = action.encode();
        let e = |label: String, sub: String, kind, exe_path, available| Entry {
            key: key.clone(),
            label,
            sub,
            kind,
            exe_path,
            available,
            extra: Vec::new(),
        };
        match action {
            Action::None => e("No action".into(), String::new(), IconKind::App, None, true),
            Action::Media(k) => e(k.label().into(), String::new(), IconKind::Media, None, true),
            Action::SetDefaultDevice(id) => match self.devices.iter().find(|d| d.id == *id) {
                Some(d) => e(
                    format!(
                        "Set default {}: {}",
                        if d.flow == Flow::Input {
                            "input"
                        } else {
                            "output"
                        },
                        d.name
                    ),
                    if d.is_default {
                        "Default now".into()
                    } else {
                        String::new()
                    },
                    if d.flow == Flow::Input {
                        IconKind::Input
                    } else {
                        IconKind::Output
                    },
                    None,
                    true,
                ),
                None => e(
                    "Set default device".into(),
                    "not connected".into(),
                    IconKind::Output,
                    None,
                    false,
                ),
            },
            Action::CycleOutput(ids) | Action::CycleInput(ids) => {
                let what = if matches!(action, Action::CycleOutput(_)) {
                    "output"
                } else {
                    "input"
                };
                e(
                    format!("Cycle default {what} device"),
                    if ids.is_empty() {
                        "choose devices".into()
                    } else {
                        format!("{} chosen", ids.len())
                    },
                    IconKind::Cycle,
                    None,
                    true,
                )
            }
            Action::RunFile { path, .. } if path.trim().is_empty() => e(
                "Run a file or program…".into(),
                String::new(),
                IconKind::Run,
                None,
                true,
            ),
            Action::RunFile { path, .. } => {
                let p = Path::new(path);
                let name = p
                    .file_stem()
                    .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
                e(
                    format!("Run: {name}"),
                    p.file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                    IconKind::Run,
                    Some(path.clone()),
                    p.exists(),
                )
            }
            Action::Keys(text) if text.trim().is_empty() => e(
                "Send a key combination…".into(),
                String::new(),
                IconKind::Keys,
                None,
                true,
            ),
            Action::Keys(text) => e(
                format!("Keys: {text}"),
                String::new(),
                IconKind::Keys,
                None,
                KeyCombo::parse(text).is_ok(),
            ),
            Action::Sound(s) if s.path.trim().is_empty() => e(
                "Play a sound…".into(),
                "soundboard".into(),
                IconKind::Sound,
                None,
                true,
            ),
            Action::Sound(s) => {
                let name = Path::new(&s.path)
                    .file_name()
                    .map_or_else(|| s.path.clone(), |n| n.to_string_lossy().into_owned());
                e(
                    format!("Play: {name}"),
                    "soundboard".into(),
                    IconKind::Sound,
                    None,
                    Path::new(&s.path).exists(),
                )
            }
            Action::Record(r) => e(
                format!("Record: {}", r.name),
                "to the Sounds folder".into(),
                IconKind::Record,
                None,
                true,
            ),
            Action::StopSounds => e(
                "Stop all sounds".into(),
                "soundboard".into(),
                IconKind::Sound,
                None,
                true,
            ),
            Action::Plugin {
                plugin_id,
                button_id,
                ..
            } => match self
                .plugins
                .iter()
                .find(|p| p.id() == plugin_id)
                .and_then(|p| p.button_types.get(button_id).map(|b| (p, b)))
            {
                Some((p, b)) => e(
                    b.name.clone(),
                    p.installed.manifest.name.clone(),
                    IconKind::App,
                    None,
                    true,
                ),
                None => e(
                    button_id.clone(),
                    plugin_id.clone(),
                    IconKind::App,
                    None,
                    false,
                ),
            },
        }
    }

    /// Which kind of thing an action does. A button can hold only one action of each kind (one input
    /// device, one output device, one media key...), so choosing a second of a kind is not offered.
    pub(super) fn action_slot(&self, action: &Action) -> Option<String> {
        Some(match action {
            Action::None => return None,
            Action::Media(_) => "media".into(),
            Action::SetDefaultDevice(id) => match self.devices.iter().find(|d| d.id == *id) {
                Some(d) if d.flow == Flow::Input => "input".into(),
                _ => "output".into(),
            },
            Action::CycleOutput(_) => "output".into(),
            Action::CycleInput(_) => "input".into(),
            Action::RunFile { .. } => "run".into(),
            Action::Keys(_) => "keys".into(),
            // Several sounds and recordings on one button are fine.
            Action::Sound(_) | Action::Record(_) => return None,
            Action::StopSounds => "stopsounds".into(),
            Action::Plugin { plugin_id, .. } => format!("plugin:{plugin_id}"),
        })
    }

    /// The kinds already used by a button's other rows.
    pub(super) fn taken_slots(&self, actions: &[Action], except_row: usize) -> Vec<String> {
        actions
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != except_row)
            .filter_map(|(_, a)| self.action_slot(a))
            .collect()
    }

    /// The actions a button row can choose from, without the kinds in `taken`.
    pub(super) fn action_sections(&self, taken: &[String]) -> Vec<Section<String>> {
        let entry = |a: Action| self.action_entry(&a);
        let free = |a: &Action| self.action_slot(a).is_none_or(|s| !taken.contains(&s));
        let list = |actions: Vec<Action>| -> Vec<Entry<String>> {
            actions
                .iter()
                .filter(|a| free(a))
                .map(|a| entry(a.clone()))
                .collect()
        };
        let mut sections = vec![Section {
            title: "Media and system".into(),
            places: None,
            entries: list(MediaKey::ALL.iter().map(|k| Action::Media(*k)).collect()),
        }];
        // Output and input devices are kept apart, as in the mixer's list.
        let mut outputs: Vec<Action> = self
            .devices
            .iter()
            .filter(|d| d.flow == Flow::Output)
            .map(|d| Action::SetDefaultDevice(d.id.clone()))
            .collect();
        outputs.push(Action::CycleOutput(Vec::new()));
        let mut inputs: Vec<Action> = self
            .devices
            .iter()
            .filter(|d| d.flow == Flow::Input)
            .map(|d| Action::SetDefaultDevice(d.id.clone()))
            .collect();
        inputs.push(Action::CycleInput(Vec::new()));
        sections.push(Section {
            title: "Output devices".into(),
            places: None,
            entries: list(outputs),
        });
        sections.push(Section {
            title: "Input devices".into(),
            places: None,
            entries: list(inputs),
        });
        sections.push(Section {
            title: "Soundboard".into(),
            places: None,
            entries: list(vec![
                Action::Sound(SoundSettings::default()),
                Action::Record(RecordSettings::default()),
                Action::StopSounds,
            ]),
        });
        sections.push(Section {
            title: "Other".into(),
            places: None,
            entries: list(vec![
                Action::RunFile {
                    path: String::new(),
                    args: String::new(),
                },
                Action::Keys(String::new()),
            ]),
        });
        for p in &self.plugins {
            let mut types: Vec<_> = p.button_types.iter().collect();
            types.sort_by_key(|(_, b)| b.order);
            let action = |id: &str| Action::Plugin {
                plugin_id: p.id().into(),
                button_id: id.into(),
                amount: None,
            };
            types.retain(|(id, _)| free(&action(id)));
            if !types.is_empty() {
                let entries = types.iter().map(|(id, _)| entry(action(id))).collect();
                let places = p.places(types.iter().map(|(id, b)| (id.as_str(), b.name.as_str())));
                sections.push(Section {
                    title: p.installed.manifest.name.clone(),
                    entries,
                    places: Some(places),
                });
            }
        }
        sections.retain(|s| !s.entries.is_empty());
        sections
    }

    /// A record action's settings: what it listens to, and how it starts and stops.
    pub(super) fn record_row(
        &mut self,
        ui: &mut egui::Ui,
        key: &str,
        current: &RecordSettings,
        how: &str,
    ) {
        let pal = self.style.palette.clone();
        let mut r = current.clone();
        let devices = |flow: Flow| -> Vec<String> {
            self.devices
                .iter()
                .filter(|d| d.flow == flow)
                .map(|d| d.name.clone())
                .collect()
        };
        let (inputs, outputs) = (devices(Flow::Input), devices(Flow::Output));
        let apps: Vec<(String, String)> = self
            .sessions
            .iter()
            .map(|s| (s.id.clone(), s.name.clone()))
            .collect();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Save as").color(pal.muted));
            ui.add(
                egui::TextEdit::singleline(&mut r.name)
                    .hint_text("file name")
                    .desired_width(130.0),
            )
            .on_hover_text("Sounds\\Recordings\\<name>.wav. Recording again records over it.");
            ui.label(RichText::new("from").color(pal.muted));
            egui::ComboBox::from_id_salt(("rec_from", key))
                .icon(crate::widgets::chevron)
                .selected_text(r.source.label())
                .width(170.0)
                .show_ui(ui, |ui| {
                    for f in RecordFrom::ALL {
                        if ui.selectable_value(&mut r.source, f, f.label()).clicked() {
                            r.device.clear();
                        }
                    }
                });
            if r.source == RecordFrom::App {
                let name = apps
                    .iter()
                    .find(|a| a.0 == r.app)
                    .map_or(r.app.clone(), |a| a.1.clone());
                egui::ComboBox::from_id_salt(("rec_app", key))
                    .icon(crate::widgets::chevron)
                    .selected_text(if r.app.is_empty() {
                        "Choose an app".to_string()
                    } else {
                        name
                    })
                    .width(190.0)
                    .truncate()
                    .show_ui(ui, |ui| {
                        if apps.is_empty() {
                            ui.label("Apps appear here once they play sound");
                        }
                        for (id, name) in &apps {
                            ui.selectable_value(&mut r.app, id.clone(), name);
                        }
                    });
            } else {
                let (list, default) = if r.source == RecordFrom::Mic {
                    (&inputs, "Default microphone")
                } else {
                    (&outputs, "Default speakers")
                };
                egui::ComboBox::from_id_salt(("rec_dev", key))
                    .icon(crate::widgets::chevron)
                    .selected_text(if r.device.is_empty() {
                        default.to_string()
                    } else {
                        r.device.clone()
                    })
                    .width(230.0)
                    .truncate()
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut r.device, String::new(), default);
                        for n in list {
                            ui.selectable_value(&mut r.device, n.clone(), n);
                        }
                    });
            }
        });
        crate::widgets::info(ui, &self.style.palette, how);
        if r != *current {
            self.set_button_action(key, &Action::Record(r));
        }
    }

    /// Draw the Buttons page.
    pub(super) fn buttons_page(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        ui.heading("Buttons");
        ui.label(RichText::new("Buttons this profile doesn't use for mute, assign or run. Give each an action; its light comes on while it has one.").color(pal.muted));
        ui.label(
            RichText::new("Add gestures (press twice, three times, hold...) to make one button do different things, including playing sounds and recording.")
                .small()
                .color(pal.muted),
        );
        let (mut hold, mut gap) = {
            let g = &self.store.get().general;
            (g.hold_ms, g.press_gap_ms)
        };
        ui.horizontal(|ui| {
            ui.label("A hold counts after");
            ui.add(
                egui::DragValue::new(&mut hold)
                    .range(100..=3000)
                    .suffix(" ms"),
            );
            ui.label("  Presses count together when within");
            ui.add(
                egui::DragValue::new(&mut gap)
                    .range(80..=1500)
                    .suffix(" ms"),
            );
        });
        if (hold, gap) != {
            let g = &self.store.get().general;
            (g.hold_ms, g.press_gap_ms)
        } {
            self.store.update(|p| {
                p.general.hold_ms = hold;
                p.general.press_gap_ms = gap;
            });
        }
        ui.separator();
        let profile = self.engine.profile();
        let pid = profile.id.clone();
        let buttons: Vec<(String, String, usize)> = profile
            .generic_buttons()
            .into_iter()
            .map(|i| {
                (
                    format!("{pid}|{}", profile.controls[i].id),
                    profile.controls[i].name.clone(),
                    i,
                )
            })
            .collect();
        if buttons.is_empty() {
            ui.label("This profile has no spare buttons.");
            return;
        }
        let none = self.action_entry(&Action::None);
        let mut test: Option<Action> = None;
        let mut open_cfg: Option<usize> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (button, name, ci) in &buttons {
                // The plain press, or one of the gestures added to this button.
                let gestures = self.button_gestures(button);
                let selected = self
                    .button_gesture
                    .get(button)
                    .copied()
                    .flatten()
                    .filter(|g| gestures.contains(g));
                let tkey = match selected {
                    Some(g) => format!("{button}{}", g.suffix()),
                    None => button.clone(),
                };
                let bkey = &tkey;
                let has_actions = |app: &Self, key: &str| {
                    app.button_actions(key).iter().any(|a| *a != Action::None)
                };
                let plain_has = has_actions(self, button);
                let gesture_has: Vec<bool> = gestures
                    .iter()
                    .map(|g| has_actions(self, &format!("{button}{}", g.suffix())))
                    .collect();
                let mut pick: Option<Option<Gesture>> = None;
                let mut add_gesture: Option<Gesture> = None;
                let mut drop_gesture: Option<Gesture> = None;
                let actions = self.button_actions(bkey);
                let rows = actions.len().max(1);
                let mut remove: Option<usize> = None;
                let mut add = false;
                egui::Frame::new()
                    .fill(pal.raised)
                    .stroke(Stroke::new(1.0, pal.divider))
                    .corner_radius(egui::CornerRadius::same(14))
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.add_sized([104.0, 28.0], egui::Label::new(name).truncate());
                    if crate::channel::cog_button(
                        ui,
                        egui::vec2(24.0, 26.0),
                        "Settings for this button: when it acts and when its light is on",
                        &pal,
                    ) {
                        open_cfg = Some(*ci);
                    }
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            let dot = |on: bool| if on { " •" } else { "" };
                            if crate::widgets::pill(
                                ui,
                                selected.is_none(),
                                &format!(
                                    "{}{}",
                                    if gestures.is_empty() { "Press" } else { "Press once" },
                                    dot(plain_has)
                                ),
                            )
                            .on_hover_text("On its own it acts the moment you press. With other gestures added, it waits to see that you pressed only once.")
                            .clicked()
                            {
                                pick = Some(None);
                            }
                            for (g, has) in gestures.iter().zip(&gesture_has) {
                                let text = format!("{}{}", g.label(), dot(*has));
                                if crate::widgets::pill(ui, selected == Some(*g), &text).clicked() {
                                    pick = Some(Some(*g));
                                }
                            }
                            ui.menu_button("+ Add gesture", |ui| {
                                for (presses, hold) in
                                    [(2, false), (3, false), (4, false), (1, true), (2, true), (3, true)]
                                {
                                    let g = Gesture::new(presses, hold);
                                    if !gestures.contains(&g) && ui.button(g.label()).clicked() {
                                        add_gesture = Some(g);
                                        ui.close();
                                    }
                                }
                            });
                        });
                        for row in 0..rows {
                            let action = actions.get(row).cloned().unwrap_or(Action::None);
                            let key_text = format!("{bkey}#{row}");
                            let key = &key_text;
                            let current = self.action_entry(&action);
                            let sections = self.action_sections(&self.taken_slots(&actions, row));
                            ui.horizontal(|ui| {
                        // Where there is an X beside the field, it needs no second one inside.
                        let pick_fn = if rows > 1 || selected.is_some() {
                            picker::picker_no_clear
                        } else {
                            picker::picker
                        };
                        if let Some(chosen) = pick_fn(
                            ui,
                            ("action", key.as_str()),
                            340.0,
                            PickerStyle::Field,
                            &current,
                            &none,
                            &sections,
                            &pal,
                            &mut self.icons,
                        ) {
                            let new = Action::parse(&chosen);
                            // A cycle action needs its devices: show the list straight away.
                            if matches!(new, Action::CycleOutput(_) | Action::CycleInput(_))
                                && std::mem::discriminant(&new) != std::mem::discriminant(&action)
                            {
                                self.open_cycle = Some(key.clone());
                            }
                            self.set_button_action(key, &new);
                        }
                                // The X at the end of the line: takes this action off, or the
                                // whole gesture when it is the only one.
                                let hint = if rows > 1 {
                                    Some("Remove this action")
                                } else if selected.is_some() {
                                    Some("Remove this gesture")
                                } else {
                                    None
                                };
                                if let Some(hint) = hint
                                    && crate::widgets::close_button(ui, &pal, hint)
                                {
                                    if rows > 1 {
                                        remove = Some(row);
                                    } else {
                                        drop_gesture = selected;
                                    }
                                }
                        ui.horizontal(|ui| {
                            match &action {
                                Action::Plugin {
                                    plugin_id,
                                    button_id,
                                    amount,
                                } => {
                                    let spec = self
                                        .plugins
                                        .iter()
                                        .find(|p| p.id() == plugin_id)
                                        .and_then(|p| p.button_types.get(button_id))
                                        .and_then(|b| b.amount.clone());
                                    if let Some(spec) = spec {
                                        let mut n = amount.unwrap_or(spec.default);
                                        ui.label(&spec.label);
                                        let field = egui::DragValue::new(&mut n)
                                            .range(spec.min..=spec.max)
                                            .suffix(&spec.suffix);
                                        if ui
                                            .add(field)
                                            .on_hover_text("Click to type a number, or drag")
                                            .changed()
                                        {
                                            self.set_button_action(
                                                key,
                                                &Action::Plugin {
                                                    plugin_id: plugin_id.clone(),
                                                    button_id: button_id.clone(),
                                                    amount: Some(n),
                                                },
                                            );
                                        }
                                    }
                                }
                                Action::RunFile { path, args } => {
                                    let (mut p, mut a) = (path.clone(), args.clone());
                                    let changed = ui
                                        .add(
                                            egui::TextEdit::singleline(&mut p)
                                                .hint_text("path to a file or program")
                                                .desired_width(260.0),
                                        )
                                        .changed()
                                        | ui.add(
                                            egui::TextEdit::singleline(&mut a)
                                                .hint_text("arguments (optional)")
                                                .desired_width(140.0),
                                        )
                                        .changed();
                                    if changed {
                                        self.set_button_action(
                                            key,
                                            &Action::RunFile { path: p, args: a },
                                        );
                                    }
                                    if ui.button("Browse…").clicked() && self.dialog.is_none() {
                                        self.dialog = Some(dialogs::open_file(
                                            Purpose::PickRunFile(key.clone()),
                                            "Any file",
                                            &[],
                                        ));
                                    }
                                }
                                Action::CycleOutput(ids) | Action::CycleInput(ids) => {
                                    let flow = if matches!(action, Action::CycleOutput(_)) {
                                        Flow::Output
                                    } else {
                                        Flow::Input
                                    };
                                    let entries: Vec<Entry<String>> = self
                                        .devices
                                        .iter()
                                        .filter(|d| d.flow == flow)
                                        .map(|d| self.device_choice(&d.id))
                                        .collect();
                                    let mut shown: Vec<Entry<String>> = ids
                                        .iter()
                                        .filter(|i| !entries.iter().any(|e| e.key == **i))
                                        .map(|i| self.device_choice(i))
                                        .collect();
                                    let face = match ids.len() {
                                        0 => Entry {
                                            label: "Choose the devices…".into(),
                                            ..self.device_choice("")
                                        },
                                        1 => self.device_choice(&ids[0]),
                                        n => Entry {
                                            label: format!("{n} devices"),
                                            ..self.device_choice(&ids[0])
                                        },
                                    };
                                    let none_e = Entry {
                                        label: "Every device".into(),
                                        ..self.device_choice("")
                                    };
                                    // Just chosen from the action list: open the device list at once.
                                    let open_now = self.open_cycle.as_deref() == Some(key.as_str());
                                    if open_now {
                                        self.open_cycle = None;
                                    }
                                    let mut all = entries;
                                    all.append(&mut shown);
                                    let secs = vec![Section {
                                        title: if flow == Flow::Output {
                                            "Output devices to cycle through".into()
                                        } else {
                                            "Input devices to cycle through".into()
                                        },
                                        places: None,
                                        entries: all,
                                    }];
                                    if let Some(list) = picker::picker_multi(
                                        ui,
                                        ("cycle", key.as_str()),
                                        300.0,
                                        PickerStyle::Field,
                                        &face,
                                        &none_e,
                                        ids,
                                        &secs,
                                        &pal,
                                        &mut self.icons,
                                        true,
                                        open_now,
                                    ) {
                                        self.set_button_action(
                                            key,
                                            &if flow == Flow::Output {
                                                Action::CycleOutput(list)
                                            } else {
                                                Action::CycleInput(list)
                                            },
                                        );
                                    }
                                    ui.label(
                                        RichText::new(if ids.is_empty() {
                                            "Tick the devices to switch between (none ticked = every device)"
                                        } else {
                                            "Each press switches to the next ticked device"
                                        })
                                            .small()
                                            .color(pal.muted),
                                    );
                                }
                                Action::Keys(text) => {
                                    let recording =
                                        self.recording_keys.as_deref() == Some(key.as_str());
                                    let mut t = text.clone();
                                    if ui
                                        .add_enabled(
                                            !recording,
                                            egui::TextEdit::singleline(&mut t)
                                                .hint_text("e.g. ctrl+shift+m")
                                                .desired_width(200.0),
                                        )
                                        .changed()
                                    {
                                        self.set_button_action(key, &Action::Keys(t));
                                    }
                                    if ui
                                        .button(if recording { "Stop" } else { "Record" })
                                        .on_hover_text(if recording {
                                            "Stop recording"
                                        } else {
                                            "Press any keys; it keeps listening until you click Stop"
                                        })
                                        .clicked()
                                    {
                                        self.recording_keys =
                                            if recording { None } else { Some(key.clone()) };
                                    }
                                    if recording {
                                        let held = self.recording_preview();
                                        ui.label(
                                            RichText::new(if held.is_empty() {
                                                "Recording… press the keys, then click Stop"
                                                    .to_string()
                                            } else {
                                                format!("Recording: {held}")
                                            })
                                            .color(pal.accent),
                                        );
                                    }
                                    if !text.is_empty()
                                        && !recording
                                        && let Err(e) = KeyCombo::parse(text)
                                    {
                                        ui.label(RichText::new(e).small().color(pal.warn));
                                    }
                                }
                                Action::Sound(s)
                                    if ui
                                        .button(if s.path.is_empty() {
                                            "Choose sound…"
                                        } else {
                                            "Edit sound…"
                                        })
                                        .clicked() =>
                                {
                                    self.open_sound_editor(key.clone(), s.clone());
                                }
                                _ => {}
                            }
                            if action.is_ready()
                                && !matches!(action, Action::Record(_))
                                && ui
                                    .button("Test")
                                    .on_hover_text("Do this action now")
                                    .clicked()
                            {
                                test = Some(action.clone());
                            }
                        });
                            });
                            if let Action::Record(r) = &action {
                                let how = record_help(selected, !gestures.is_empty());
                                self.record_row(ui, &format!("{bkey}#{row}"), r, &how);
                            }
                        }
                        if actions.len() < mixercraft_core::action::MAX_ACTIONS
                            && ui
                                .button("+ Add another action")
                                .on_hover_text("Pressing the button does all of its actions, top to bottom")
                                .clicked()
                        {
                            add = true;
                        }
                    });
                });
                    });
                if let Some(p) = pick {
                    self.button_gesture.insert(button.clone(), p);
                }
                if let Some(g) = add_gesture {
                    self.add_button_gesture(button, g);
                    self.button_gesture.insert(button.clone(), Some(g));
                }
                if drop_gesture.is_some() || remove.is_some() {
                    // Rows move up, so nothing on this button may be left recording.
                    let running: Vec<String> = self
                        .rec_active
                        .iter()
                        .filter(|k| {
                            k.strip_prefix(bkey.as_str())
                                .is_some_and(|rest| rest.starts_with('#'))
                        })
                        .cloned()
                        .collect();
                    for k in running {
                        self.stop_recording(&k);
                    }
                }
                if let Some(g) = drop_gesture {
                    self.remove_button_gesture(button, g);
                    self.button_gesture.insert(button.clone(), None);
                }
                if let Some(row) = remove {
                    let mut list = actions.clone();
                    list.remove(row);
                    self.set_button_actions(bkey, &list);
                }
                if add {
                    let mut list = actions.clone();
                    if list.is_empty() {
                        list.push(Action::None);
                    }
                    list.push(Action::None);
                    self.set_button_actions(bkey, &list);
                }
                ui.add_space(4.0);
            }
        });
        if let Some(a) = test {
            self.perform(&a);
        }
        if let Some(ci) = open_cfg {
            self.open_button_config(ci);
        }
    }
}
