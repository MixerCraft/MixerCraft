//! Editing, saving, importing and switching profiles, and the Profiles page.

use super::*;

impl MixerCraft {
    /// Note that the profile changed and needs saving (built-in presets are never saved over).
    pub(super) fn mark_dirty(&mut self) {
        if !self.engine.profile().preset {
            self.profile_dirty = Some(Instant::now());
        }
    }

    /// Change the current profile and mark it for saving.
    pub(super) fn edit(&mut self, f: impl FnOnce(&mut Profile)) {
        self.engine.edit_profile(f);
        self.mark_dirty();
    }

    /// Save the profile shortly after the last change to it.
    pub(super) fn save_profile_if_due(&mut self) {
        let Some(at) = self.profile_dirty else { return };
        if at.elapsed() < Duration::from_millis(600) {
            return;
        }
        self.profile_dirty = None;
        if self.engine.profile().preset {
            return;
        }
        // Renamed to a name another profile already uses: never overwrite it.
        let name = self.engine.profile().name.clone();
        if self.saved_as != name && self.profile_store.exists(&name) {
            let unique = self.profile_store.unique_name(&name);
            self.rename_profile(unique);
        }
        let p = self.engine.profile().clone();
        match self.profile_store.save(&p) {
            Ok(()) => {
                if self.saved_as != p.name {
                    let _ = self.profile_store.delete(&self.saved_as);
                    self.saved_as = p.name.clone();
                }
                self.store.update(|s| s.general.profile = p.name.clone());
                self.refresh_profiles();
            }
            Err(e) => self.notify(format!("Could not save profile: {e}")),
        }
    }

    /// Reload the list of profiles from the Profiles folder.
    pub(super) fn refresh_profiles(&mut self) {
        let (all, problems) = self.profile_store.load_all();
        self.profiles = all;
        if let Some(p) = problems.first() {
            self.notify(format!("Skipped a profile that could not be read: {p}"));
        }
    }

    /// Rename the active profile. Its id follows the name, so saved target assignments and button
    /// actions move with it.
    pub(super) fn rename_profile(&mut self, new_name: String) {
        let old_id = self.engine.profile().id.clone();
        let new_id = Profile::id_from_name(&new_name);
        self.edit(|p| {
            p.name = new_name;
            p.id = new_id.clone();
        });
        if old_id != new_id {
            self.store.update(|s| {
                if let Some(t) = s.mixer.targets.remove(&old_id) {
                    s.mixer.targets.insert(new_id.clone(), t);
                }
                let prefix = format!("{old_id}|");
                let moved: Vec<(String, String)> = s
                    .mixer
                    .buttons
                    .iter()
                    .filter(|(k, _)| k.starts_with(&prefix))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                for (k, v) in moved {
                    s.mixer.buttons.remove(&k);
                    s.mixer
                        .buttons
                        .insert(format!("{new_id}|{}", &k[prefix.len()..]), v);
                }
            });
        }
    }

    /// Start using another profile.
    pub(super) fn switch_profile(&mut self, profile: Profile) {
        self.save_profile_if_due_now();
        let pickup = self.engine.pickup;
        let name = profile.name.clone();
        crate::log_info!("Loading the profile \"{name}\"");
        self.engine = Engine::new(profile);
        self.engine.pickup = pickup;
        if let Some(t) = self
            .store
            .get()
            .mixer
            .targets
            .get(&self.engine.profile().id)
            .cloned()
        {
            for (i, s) in t
                .iter()
                .enumerate()
                .take(self.engine.profile().groups.len())
            {
                self.engine.set_target(i, decode(s));
            }
        }
        self.saved_as = name.clone();
        self.push_configs();
        self.feedback.invalidate();
        self.scribble.invalidate();
        self.sel_group = 0;
        self.sel_control = 0;
        self.learning = None;
        // Re-resolve the MIDI ports for the new device.
        self.midi_in = None;
        self.midi_out = None;
        self.last_scan = Instant::now() - Duration::from_secs(10);
        self.store.update(|s| s.general.profile = name);
    }

    /// Save any pending profile change immediately.
    pub(super) fn save_profile_if_due_now(&mut self) {
        if self.profile_dirty.is_some() {
            self.profile_dirty = Some(Instant::now() - Duration::from_secs(10));
            self.save_profile_if_due();
        }
    }

    /// Import a MIDI Mixer profile file.
    pub(super) fn import_profile_file(&mut self, path: &Path) {
        crate::log_info!("Importing a profile from {}", path.display());
        match self.profile_store.import_file(path) {
            Ok((p, skipped)) => {
                let note = if skipped == 0 {
                    String::new()
                } else {
                    format!(" ({skipped} things could not be imported)")
                };
                self.notify(format!("Imported “{}”{note}", p.name));
                self.refresh_profiles();
                self.switch_profile(p);
                self.page = Page::Profiles;
            }
            Err(e) => self.notify(format!("Could not import that profile: {e}")),
        }
    }

    /// Save the current profile to a file of the user's choosing.
    pub(super) fn export_profile_to(&mut self, path: &Path) {
        match ProfileStore::export_file(self.engine.profile(), path) {
            Ok(()) => self.notify(format!("Exported to {}", path.display())),
            Err(e) => self.notify(format!("Could not export: {e}")),
        }
    }

    /// Create an empty profile and switch to it.
    pub(super) fn new_profile(&mut self) {
        let mut p = profiles::blank();
        p.name = self.profile_store.unique_name("New profile");
        p.id = Profile::id_from_name(&p.name);
        if let Err(e) = self.profile_store.save(&p) {
            return self.notify(format!("Could not create the profile: {e}"));
        }
        self.refresh_profiles();
        self.switch_profile(p);
    }

    /// Make an editable copy of the current profile.
    pub(super) fn copy_profile(&mut self) {
        let mut copy = self.engine.profile().copy_for_editing();
        copy.name = self.profile_store.unique_name(&copy.name);
        copy.id = Profile::id_from_name(&copy.name);
        if let Err(e) = self.profile_store.save(&copy) {
            return self.notify(format!("Could not copy the profile: {e}"));
        }
        self.refresh_profiles();
        self.switch_profile(copy);
    }

    /// Delete a profile file (after the user confirmed) and clean up what was saved for it.
    pub(super) fn delete_profile(&mut self, id: &str) {
        let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        if let Err(e) = self.profile_store.delete(&p.name) {
            return self.notify(format!("Could not delete “{}”: {e}", p.name));
        }
        let (pid, prefix) = (p.id.clone(), format!("{}|", p.id));
        self.store.update(|s| {
            s.mixer.targets.remove(&pid);
            s.mixer.buttons.retain(|k, _| !k.starts_with(&prefix));
        });
        self.notify(format!("Deleted “{}”", p.name));
        let was_active = self.engine.profile().id == id;
        self.refresh_profiles();
        if was_active {
            self.profile_dirty = None;
            let next = self
                .profiles
                .first()
                .cloned()
                .unwrap_or_else(profiles::blank);
            self.switch_profile(next);
        }
    }

    /// Route the answer of a finished file dialog.
    pub(super) fn poll_dialog(&mut self) {
        let Some((purpose, rx)) = &self.dialog else {
            return;
        };
        let answer = match rx.try_recv() {
            Ok(a) => a,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        };
        let purpose = purpose.clone();
        self.dialog = None;
        let Some(path) = answer else { return };
        match purpose {
            Purpose::ImportProfile => self.import_profile_file(&path),
            Purpose::ExportProfile => self.export_profile_to(&path),
            Purpose::InstallPlugin => self.install_dropped(&path),
            Purpose::PickSound => {
                if let Some(ed) = &mut self.sound_edit {
                    ed.set_file(&path);
                }
            }
            Purpose::PickRunFile(key) => {
                let (base, row) = split_row(&key);
                let current = self
                    .button_actions(base)
                    .get(row)
                    .cloned()
                    .unwrap_or(Action::None);
                let args = if let Action::RunFile { args, .. } = current {
                    args
                } else {
                    String::new()
                };
                let action = Action::RunFile {
                    path: path.to_string_lossy().into_owned(),
                    args,
                };
                self.set_button_action(&key, &action);
            }
        }
    }

    /// The list of profiles or plugins beside its page.
    pub(super) fn list_pane(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        match self.page {
            Page::Plugins => {
                ui.horizontal(|ui| {
                    ui.heading("Plugins");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button("‹")
                            .on_hover_text("Fold the list away to give the plugin more room")
                            .clicked()
                        {
                            self.list_collapsed = true;
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Install…")
                        .on_hover_text("Install a .mc or .midiMixerPlugin file")
                        .clicked()
                        && self.dialog.is_none()
                    {
                        self.dialog = Some(dialogs::open_file(
                            Purpose::InstallPlugin,
                            "MixerCraft or MIDI Mixer plugin",
                            &["mc", "midiMixerPlugin"],
                        ));
                    }
                    if ui.button("Reload").clicked() {
                        self.reload_plugins();
                    }
                });
                if ui
                    .button("Browse the plugin store")
                    .on_hover_text("Find and install plugins")
                    .clicked()
                {
                    self.store_ui.tab = store_page::StoreTab::Plugins;
                    self.page = Page::Store;
                }
                ui.separator();
                for i in 0..self.plugins.len() {
                    let (name, on) = (
                        self.plugins[i].installed.manifest.name.clone(),
                        self.plugins[i].is_running(),
                    );
                    ui.horizontal(|ui| {
                        dot(ui, on);
                        if ui.selectable_label(self.plugin_sel == i, name).clicked() {
                            self.plugin_sel = i;
                        }
                    });
                }
                if self.plugins.is_empty() {
                    ui.label(RichText::new("No plugins found.\nDrop a .mc or .midiMixerPlugin file on this window to install one.").color(pal.muted));
                }
            }
            _ => {
                ui.horizontal(|ui| {
                    ui.heading("Profiles");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button("‹")
                            .on_hover_text("Fold the list away to give the profile more room")
                            .clicked()
                        {
                            self.list_collapsed = true;
                        }
                    });
                });
                ui.horizontal(|ui| {
                    if ui.button("+").on_hover_text("New profile").clicked() {
                        self.new_profile();
                    }
                    if ui
                        .button("Import…")
                        .on_hover_text("Import a MIDI Mixer profile (.json)")
                        .clicked()
                        && self.dialog.is_none()
                    {
                        self.dialog = Some(dialogs::open_file(
                            Purpose::ImportProfile,
                            "MIDI Mixer profile",
                            &["json"],
                        ));
                    }
                });
                if ui
                    .button("Browse the profile store")
                    .on_hover_text("Find and install profiles for more controllers")
                    .clicked()
                {
                    self.store_ui.tab = store_page::StoreTab::Profiles;
                    self.page = Page::Store;
                }
                ui.separator();
                let active = self.engine.profile().id.clone();
                let mut load: Option<Profile> = None;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (title, presets) in [("My profiles", false), ("Presets", true)] {
                        let rows: Vec<&Profile> = self
                            .profiles
                            .iter()
                            .filter(|p| p.preset == presets)
                            .collect();
                        if rows.is_empty() {
                            continue;
                        }
                        ui.add_space(4.0);
                        ui.label(RichText::new(title).small().strong().color(pal.muted));
                        for p in rows {
                            ui.horizontal(|ui| {
                                dot(ui, p.id == active);
                                if ui.selectable_label(p.id == active, &p.name).clicked() {
                                    load = Some(p.clone());
                                }
                            });
                        }
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "Drop a MIDI Mixer profile (.json) on this window to import it.",
                        )
                        .small()
                        .color(pal.muted),
                    );
                });
                if let Some(p) = load.filter(|p| p.id != active) {
                    self.switch_profile(p);
                }
            }
        }
    }

    /// Draw the Profiles page.
    pub(super) fn profile_page(&mut self, ui: &mut egui::Ui) {
        let preset = self.engine.profile().preset;
        let mut name = self.engine.profile().name.clone();
        let pal = self.style.palette.clone();
        ui.horizontal(|ui| {
            if preset {
                ui.heading(&name);
            } else if ui
                .add(
                    egui::TextEdit::singleline(&mut name)
                        .font(egui::TextStyle::Heading)
                        .desired_width(320.0),
                )
                .changed()
                && !name.trim().is_empty()
            {
                self.rename_profile(name.clone());
            }
            badge(ui, "Loaded", pal.good);
            if preset {
                badge(ui, "Preset · read-only", pal.faint);
            }
        });
        ui.horizontal(|ui| {
            if ui
                .button("Copy")
                .on_hover_text("Make an editable copy")
                .clicked()
            {
                self.copy_profile();
            }
            if ui
                .button("Export…")
                .on_hover_text("Save this profile as a MIDI Mixer .json file")
                .clicked()
                && self.dialog.is_none()
            {
                let file = format!(
                    "{}.json",
                    mixercraft_core::safe_file_name(&self.engine.profile().name)
                );
                self.dialog = Some(dialogs::save_file(
                    Purpose::ExportProfile,
                    &file,
                    "MIDI Mixer profile",
                    &["json"],
                ));
            }
            if ui
                .button("Delete…")
                .on_hover_text("Delete this profile")
                .clicked()
            {
                self.confirm_delete = Some(self.engine.profile().id.clone());
            }
        });
        ui.add_space(4.0);

        let prefs = self.store.get().midi.clone();
        let (in_ports, out_ports) = (self.in_ports.clone(), self.out_ports.clone());
        let (want_in, want_out) = (
            self.engine.profile().input.clone(),
            self.engine.profile().output.clone(),
        );
        ui.horizontal(|ui| {
            ui.label("Input");
            port_combo(ui, "in", &in_ports, &prefs.input, want_in.as_deref(), |v| {
                self.store.update(|p| p.midi.input = v);
                self.midi_in = None;
                self.last_scan = Instant::now() - Duration::from_secs(10);
            });
            ui.label("Output");
            port_combo(
                ui,
                "out",
                &out_ports,
                &prefs.output,
                want_out.as_deref(),
                |v| {
                    self.store.update(|p| p.midi.output = v);
                    self.midi_out = None;
                    self.last_scan = Instant::now() - Duration::from_secs(10);
                },
            );
        });
        ui.separator();

        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(100.0);
                for (tab, label) in [
                    (ProfileTab::Assign, "Assign"),
                    (ProfileTab::Groups, "Groups"),
                    (ProfileTab::Controls, "Controls"),
                ] {
                    if ui
                        .add_sized(
                            [92.0, 34.0],
                            egui::Button::selectable(self.profile_tab == tab, label),
                        )
                        .clicked()
                    {
                        self.profile_tab = tab;
                    }
                }
            });
            ui.separator();
            match self.profile_tab {
                ProfileTab::Assign => {
                    ui.vertical(|ui| self.assign_tab(ui));
                }
                // These are wide tables: scroll sideways as well as up and down when they don't fit.
                ProfileTab::Groups => {
                    egui::ScrollArea::both()
                        .id_salt("groups_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.groups_tab(ui, preset));
                }
                ProfileTab::Controls => {
                    egui::ScrollArea::both()
                        .id_salt("controls_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.controls_tab(ui, preset));
                }
            }
        });
    }

    /// The Assign tab: which button assigns which channel.
    pub(super) fn assign_tab(&mut self, ui: &mut egui::Ui) {
        let names: Vec<String> = self
            .engine
            .profile()
            .groups
            .iter()
            .map(|g| g.name.clone())
            .collect();
        if names.is_empty() {
            ui.label(RichText::new("No groups yet. Add some on the Groups tab.").weak());
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (g, name) in names.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized([110.0, 24.0], egui::Label::new(name));
                    self.target_combo(ui, g, 420.0, PickerStyle::Field);
                });
            }
        });
    }

    /// The Groups tab: the channels and the controls that belong to each.
    pub(super) fn groups_tab(&mut self, ui: &mut egui::Ui, preset: bool) {
        let profile = self.engine.profile().clone();
        self.sel_group = self.sel_group.min(profile.groups.len().saturating_sub(1));
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(180.0);
                ui.horizontal(|ui| {
                    ui.strong("Groups");
                    if ui.add_enabled(!preset, egui::Button::new("+")).clicked() {
                        self.edit(|p| p.groups.push(Group::default()));
                        self.sel_group = self.engine.profile().groups.len() - 1;
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("groups")
                    .max_height(420.0)
                    .show(ui, |ui| {
                        for (i, g) in profile.groups.iter().enumerate() {
                            if ui.selectable_label(self.sel_group == i, &g.name).clicked() {
                                self.sel_group = i;
                            }
                        }
                    });
            });
            ui.separator();
            let Some(original) = profile.groups.get(self.sel_group) else {
                return;
            };
            let mut g = original.clone();
            let id_name = |c: &Control| (c.id.clone(), c.name.clone());
            let faders: Vec<_> = profile
                .controls
                .iter()
                .filter(|c| matches!(c.kind, ControlKind::Fader(_)))
                .map(id_name)
                .collect();
            let buttons: Vec<_> = profile
                .controls
                .iter()
                .filter(|c| matches!(c.kind, ControlKind::Button(_)))
                .map(id_name)
                .collect();
            let indicators: Vec<_> = profile
                .controls
                .iter()
                .filter(|c| matches!(c.kind, ControlKind::Indicator(_)))
                .map(id_name)
                .collect();
            // A button with "automatic indicator" can light itself.
            let with_auto: Vec<_> = indicators
                .iter()
                .cloned()
                .chain(
                    profile
                        .controls
                        .iter()
                        .filter(|c| matches!(&c.kind, ControlKind::Button(b) if b.auto_indicator))
                        .map(|c| (c.id.clone(), format!("{} (auto)", c.name))),
                )
                .collect();
            let mut changed = false;
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    changed |= ui
                        .add_enabled(
                            !preset,
                            egui::TextEdit::singleline(&mut g.name).desired_width(240.0),
                        )
                        .changed();
                    if ui
                        .add_enabled(!preset, egui::Button::new("Remove"))
                        .clicked()
                    {
                        let at = self.sel_group;
                        self.engine.remove_group(at);
                        self.mark_dirty();
                        self.save_targets();
                        self.sel_group = at.saturating_sub(1);
                        changed = false;
                    }
                });
                ui.add_space(6.0);
                egui::Grid::new("group_roles")
                    .num_columns(3)
                    .spacing([16.0, 10.0])
                    .show(ui, |ui| {
                        ui.strong("Type");
                        ui.strong("Controls");
                        ui.strong("Indicators");
                        ui.end_row();

                        ui.label("Volume");
                        changed |= multi_select(ui, "vol", &faders, &mut g.volume, !preset);
                        changed |= multi_select(
                            ui,
                            "vol_i",
                            &indicators,
                            &mut g.volume_indicators,
                            !preset,
                        );
                        ui.end_row();

                        ui.label("Peak meter");
                        ui.label(RichText::new("You can't control this").weak());
                        changed |= multi_select(
                            ui,
                            "meter_i",
                            &indicators,
                            &mut g.meter_indicators,
                            !preset,
                        );
                        ui.end_row();

                        ui.label("Mute");
                        changed |= multi_select(ui, "mute", &buttons, &mut g.mute, !preset);
                        changed |=
                            multi_select(ui, "mute_i", &with_auto, &mut g.mute_indicators, !preset);
                        ui.end_row();

                        ui.label("Assign");
                        changed |= multi_select(ui, "assign", &buttons, &mut g.assign, !preset);
                        changed |= multi_select(
                            ui,
                            "assign_i",
                            &with_auto,
                            &mut g.assign_indicators,
                            !preset,
                        );
                        ui.end_row();

                        ui.label("Run");
                        changed |= multi_select(ui, "run", &buttons, &mut g.run, !preset);
                        changed |=
                            multi_select(ui, "run_i", &with_auto, &mut g.run_indicators, !preset);
                        ui.end_row();
                    });
            });
            if changed {
                let at = self.sel_group;
                self.edit(|p| {
                    if let Some(slot) = p.groups.get_mut(at) {
                        *slot = g;
                    }
                });
            }
        });
    }

    /// The Controls tab: every control and the MIDI message it uses.
    pub(super) fn controls_tab(&mut self, ui: &mut egui::Ui, preset: bool) {
        let profile = self.engine.profile().clone();
        self.sel_control = self
            .sel_control
            .min(profile.controls.len().saturating_sub(1));
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(230.0);
                ui.horizontal(|ui| {
                    ui.strong("Controls");
                    ui.add_enabled_ui(!preset, |ui| {
                        ui.menu_button("+", |ui| {
                            for (label, key) in [
                                ("Fader", "fader"),
                                ("Button", "button"),
                                ("Indicator", "indicator"),
                            ] {
                                if ui.button(label).clicked() {
                                    self.edit(|p| p.controls.push(profiles::new_control(key)));
                                    self.sel_control = self.engine.profile().controls.len() - 1;
                                    ui.close();
                                }
                            }
                        });
                    });
                });
                egui::ScrollArea::vertical()
                    .id_salt("controls")
                    .max_height(420.0)
                    .show(ui, |ui| {
                        for (i, c) in profile.controls.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let (tag, color) = kind_tag(&c.kind);
                                ui.label(RichText::new("●").color(color).small())
                                    .on_hover_text(tag);
                                if ui
                                    .selectable_label(self.sel_control == i, &c.name)
                                    .clicked()
                                {
                                    self.sel_control = i;
                                }
                            });
                        }
                    });
            });
            ui.separator();
            let at = self.sel_control;
            let Some(original) = profile.controls.get(at) else {
                ui.label(RichText::new("This profile has no controls yet.").weak());
                return;
            };
            let mut c = original.clone();
            let mut remove = false;
            let mut learn = false;
            ui.vertical(|ui| {
                ui.add_enabled_ui(!preset, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(220.0));
                        for (label, key) in [
                            ("Fader", "fader"),
                            ("Button", "button"),
                            ("Indicator", "indicator"),
                        ] {
                            let is = kind_tag(&c.kind).0 == key;
                            if ui.add(egui::Button::selectable(is, label)).clicked() && !is {
                                c.kind = profiles::new_control(key).kind;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        let waiting = self.learning == Some(at);
                        if ui
                            .button(if waiting {
                                "Listening… (move the control)"
                            } else {
                                "Learn entire control"
                            })
                            .clicked()
                        {
                            learn = true;
                        }
                        if ui.button("Remove").clicked() {
                            remove = true;
                        }
                    });
                    ui.separator();
                    egui::Grid::new("ctl_addr")
                        .num_columns(2)
                        .spacing([16.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("Channel");
                            let mut ch = i32::from(c.address.channel) + 1;
                            ui.add(egui::DragValue::new(&mut ch).range(1..=16));
                            c.address.channel = (ch - 1) as u8;
                            ui.end_row();

                            ui.label("Command");
                            egui::ComboBox::from_id_salt("cmd")
                                .icon(crate::widgets::chevron)
                                .selected_text(command_name(c.address.kind))
                                .show_ui(ui, |ui| {
                                    for k in [
                                        MidiKind::ControlChange,
                                        MidiKind::Note,
                                        MidiKind::PitchBend,
                                        MidiKind::ChannelPressure,
                                    ] {
                                        ui.selectable_value(
                                            &mut c.address.kind,
                                            k,
                                            command_name(k),
                                        );
                                    }
                                });
                            ui.end_row();

                            ui.label(if c.address.kind == MidiKind::Note {
                                "Note"
                            } else {
                                "Control"
                            });
                            let mut n = i32::from(c.address.number);
                            ui.add_enabled(
                                c.address.kind != MidiKind::PitchBend,
                                egui::DragValue::new(&mut n).range(0..=127),
                            );
                            c.address.number = n as u8;
                            ui.end_row();
                        });
                    ui.separator();
                    let kind = c.address.kind;
                    match &mut c.kind {
                        ControlKind::Fader(f) => {
                            let mut rotary = f.relative.is_some();
                            if crate::widgets::toggle(ui, &mut rotary, "Infinite rotary").changed()
                            {
                                f.relative = rotary.then_some(Relative {
                                    up: 1,
                                    down: 65,
                                    steps: 127,
                                });
                            }
                            if let Some(r) = &mut f.relative {
                                ui.horizontal(|ui| {
                                    ui.label("Down value");
                                    let mut d = i32::from(r.down);
                                    ui.add(egui::DragValue::new(&mut d).range(0..=127));
                                    r.down = d as u8;
                                    ui.label("Up value");
                                    let mut u = i32::from(r.up);
                                    ui.add(egui::DragValue::new(&mut u).range(0..=127));
                                    r.up = u as u8;
                                    ui.label("Steps");
                                    ui.add(egui::DragValue::new(&mut r.steps).range(1..=1000));
                                });
                            } else {
                                let (mut lo, mut hi) = f.range(kind);
                                ui.horizontal(|ui| {
                                    ui.label("Minimum");
                                    ui.add(egui::DragValue::new(&mut lo).range(0..=16383));
                                    ui.label("Maximum");
                                    ui.add(egui::DragValue::new(&mut hi).range(0..=16383));
                                });
                                (f.min, f.max) = (Some(lo), Some(hi));
                            }
                        }
                        ControlKind::Button(b) => {
                            ui.horizontal(|ui| {
                                ui.label("Push value");
                                let mut v = i32::from(b.push_value);
                                ui.add(egui::DragValue::new(&mut v).range(1..=127));
                                b.push_value = v as u8;
                            });
                            crate::widgets::toggle(
                                ui,
                                &mut b.auto_indicator,
                                "Automatic indicator (the button lights its own LED)",
                            );
                        }
                        ControlKind::Indicator(i) => {
                            ui.horizontal(|ui| {
                                ui.label("Minimum value");
                                let mut lo = i32::from(i.min);
                                ui.add(egui::DragValue::new(&mut lo).range(0..=16383));
                                i.min = lo as u16;
                                ui.label("Maximum value");
                                let mut hi = i32::from(i.max);
                                ui.add(egui::DragValue::new(&mut hi).range(0..=16383));
                                i.max = hi as u16;
                            });
                        }
                    }
                });
                if preset {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Presets are read-only. Press Copy at the top to edit a copy.",
                        )
                        .small()
                        .weak(),
                    );
                }
            });

            if learn {
                self.learning = if self.learning == Some(at) {
                    None
                } else {
                    Some(at)
                };
            }
            if remove {
                let id = c.id.clone();
                self.edit(|p| p.remove_control(&id));
                self.sel_control = at.saturating_sub(1);
            } else if c != *original && !preset {
                self.edit(|p| {
                    if let Some(slot) = p.controls.get_mut(at) {
                        *slot = c;
                    }
                });
            }
        });
    }

    /// "Are you sure?" before a profile is deleted. Nothing is removed until the user confirms.
    pub(super) fn confirm_delete_modal(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.confirm_delete.clone() else {
            return;
        };
        let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() else {
            self.confirm_delete = None;
            return;
        };
        let pal = self.style.palette.clone();
        let (mut confirmed, mut cancelled) = (false, false);
        let modal = egui::Modal::new(ui.make_persistent_id("confirm_delete")).show(ui.ctx(), |ui| {
            ui.set_width(380.0);
            ui.heading("Delete this profile?");
            ui.add_space(6.0);
            ui.label(format!("“{}” will be permanently deleted from the Profiles folder.", p.name));
            if p.preset {
                ui.label(RichText::new("This is a shipped preset. You can bring it back by copying its file from a fresh install.").small().color(pal.warn));
            }
            ui.label(RichText::new("Export it first if you may want it again.").small().color(pal.muted));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("Delete").color(pal.on_accent)).fill(pal.bad)).clicked() {
                    confirmed = true;
                }
                if ui.button("Cancel").clicked() {
                    cancelled = true;
                }
            });
        });
        if modal.should_close() {
            cancelled = true;
        }
        if confirmed {
            self.confirm_delete = None;
            self.delete_profile(&id);
        } else if cancelled {
            self.confirm_delete = None;
        }
    }
}
