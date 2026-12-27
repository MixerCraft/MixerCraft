//! Editing, saving, importing and switching profiles, and the Profiles page.

use super::control_config::{feed_row, group_box};
use super::*;
use crate::widgets;
use mixercraft_core::LightMode;
use mixercraft_core::action::{encode_list, parse_list};

/// A profile being looked at and edited without being loaded.
pub(super) struct View {
    /// The profile as edited so far.
    pub(super) profile: Profile,
    /// The name its file currently has.
    saved_as: String,
    /// Set when it changed; it is saved shortly after the last edit.
    dirty: Option<Instant>,
}

/// What the "Make default" job does, shown under the Groups tab's list of jobs.
const MAKE_DEFAULT_TIP: &str = "Make default: on a speaker or microphone channel, the button makes \
    that device the one Windows uses, and its light shows that it is. On an app channel the button \
    does nothing.";

impl MixerCraft {
    /// Note that the loaded profile changed and needs saving.
    pub(super) fn mark_dirty(&mut self) {
        self.profile_dirty = Some(Instant::now());
    }

    /// The profile shown on the Profiles page: the one being viewed, else the loaded one.
    pub(super) fn shown(&self) -> &Profile {
        self.view
            .as_ref()
            .map_or_else(|| self.engine.profile(), |v| &v.profile)
    }

    /// Change the profile shown on the Profiles page and mark it for saving.
    pub(super) fn edit_shown(&mut self, f: impl FnOnce(&mut Profile)) {
        match &mut self.view {
            Some(v) => {
                f(&mut v.profile);
                v.dirty = Some(Instant::now());
            }
            None => self.edit(f),
        }
    }

    /// Show a profile on the Profiles page without loading it.
    pub(super) fn view_profile(&mut self, profile: Profile) {
        self.save_profile_if_due_now();
        self.learning = None;
        self.sel_group = 0;
        self.sel_control = 0;
        self.view = (profile.id != self.engine.profile().id).then(|| View {
            saved_as: profile.name.clone(),
            profile,
            dirty: None,
        });
    }

    /// Save the viewed profile shortly after the last change to it.
    fn save_view_if_due(&mut self) {
        let Some(v) = &mut self.view else { return };
        if v.dirty
            .is_none_or(|at| at.elapsed() < Duration::from_millis(600))
        {
            return;
        }
        v.dirty = None;
        // Renamed to a name another profile already uses: never overwrite it.
        let name = v.profile.name.clone();
        if v.saved_as != name && self.profile_store.exists(&name) {
            let unique = self.profile_store.unique_name(&name);
            self.rename_shown(unique);
            if let Some(v) = &mut self.view {
                v.dirty = None;
            }
        }
        let Some(v) = &mut self.view else { return };
        match self.profile_store.save(&v.profile) {
            Ok(()) => {
                if v.saved_as != v.profile.name {
                    let _ = self.profile_store.delete(&v.saved_as);
                    v.saved_as = v.profile.name.clone();
                }
                self.refresh_profiles();
            }
            Err(e) => self.notify(crate::problem::report("Couldn't save profile", e)),
        }
    }

    /// Change the current profile and mark it for saving.
    pub(super) fn edit(&mut self, f: impl FnOnce(&mut Profile)) {
        self.engine.edit_profile(f);
        self.mark_dirty();
    }

    /// Save the profile shortly after the last change to it.
    pub(super) fn save_profile_if_due(&mut self) {
        self.save_view_if_due();
        let Some(at) = self.profile_dirty else { return };
        if at.elapsed() < Duration::from_millis(600) {
            return;
        }
        self.profile_dirty = None;
        // Renamed to a name another profile already uses: never overwrite it.
        let name = self.engine.profile().name.clone();
        if self.saved_as != name && self.profile_store.exists(&name) {
            let unique = self.profile_store.unique_name(&name);
            self.rename_loaded(unique);
            self.profile_dirty = None;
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
            Err(e) => self.notify(crate::problem::report("Couldn't save profile", e)),
        }
    }

    /// Reload the list of profiles from the Profiles folder.
    pub(super) fn refresh_profiles(&mut self) {
        let (all, problems) = self.profile_store.load_all();
        self.profiles = all;
        if let Some(p) = problems.first() {
            self.notify(crate::problem::report(
                "Skipped a profile that couldn't be read",
                p,
            ));
        }
    }

    /// Rename the profile shown on the Profiles page. Its id follows the name, so saved target
    /// assignments and button actions move with it.
    pub(super) fn rename_shown(&mut self, new_name: String) {
        if self.view.is_none() {
            return self.rename_loaded(new_name);
        }
        let old_id = self.shown().id.clone();
        let old_name = self.shown().name.clone();
        let new_id = Profile::id_from_name(&new_name);
        self.follow_rename_in_buttons(&old_name, &new_name);
        self.edit_shown(|p| {
            p.name = new_name;
            p.id = new_id.clone();
        });
        self.move_saved_settings(&old_id, &new_id);
    }

    /// Rename the loaded profile.
    fn rename_loaded(&mut self, new_name: String) {
        let old_id = self.engine.profile().id.clone();
        let old_name = self.engine.profile().name.clone();
        let new_id = Profile::id_from_name(&new_name);
        self.follow_rename_in_buttons(&old_name, &new_name);
        self.edit(|p| {
            p.name = new_name;
            p.id = new_id.clone();
        });
        self.move_saved_settings(&old_id, &new_id);
    }

    /// Button steps name the profile they switch to, so a renamed profile is renamed there too.
    fn follow_rename_in_buttons(&mut self, old: &str, new: &str) {
        self.store.update(|s| {
            for text in s.mixer.buttons.values_mut() {
                let mut steps = parse_list(text);
                let mut changed = false;
                for step in &mut steps {
                    if matches!(step, Action::SwitchProfile(name) if name == old) {
                        *step = Action::SwitchProfile(new.to_string());
                        changed = true;
                    }
                }
                if changed {
                    *text = encode_list(&steps);
                }
            }
        });
    }

    /// Move what was saved for a profile's channels and buttons to its new id.
    fn move_saved_settings(&mut self, old_id: &str, new_id: &str) {
        if old_id == new_id {
            return;
        }
        self.store.update(|s| {
            let m = &mut s.mixer;
            if let Some(t) = m.targets.remove(old_id) {
                m.targets.insert(new_id.to_string(), t);
            }
            if let Some(order) = m.button_order.remove(old_id) {
                m.button_order.insert(new_id.to_string(), order);
            }
            // These are all keyed "<profile id>|<something>".
            let prefix = format!("{old_id}|");
            rekey(&mut m.buttons, &prefix, new_id);
            rekey(&mut m.button_names, &prefix, new_id);
            rekey(&mut m.gestures, &prefix, new_id);
            rekey(&mut m.button_config, &prefix, new_id);
            rekey(&mut m.fader_config, &prefix, new_id);
            rekey(&mut m.labels, &prefix, new_id);
            rekey(&mut m.gain, &prefix, new_id);
            rekey(&mut m.held, &prefix, new_id);
            rekey(&mut m.strip_colours, &prefix, new_id);
            for key in &mut m.locked {
                if let Some(rest) = key.strip_prefix(&prefix) {
                    *key = format!("{new_id}|{rest}");
                }
            }
        });
    }

    /// Start using another profile.
    pub(super) fn switch_profile(&mut self, profile: Profile) {
        self.save_profile_if_due_now();
        self.view = None;
        // Channels of the new profile are looked at afresh.
        self.present.clear();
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
        let long_ago = Instant::now() - Duration::from_secs(10);
        let viewed = self.view.as_mut().and_then(|v| v.dirty.as_mut());
        let mut pending = false;
        for at in viewed.into_iter().chain(self.profile_dirty.as_mut()) {
            *at = long_ago;
            pending = true;
        }
        if pending {
            self.save_profile_if_due();
        }
    }

    /// Import a profile file.
    pub(super) fn import_profile_file(&mut self, path: &Path) {
        crate::log_info!("Importing a profile from {}", path.display());
        match self.profile_store.import_file(path) {
            Ok((p, skipped)) => {
                let note = if skipped == 0 {
                    String::new()
                } else {
                    format!(" ({skipped} things couldn't be imported)")
                };
                self.notify(format!("Imported “{}”{note}", p.name));
                self.refresh_profiles();
                self.switch_profile(p);
                self.page = Page::Profiles;
            }
            Err(e) => self.notify(crate::problem::report("Couldn't import that profile", e)),
        }
    }

    /// Save the shown profile to a file of the user's choosing.
    pub(super) fn export_profile_to(&mut self, path: &Path) {
        match ProfileStore::export_file(self.shown(), path) {
            Ok(()) => self.notify(format!("Exported to {}", path.display())),
            Err(e) => self.notify(crate::problem::report("Couldn't export", e)),
        }
    }

    /// Create an empty profile and switch to it.
    pub(super) fn new_profile(&mut self) {
        let mut p = profiles::blank();
        p.name = self.profile_store.unique_name("New profile");
        p.id = Profile::id_from_name(&p.name);
        if let Err(e) = self.profile_store.save(&p) {
            return self.notify(crate::problem::report("Couldn't create the profile", e));
        }
        self.refresh_profiles();
        self.switch_profile(p);
    }

    /// Make a copy of the shown profile and open it.
    pub(super) fn copy_profile(&mut self) {
        self.save_profile_if_due_now();
        let mut copy = self.shown().copy();
        copy.name = self.profile_store.unique_name(&copy.name);
        copy.id = Profile::id_from_name(&copy.name);
        if let Err(e) = self.profile_store.save(&copy) {
            return self.notify(crate::problem::report("Couldn't copy the profile", e));
        }
        self.refresh_profiles();
        self.view_profile(copy);
    }

    /// Delete a profile file (after the user confirmed) and clean up what was saved for it.
    pub(super) fn delete_profile(&mut self, id: &str) {
        let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        if let Err(e) = self.profile_store.delete(&p.name) {
            return self.notify(crate::problem::report(
                &format!("Couldn't delete “{}”", p.name),
                e,
            ));
        }
        let (pid, prefix) = (p.id.clone(), format!("{}|", p.id));
        self.store.update(|s| {
            s.mixer.targets.remove(&pid);
            s.mixer.button_order.remove(&pid);
            s.mixer.buttons.retain(|k, _| !k.starts_with(&prefix));
        });
        self.notify(format!("Deleted “{}”", p.name));
        let was_active = self.engine.profile().id == id;
        if self.view.as_ref().is_some_and(|v| v.profile.id == id) {
            self.view = None;
        }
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
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.plugin_updates.checking && !self.plugins.is_empty(),
                            egui::Button::new("Check for updates"),
                        )
                        .on_hover_text("Look in the plugin store for newer versions")
                        .clicked()
                    {
                        let ctx = ui.ctx().clone();
                        self.check_plugin_updates(&ctx, true);
                    }
                    if self.plugin_updates.checking {
                        ui.spinner();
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
                        .on_hover_text("Import a profile (.json)")
                        .clicked()
                        && self.dialog.is_none()
                    {
                        self.dialog = Some(dialogs::open_file(
                            Purpose::ImportProfile,
                            "Profile",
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
                let open = self.shown().id.clone();
                let mut view: Option<Profile> = None;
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
                                if ui.selectable_label(p.id == open, &p.name).clicked() {
                                    view = Some(p.clone());
                                }
                            });
                        }
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Drop a profile (.json) on this window to import it.")
                            .small()
                            .color(pal.muted),
                    );
                });
                if let Some(p) = view.filter(|p| p.id != open) {
                    self.view_profile(p);
                }
            }
        }
    }

    /// Draw the Profiles page.
    pub(super) fn profile_page(&mut self, ui: &mut egui::Ui) {
        let preset = self.shown().preset;
        let loaded = self.view.is_none();
        let mut name = self.shown().name.clone();
        let pal = self.style.palette.clone();
        let mut load = false;
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::TextEdit::singleline(&mut name)
                        .font(egui::TextStyle::Heading)
                        .desired_width(320.0),
                )
                .changed()
                && !name.trim().is_empty()
            {
                self.rename_shown(name.clone());
            }
            const LAMP_W: f32 = 100.0;
            ui.add_space(6.0);
            if loaded {
                let lit = Some(pal.good);
                widgets::lamp(ui, &pal, "Loaded", lit, None, LAMP_W, egui::Sense::hover());
            } else {
                let click = egui::Sense::click();
                load = widgets::lamp(ui, &pal, "Load", None, None, LAMP_W, click)
                    .on_hover_text("Use this profile with your controller")
                    .clicked();
            }
            ui.add_space(6.0);
            // Gold like a locked channel for a preset, uncoloured like an unlocked one otherwise.
            let [r, g, b] = self.store.get().mixer.colours.locked;
            let gold = preset.then(|| Color32::from_rgb(r, g, b));
            widgets::lamp(ui, &pal, "Preset", gold, None, LAMP_W, egui::Sense::hover())
                .on_hover_text(if preset {
                    "This profile came with MixerCraft or its store"
                } else {
                    "This profile is not a preset"
                });
        });
        if load {
            self.save_profile_if_due_now();
            let id = self.shown().id.clone();
            if let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() {
                self.switch_profile(p);
            }
            return;
        }
        ui.horizontal(|ui| {
            if ui
                .button("Copy")
                .on_hover_text("Make a copy of this profile")
                .clicked()
            {
                self.copy_profile();
            }
            if ui
                .button("Export…")
                .on_hover_text("Save this profile as a .json file")
                .clicked()
                && self.dialog.is_none()
            {
                let file = format!(
                    "{}.json",
                    mixercraft_core::safe_file_name(&self.shown().name)
                );
                self.dialog = Some(dialogs::save_file(
                    Purpose::ExportProfile,
                    &file,
                    "Profile",
                    &["json"],
                ));
            }
            if ui
                .button("Delete…")
                .on_hover_text("Delete this profile")
                .clicked()
            {
                self.confirm_delete = Some(self.shown().id.clone());
            }
        });
        ui.add_space(4.0);

        if loaded {
            self.port_row(ui);
        }
        ui.separator();

        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(100.0);
                for (tab, label) in [
                    (ProfileTab::Assign, "Assign"),
                    (ProfileTab::Groups, "Groups"),
                    (ProfileTab::Controls, "Controls"),
                    (ProfileTab::Lights, "Lights"),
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
                        .show(ui, |ui| self.groups_tab(ui));
                }
                ProfileTab::Lights => {
                    egui::ScrollArea::both()
                        .id_salt("lights_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.lights_tab(ui));
                }
                ProfileTab::Controls => {
                    egui::ScrollArea::both()
                        .id_salt("controls_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.controls_tab(ui));
                }
            }
        });
    }

    /// The MIDI ports used for the loaded profile.
    fn port_row(&mut self, ui: &mut egui::Ui) {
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
    }

    /// The Assign tab: which button assigns which channel.
    pub(super) fn assign_tab(&mut self, ui: &mut egui::Ui) {
        let loaded = self.view.is_none();
        let names: Vec<String> = self.shown().groups.iter().map(|g| g.name.clone()).collect();
        if names.is_empty() {
            ui.label(RichText::new("No groups yet. Add some on the Groups tab.").weak());
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (g, name) in names.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized([110.0, 24.0], egui::Label::new(name));
                    if loaded {
                        self.target_combo(ui, g, 420.0, PickerStyle::Field);
                    } else {
                        self.saved_target_combo(ui, g, 420.0);
                    }
                });
            }
        });
    }

    /// The Groups tab: the channels and the controls that belong to each.
    pub(super) fn groups_tab(&mut self, ui: &mut egui::Ui) {
        let profile = self.shown().clone();
        self.sel_group = self.sel_group.min(profile.groups.len().saturating_sub(1));
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(180.0);
                ui.horizontal(|ui| {
                    ui.strong("Groups");
                    if ui.button("+").clicked() {
                        self.edit_shown(|p| p.groups.push(Group::default()));
                        self.sel_group = self.shown().groups.len() - 1;
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("groups")
                    .max_height(ui.available_height().max(120.0))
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
                        .add(egui::TextEdit::singleline(&mut g.name).desired_width(240.0))
                        .changed();
                    if ui.button("Remove").clicked() {
                        let at = self.sel_group;
                        self.remove_shown_group(at);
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
                        ui.strong("Lights");
                        ui.end_row();

                        ui.label("Volume");
                        changed |= multi_select(ui, "vol", &faders, &mut g.volume);
                        changed |= multi_select(ui, "vol_i", &indicators, &mut g.volume_indicators);
                        ui.end_row();

                        for role in KnobRole::ALL {
                            ui.label(role.label()).on_hover_text(match role {
                                KnobRole::Gain => "Turns the channel's gain (sound channels)",
                                _ => "Sets this on a light channel",
                            });
                            changed |=
                                multi_select(ui, role.label(), &faders, g.knobs.get_mut(role));
                            ui.label("");
                            ui.end_row();
                        }

                        ui.label("Peak meter");
                        ui.label(RichText::new("You can't control this").weak());
                        changed |=
                            multi_select(ui, "meter_i", &indicators, &mut g.meter_indicators);
                        ui.end_row();

                        ui.label("Mute");
                        changed |= multi_select(ui, "mute", &buttons, &mut g.mute);
                        changed |= multi_select(ui, "mute_i", &with_auto, &mut g.mute_indicators);
                        ui.end_row();

                        ui.label("Assign");
                        changed |= multi_select(ui, "assign", &buttons, &mut g.assign);
                        changed |=
                            multi_select(ui, "assign_i", &with_auto, &mut g.assign_indicators);
                        ui.end_row();

                        ui.label("Make default").on_hover_text(MAKE_DEFAULT_TIP);
                        changed |= multi_select(ui, "run", &buttons, &mut g.run);
                        changed |= multi_select(ui, "run_i", &with_auto, &mut g.run_indicators);
                        ui.end_row();
                    });
                ui.add_space(8.0);
                ui.label(RichText::new(MAKE_DEFAULT_TIP).small().weak());
            });
            if changed {
                let at = self.sel_group;
                self.edit_shown(|p| {
                    if let Some(slot) = p.groups.get_mut(at) {
                        *slot = g;
                    }
                });
            }
        });
    }

    /// The Lights tab: what "Profile default" means in the settings of this profile's channels and
    /// buttons. (Which LEDs belong to each channel is chosen on the Groups tab.)
    pub(super) fn lights_tab(&mut self, ui: &mut egui::Ui) {
        let profile = self.shown().clone();
        let pal = self.style.palette.clone();
        let mut lights = profile.lights;
        ui.vertical(|ui| {
            ui.set_width(ui.available_width().min(620.0));
            widgets::info(
                ui,
                &pal,
                "These are used wherever a channel or button says “Profile default”.",
            );
            ui.add_space(8.0);
            group_box(ui, &pal, "Lights, rings and meters", |ui| {
                feed_row(
                    ui,
                    "Volume lights (rings, LED bars)",
                    &mut lights.volume,
                    &pal,
                    "Standard (the volume)",
                );
                feed_row(
                    ui,
                    "Level lights (meters)",
                    &mut lights.meter,
                    &pal,
                    "Standard (the audio level)",
                );
            });
            ui.add_space(6.0);
            group_box(ui, &pal, "Button lights", |ui| {
                light_row(
                    ui,
                    &pal,
                    "Mute buttons",
                    &mut lights.mute,
                    "lit while muted",
                );
                light_row(
                    ui,
                    &pal,
                    "Assign buttons",
                    &mut lights.assign,
                    "lit while assigned",
                );
                if profile.groups.iter().any(|g| !g.run.is_empty()) {
                    light_row(
                        ui,
                        &pal,
                        "Make default buttons",
                        &mut lights.run,
                        "lit while it is the default",
                    );
                }
                light_row(
                    ui,
                    &pal,
                    "Other buttons",
                    &mut lights.other,
                    "lit while it has an action",
                );
            });
        });
        if lights != profile.lights {
            self.edit_shown(|p| p.lights = lights);
        }
    }

    /// The Controls tab: every control and the MIDI message it uses.
    pub(super) fn controls_tab(&mut self, ui: &mut egui::Ui) {
        let profile = self.shown().clone();
        self.sel_control = self
            .sel_control
            .min(profile.controls.len().saturating_sub(1));
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(230.0);
                ui.horizontal(|ui| {
                    ui.strong("Controls");
                    ui.scope(|ui| {
                        ui.menu_button("+", |ui| {
                            for (label, key) in [
                                ("Fader", "fader"),
                                ("Button", "button"),
                                ("Light", "indicator"),
                            ] {
                                if ui.button(label).clicked() {
                                    self.edit_shown(|p| {
                                        p.controls.push(profiles::new_control(key))
                                    });
                                    self.sel_control = self.shown().controls.len() - 1;
                                    ui.close();
                                }
                            }
                        });
                    });
                });
                egui::ScrollArea::vertical()
                    .id_salt("controls")
                    .max_height(ui.available_height().max(120.0))
                    .show(ui, |ui| {
                        for (i, c) in profile.controls.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let (tag, color) = kind_tag(&c.kind);
                                ui.label(RichText::new("•").color(color).size(22.0))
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
                ui.scope(|ui| {
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(220.0));
                        for (label, key) in [
                            ("Fader", "fader"),
                            ("Button", "button"),
                            ("Light", "indicator"),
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
                                "Detect the whole control"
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
                            if crate::widgets::toggle(ui, &mut rotary, "Endless knob").changed() {
                                f.relative = rotary.then_some(Relative {
                                    up: 1,
                                    down: 65,
                                    steps: 127,
                                });
                            }
                            if let Some(r) = &mut f.relative {
                                ui.horizontal(|ui| {
                                    ui.label("Value when turned left");
                                    let mut d = i32::from(r.down);
                                    ui.add(egui::DragValue::new(&mut d).range(0..=127));
                                    r.down = d as u8;
                                    ui.label("Value when turned right");
                                    let mut u = i32::from(r.up);
                                    ui.add(egui::DragValue::new(&mut u).range(0..=127));
                                    r.up = u as u8;
                                    ui.label("Clicks from bottom to top");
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
                                ui.label("Value when pressed");
                                let mut v = i32::from(b.push_value);
                                ui.add(egui::DragValue::new(&mut v).range(1..=127));
                                b.push_value = v as u8;
                            });
                            crate::widgets::toggle(
                                ui,
                                &mut b.auto_indicator,
                                "The button has its own light",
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
                self.edit_shown(|p| p.remove_control(&id));
                self.sel_control = at.saturating_sub(1);
            } else if c != *original {
                self.edit_shown(|p| {
                    if let Some(slot) = p.controls.get_mut(at) {
                        *slot = c;
                    }
                });
            }
        });
    }

    /// Remove a channel from the shown profile, keeping later channels' assignments in place.
    fn remove_shown_group(&mut self, at: usize) {
        if self.view.is_none() {
            self.engine.remove_group(at);
            self.mark_dirty();
            self.save_targets();
            return;
        }
        let id = self.shown().id.clone();
        self.edit_shown(|p| {
            if at < p.groups.len() {
                p.groups.remove(at);
            }
        });
        self.store.update(|s| {
            if let Some(t) = s.mixer.targets.get_mut(&id)
                && at < t.len()
            {
                t.remove(at);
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
                ui.label(RichText::new("This is a preset. You can get it back from the profile store or a fresh install.").small().color(pal.warn));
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

/// One "when is this light on" row of the Lights tab. `standard` says what the first choice does.
fn light_row(
    ui: &mut egui::Ui,
    pal: &crate::style::Palette,
    label: &str,
    mode: &mut LightMode,
    standard: &str,
) {
    let name = |m: LightMode| {
        if m == LightMode::Default {
            format!("Standard ({standard})")
        } else {
            m.label().to_string()
        }
    };
    ui.label(label);
    egui::ComboBox::from_id_salt(("profile_light", label))
        .icon(crate::widgets::chevron)
        .width(280.0)
        .selected_text(name(*mode))
        .show_ui(ui, |ui| {
            for m in LightMode::ALL {
                ui.selectable_value(mode, m, name(m));
            }
        });
    if *mode != LightMode::Default {
        ui.label(RichText::new(mode.help()).small().color(pal.muted));
    }
    ui.add_space(4.0);
}

/// Move the entries of a settings map that start with `prefix` under another profile id.
fn rekey<V>(map: &mut BTreeMap<String, V>, prefix: &str, new_id: &str) {
    let old: Vec<String> = map
        .keys()
        .filter(|k| k.starts_with(prefix))
        .cloned()
        .collect();
    for key in old {
        if let Some(value) = map.remove(&key) {
            map.insert(format!("{new_id}|{}", &key[prefix.len()..]), value);
        }
    }
}
