//! The choices a button step can be, how each one is shown, and the settings of a record step.
//! The page itself is in `button_editor`.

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
                        "Switch {} to: {}",
                        if d.flow == Flow::Input {
                            "microphone"
                        } else {
                            "speakers"
                        },
                        d.name
                    ),
                    if d.is_default {
                        "In use now".into()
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
                    "Switch speakers or microphone".into(),
                    "not connected".into(),
                    IconKind::Output,
                    None,
                    false,
                ),
            },
            Action::CycleOutput(ids) | Action::CycleInput(ids) => {
                let what = if matches!(action, Action::CycleOutput(_)) {
                    "speakers"
                } else {
                    "microphones"
                };
                e(
                    format!("Take turns between {what}"),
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
            Action::Mute { target, how } if target.is_empty() => e(
                format!("{}…", how.label()),
                String::new(),
                IconKind::Master,
                None,
                true,
            ),
            Action::Mute { target, how } => {
                let t = self.entry_for(&decode(target));
                // A monitor has no mute: the step dims it.
                let verb = match (target.starts_with("monitor:"), how) {
                    (false, how) => how.label(),
                    (true, how) => dim_label(*how),
                };
                e(
                    format!("{verb}: {}", t.label),
                    String::new(),
                    t.kind,
                    t.exe_path,
                    t.available,
                )
            }
            Action::SetLevel { target, percent } => {
                let t = self.entry_for(&decode(target));
                let what = if target.starts_with("monitor:") {
                    "brightness"
                } else {
                    "volume"
                };
                e(
                    format!("Set {what} to {percent}%: {}", t.label),
                    String::new(),
                    t.kind,
                    t.exe_path,
                    t.available,
                )
            }
            Action::SwitchProfile(name) => e(
                format!("Switch to profile: {name}"),
                String::new(),
                IconKind::Cycle,
                None,
                self.profiles.iter().any(|p| p.name == *name),
            ),
            Action::Solo { target } if target.is_empty() => {
                e("Solo…".into(), String::new(), IconKind::Master, None, true)
            }
            Action::Solo { target } => {
                let t = self.entry_for(&decode(target));
                e(
                    format!("Solo: {}", t.label),
                    String::new(),
                    t.kind,
                    t.exe_path,
                    t.available,
                )
            }
            Action::ShowWindow(exe) => {
                let program = self.windows.iter().find(|p| p.exe == *exe);
                e(
                    format!("Switch to window: {}", exe.trim_end_matches(".exe")),
                    program.map_or_else(String::new, |p| p.title.clone()),
                    IconKind::Window,
                    program.and_then(|p| p.path.clone()),
                    true,
                )
            }
            Action::Wait(ms) => e(
                format!("Wait {} s", *ms as f32 / 1000.0),
                String::new(),
                IconKind::Clock,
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
            // A button may mute or set several different things, and pause between steps.
            Action::Mute { .. }
            | Action::SetLevel { .. }
            | Action::ShowWindow(_)
            | Action::Wait(_) => return None,
            Action::Solo { .. } => "solo".into(),
            Action::SwitchProfile(_) => "profile".into(),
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
            title: "Switch speakers".into(),
            places: None,
            entries: list(outputs),
        });
        sections.push(Section {
            title: "Switch microphone".into(),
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
        // Muting and setting a level work on anything a mixer channel can control. They come first
        // in the list because they are the most used.
        let targets = self.picker_sections();
        let on_targets = |title: &str, make: &dyn Fn(String) -> Action| {
            let mut entries = Vec::new();
            let mut places = Vec::new();
            for section in &targets {
                for target in &section.entries {
                    entries.push(entry(make(encode(&target.key))));
                    places.push(picker::Place {
                        path: vec![section.title.clone()],
                        label: target.label.clone(),
                    });
                }
            }
            Section {
                title: title.into(),
                entries,
                places: Some(places),
            }
        };
        let mut mute = on_targets("Mute", &|target| Action::Mute {
            target,
            how: MuteHow::Toggle,
        });
        // Monitors aren't muted, so they are listed apart, as dimming.
        let mut dim = on_targets("Dim screen", &|target| Action::Mute {
            target,
            how: MuteHow::Toggle,
        });
        keep_entries(&mut mute, |key| !key.contains("monitor:"));
        keep_entries(&mut dim, |key| key.contains("monitor:"));
        let level = on_targets("Set volume", &|target| Action::SetLevel {
            target,
            percent: 50,
        });
        // Solo mutes "the others", which means nothing for the master volume.
        let mut solo = on_targets("Solo", &|target| Action::Solo { target });
        keep_entries(&mut solo, |key| {
            free(&Action::parse(key)) && !key.ends_with(":master")
        });
        let mut first = vec![mute, level, solo];
        if !dim.entries.is_empty() {
            first.insert(1, dim);
        }
        sections.splice(0..0, first);
        sections.push(Section {
            title: "Switch to window".into(),
            places: None,
            entries: list(
                self.windows
                    .iter()
                    .map(|p| Action::ShowWindow(p.exe.clone()))
                    .collect(),
            ),
        });
        let current = self.engine.profile().name.as_str();
        sections.push(Section {
            title: "Profiles".into(),
            places: None,
            entries: list(
                self.profiles
                    .iter()
                    .filter(|p| p.name != current)
                    .map(|p| Action::SwitchProfile(p.name.clone()))
                    .collect(),
            ),
        });
        sections.push(Section {
            title: "Wait".into(),
            places: None,
            entries: list([500, 1000, 2000, 5000].map(Action::Wait).to_vec()),
        });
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
}

/// What a mute step is called when it acts on a monitor.
pub(super) fn dim_label(how: MuteHow) -> &'static str {
    match how {
        MuteHow::Toggle => "Dim / restore",
        MuteHow::Mute => "Dim",
        MuteHow::Unmute => "Restore",
    }
}

/// Keep only the entries of a section whose key passes `wanted`, with their places.
fn keep_entries(section: &mut Section<String>, wanted: impl Fn(&str) -> bool) {
    let keep: Vec<bool> = section.entries.iter().map(|e| wanted(&e.key)).collect();
    let mut flags = keep.iter();
    section.entries.retain(|_| flags.next() == Some(&true));
    if let Some(places) = &mut section.places {
        let mut flags = keep.iter();
        places.retain(|_| flags.next() == Some(&true));
    }
}
