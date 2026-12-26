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
                let verb = self.mute_label(&decode(target), *how);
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
                let what = match self.level_name(&decode(target)) {
                    "Brightness" => "brightness",
                    "Level" => "level",
                    _ => "volume",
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
                let leaf = decode(target);
                let t = self.entry_for(&leaf);
                let name = match self.plugin_style(&leaf).map(|s| s.button) {
                    Some(StripButton::Power) => light_name(&t.label),
                    _ => &t.label,
                };
                e(
                    format!("Solo: {name}"),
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

    /// The strip a plugin gives the channel `target`, when it is a plugin's.
    fn plugin_style(&self, target: &Target) -> Option<StripStyle> {
        let Target::Plugin {
            plugin_id,
            assignment_id,
        } = target
        else {
            return None;
        };
        let plugin = self.plugins.iter().find(|p| p.id() == plugin_id)?;
        Some(plugin.strip_style(assignment_id))
    }

    /// What a mute step is called for what it acts on: monitors are dimmed, and things such as
    /// lights are turned on and off.
    pub(super) fn mute_label(&self, target: &Target, how: MuteHow) -> &'static str {
        match (target, self.plugin_style(target).map(|s| s.button)) {
            (Target::Monitor(_), _) | (_, Some(StripButton::Screen)) => dim_label(how),
            (_, Some(StripButton::Power)) => match how {
                MuteHow::Toggle => "Turn on or off",
                MuteHow::Mute => "Turn off",
                MuteHow::Unmute => "Turn on",
            },
            _ => how.label(),
        }
    }

    /// What the number of a "set" step is for what it acts on.
    pub(super) fn level_name(&self, target: &Target) -> &'static str {
        match (target, self.plugin_style(target).map(|s| s.button)) {
            (Target::Monitor(_), _) => "Brightness",
            (_, Some(StripButton::Power | StripButton::Screen)) => "Level",
            _ => "Volume",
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
            | Action::Wait(_)
            // A plugin's actions are for different things (lights, scenes...), so any number.
            | Action::Plugin { .. } => return None,
            Action::Solo { .. } => "solo".into(),
            Action::SwitchProfile(_) => "profile".into(),
            Action::StopSounds => "stopsounds".into(),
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

    /// Everything one plugin offers a button: its own actions, then what can be done with each of
    /// its channels. Only sound channels are muted or soloed; things that switch on and off (lights)
    /// have their own actions from the plugin.
    fn plugin_steps(
        &self,
        p: &PluginEntry,
        free: &dyn Fn(&Action) -> bool,
    ) -> (Vec<Entry<String>>, Vec<picker::Place>) {
        let mut types: Vec<_> = p.button_types.iter().collect();
        types.sort_by_key(|(_, b)| b.order);
        let action = |id: &str| Action::Plugin {
            plugin_id: p.id().into(),
            button_id: id.into(),
            amount: None,
        };
        types.retain(|(id, _)| free(&action(id)));
        let mut entries: Vec<Entry<String>> = types
            .iter()
            .map(|(id, _)| self.action_entry(&action(id)))
            .collect();
        let mut places = p.places(types.iter().map(|(id, b)| (id.as_str(), b.name.as_str())));

        let mut channels: Vec<_> = p.assignments.iter().collect();
        channels.sort_by_key(|(_, a)| a.order);
        let named = p.places(
            channels
                .iter()
                .map(|(id, a)| (id.as_str(), a.name.as_str())),
        );
        // How many channels a solo would pick between in each menu, counted once for the list.
        let mut choices = std::collections::HashMap::new();
        for ((id, _), place) in channels.iter().zip(&named) {
            let light = p.is_light_channel(id);
            if !light || p.can_solo(id) {
                let menu = (light, super::solo::solo_level(&place.path, light));
                *choices.entry(menu).or_insert(0) += 1;
            }
        }
        for heading in ["Mute", "Solo", "Set volume", "Set level"] {
            for ((id, channel), place) in channels.iter().zip(&named) {
                let style = p.strip_style(id);
                let target = encode(&Target::Plugin {
                    plugin_id: p.id().into(),
                    assignment_id: (*id).clone(),
                });
                let step = match heading {
                    "Mute" if style.button == StripButton::Mute => Action::Mute {
                        target,
                        how: MuteHow::Toggle,
                    },
                    // Only worth offering when there is something else to silence.
                    "Solo"
                        if p.can_solo(id) && {
                            let light = p.is_light_channel(id);
                            let menu = (light, super::solo::solo_level(&place.path, light));
                            choices.get(&menu).is_some_and(|n| *n > 1)
                        } =>
                    {
                        Action::Solo { target }
                    }
                    // Sound has a volume; anything else (brightness, colour) has a level.
                    "Set volume" | "Set level"
                        if (heading == "Set volume") == (style.button == StripButton::Mute) =>
                    {
                        Action::SetLevel {
                            target,
                            percent: 50,
                        }
                    }
                    _ => continue,
                };
                if !free(&step) {
                    continue;
                }
                entries.push(self.action_entry(&step));
                let mut path = vec![heading.to_string()];
                path.extend(place.path.iter().cloned());
                let mut label = if place.path.is_empty() {
                    channel.name.clone()
                } else {
                    place.label.clone()
                };
                // A light is soloed as a whole, so it goes by its own name.
                if heading == "Solo" && p.is_light_channel(id) {
                    path.truncate(path.len().max(2) - 1);
                    label = light_name(&channel.name).to_string();
                    if let Some(shown) = entries.last_mut() {
                        shown.label = format!("Solo: {label}");
                    }
                }
                places.push(picker::Place { path, label });
            }
        }
        (entries, places)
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
            let (entries, places) = self.plugin_steps(p, &free);
            if !entries.is_empty() {
                sections.push(Section {
                    title: p.installed.manifest.name.clone(),
                    entries,
                    places: Some(places),
                });
            }
        }
        // Muting and setting a volume work on sound: apps and audio devices. Monitors are listed
        // under "Screens" and a plugin's channels under the plugin's own name. These lists come
        // first because they are the most used.
        let targets = self.picker_sections();
        let on_targets =
            |title: &str, wanted: &dyn Fn(&Target) -> bool, make: &dyn Fn(String) -> Action| {
                let mut entries = Vec::new();
                let mut places = Vec::new();
                for section in &targets {
                    for target in section.entries.iter().filter(|t| wanted(&t.key)) {
                        let action = make(encode(&target.key));
                        if !free(&action) {
                            continue;
                        }
                        entries.push(entry(action));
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
        let sound = |t: &Target| !matches!(t, Target::Monitor(_) | Target::Plugin { .. });
        let screen = |t: &Target| matches!(t, Target::Monitor(_));
        let mute = on_targets("Mute", &sound, &|target| Action::Mute {
            target,
            how: MuteHow::Toggle,
        });
        let level = on_targets("Set volume", &sound, &|target| Action::SetLevel {
            target,
            percent: 50,
        });
        // Solo mutes "the others", which means nothing for the master volume.
        let solo = on_targets("Solo", &|t| sound(t) && *t != Target::Master, &|target| {
            Action::Solo { target }
        });
        // Monitors aren't muted: they are dimmed, or set to a brightness.
        let mut screens = on_targets("Screens", &screen, &|target| Action::Mute {
            target,
            how: MuteHow::Toggle,
        });
        let brightness = on_targets("Screens", &screen, &|target| Action::SetLevel {
            target,
            percent: 50,
        });
        if let Some(places) = &mut screens.places {
            for place in places {
                place.path = vec!["Dim and restore".into()];
            }
        }
        screens.entries.extend(brightness.entries);
        if let (Some(places), Some(more)) = (&mut screens.places, brightness.places) {
            places.extend(more.into_iter().map(|p| picker::Place {
                path: vec!["Set brightness".into()],
                label: p.label,
            }));
        }
        // With more than one monitor, one can be left bright while the others are dimmed.
        if self.monitors.all().len() > 1 {
            let only = on_targets("Screens", &screen, &|target| Action::Solo { target });
            screens.entries.extend(only.entries);
            if let (Some(places), Some(more)) = (&mut screens.places, only.places) {
                places.extend(more.into_iter().map(|p| picker::Place {
                    path: vec!["Solo".into()],
                    label: p.label,
                }));
            }
        }
        sections.splice(0..0, [mute, level, solo, screens]);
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

/// A light's name without the "brightness" its channel adds to it.
fn light_name(channel: &str) -> &str {
    channel.rsplit_once(": ").map_or(channel, |(name, _)| name)
}
