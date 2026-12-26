//! Installing, starting and configuring plugins, and the Plugins page.

use super::*;
use crate::screen_ui::ChannelEvent;
use mixercraft_plugin_host::ButtonKind;

impl MixerCraft {
    /// Look in the Plugins folder again, keeping running plugins running.
    pub(super) fn reload_plugins(&mut self) {
        let mut found: Vec<PluginEntry> = Vec::new();
        let mut errors = Vec::new();
        let _ = std::fs::create_dir_all(&self.paths.plugins);
        for r in discover(&self.paths.plugins) {
            match r {
                Ok(p) if !found.iter().any(|f| f.id() == p.manifest.id) => {
                    found.push(PluginEntry::new(p));
                }
                Ok(_) => {}
                Err(e) => errors.push(e.to_string()),
            }
        }
        // Keep running plugins running across a reload.
        let mut old = std::mem::take(&mut self.plugins);
        for f in &mut found {
            if let Some(i) = old.iter().position(|o| o.id() == f.id()) {
                *f = old.swap_remove(i);
            }
        }
        self.plugins = found;
        self.plugin_sel = self.plugin_sel.min(self.plugins.len().saturating_sub(1));
        crate::log_info!("Found {} plugin(s)", self.plugins.len());
        if let Some(e) = errors.first() {
            self.notify(crate::problem::report("Skipped a broken plugin", e));
        }
    }

    /// The plugins in MIDI Mixer's own folder, and whether each is already here.
    pub(super) fn scan_midi_mixer_plugins(&self) -> Option<Vec<MmPlugin>> {
        let from = legacy_plugin_dir().filter(|d| d.is_dir())?;
        let mut list = Vec::new();
        for e in std::fs::read_dir(&from).ok()?.flatten() {
            let dir = e.path();
            if !dir.join("plugin.json").is_file() {
                continue;
            }
            let (name, version, id) = match mixercraft_plugin_host::InstalledPlugin::load(&dir) {
                Ok(p) => (p.manifest.name, p.manifest.version, Some(p.manifest.id)),
                Err(_) => (
                    e.file_name().to_string_lossy().into_owned(),
                    String::new(),
                    None,
                ),
            };
            let have = self.paths.plugins.join(e.file_name()).exists()
                || id.is_some_and(|id| self.plugins.iter().any(|p| p.id() == id));
            list.push(MmPlugin {
                name,
                version,
                dir,
                chosen: !have,
                have,
            });
        }
        list.sort_by_key(|p| p.name.to_lowercase());
        Some(list)
    }

    /// Copy the chosen plugins from MIDI Mixer's folder into MixerCraft's `Plugins` folder.
    pub(super) fn import_midi_mixer_plugins(&mut self, list: &[MmPlugin]) {
        let mut copied = 0;
        for p in list.iter().filter(|p| !p.have && p.chosen) {
            let Some(name) = p.dir.file_name() else {
                continue;
            };
            let dest = self.paths.plugins.join(name);
            match copy_dir_all(&p.dir, &dest) {
                Ok(()) => {
                    copied += 1;
                    crate::log_info!("Copied the plugin {} from MIDI Mixer", p.name);
                }
                Err(e) => crate::log_warn!("Couldn't copy the plugin {}. Details: {e}", p.name),
            }
        }
        self.notify(if copied == 0 {
            "Nothing new to copy from MIDI Mixer".into()
        } else {
            format!("Copied {copied} plugin(s) from MIDI Mixer into the Plugins folder")
        });
        self.reload_plugins();
    }

    /// The dialog that explains the import from MIDI Mixer and asks first.
    pub(super) fn midi_mixer_import_window(&mut self, ui: &mut egui::Ui) {
        let Some(mut list) = self.mm_import.take() else {
            return;
        };
        let pal = self.style.palette.clone();
        let (mut go, mut cancel) = (false, false);
        let new = list.iter().filter(|p| !p.have && p.chosen).count();
        let modal = egui::Modal::new(ui.make_persistent_id("mm_import")).show(ui.ctx(), |ui| {
            ui.set_width(460.0);
            ui.heading("Import plugins from MIDI Mixer");
            ui.add_space(6.0);
            ui.label(
                "These plugins are installed in MIDI Mixer. MixerCraft will copy them into its own \
                 Plugins folder so they work here too.",
            );
            ui.label(
                RichText::new(
                    "MIDI Mixer's folder is not changed, and plugins MixerCraft already has are skipped.",
                )
                .small()
                .color(pal.muted),
            );
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                if list.is_empty() {
                    ui.label(RichText::new("MIDI Mixer has no plugins installed.").color(pal.muted));
                }
                for p in &mut list {
                    ui.horizontal(|ui| {
                        if p.have {
                            ui.add_enabled(false, egui::Checkbox::without_text(&mut false));
                        } else {
                            ui.checkbox(&mut p.chosen, "");
                        }
                        ui.label(RichText::new(&p.name).color(if p.have { pal.muted } else { pal.text }));
                        ui.label(RichText::new(&p.version).small().color(pal.faint));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if p.have {
                                ui.label(RichText::new("already here").small().color(pal.muted));
                            } else {
                                ui.label(
                                    RichText::new(if p.chosen { "will be copied" } else { "left out" })
                                        .small()
                                        .color(if p.chosen { pal.good } else { pal.muted }),
                                );
                            }
                        });
                    });
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(new > 0, egui::Button::new(format!("Copy {new} selected")))
                    .clicked()
                {
                    go = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                let all = list.iter().filter(|p| !p.have).all(|p| p.chosen);
                if ui.button(if all { "Select none" } else { "Select all" }).clicked() {
                    for p in list.iter_mut().filter(|p| !p.have) {
                        p.chosen = !all;
                    }
                }
            });
        });
        if modal.should_close() {
            cancel = true;
        }
        if go {
            self.import_midi_mixer_plugins(&list);
        } else if !cancel {
            self.mm_import = Some(list);
        }
    }

    /// Start the plugin at position `i` in the list.
    pub(super) fn start_plugin(&mut self, i: usize) {
        crate::log_info!("Starting the plugin {}", self.plugins[i].id());
        let prefs = self.store.get();
        let node = if prefs.general.node_path.trim().is_empty() {
            self.paths.node()
        } else {
            PathBuf::from(prefs.general.node_path.trim())
        };
        let values = prefs
            .plugins
            .values
            .get(self.plugins[i].id())
            .cloned()
            .unwrap_or_default();
        let data_dir = self.paths.plugin_data(self.plugins[i].id());
        self.plugins[i].start(&node, &values, &data_dir);
    }

    /// Turn a plugin on or off, and remember the choice.
    pub(super) fn set_plugin_enabled(&mut self, id: &str, on: bool) {
        let id = id.to_string();
        self.store.update(|p| {
            p.plugins.enabled.retain(|x| *x != id);
            if on {
                p.plugins.enabled.push(id.clone());
            }
        });
    }

    /// Delete a stopped plugin's folder. Its settings stay, in case it is installed again.
    pub(super) fn delete_plugin(&mut self, id: &str) {
        let Some(i) = self.plugins.iter().position(|p| p.id() == id) else {
            return;
        };
        if self.plugins[i].is_running() {
            return self.notify("Turn the plugin off first".into());
        }
        let name = self.plugins[i].installed.manifest.name.clone();
        let dir = self.plugins[i].installed.dir.clone();
        // Only ever a folder directly inside MixerCraft's own Plugins folder.
        if dir.parent() != Some(self.paths.plugins.as_path()) {
            return self.notify(format!("“{name}” is not in the Plugins folder"));
        }
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            return self.notify(crate::problem::report(
                &format!("Couldn't delete “{name}”"),
                e,
            ));
        }
        crate::log_info!("Deleted the plugin {id}");
        self.set_plugin_enabled(id, false);
        self.reload_plugins();
        self.notify(format!("Deleted “{name}”"));
    }

    /// Ask before deleting a plugin.
    pub(super) fn confirm_plugin_delete_modal(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.confirm_plugin_delete.clone() else {
            return;
        };
        let Some(p) = self.plugins.iter().find(|p| p.id() == id) else {
            self.confirm_plugin_delete = None;
            return;
        };
        let name = p.installed.manifest.name.clone();
        let pal = self.style.palette.clone();
        let (mut confirmed, mut cancelled) = (false, false);
        let modal =
            egui::Modal::new(ui.make_persistent_id("confirm_plugin_delete")).show(ui.ctx(), |ui| {
                ui.set_width(380.0);
                ui.heading("Delete this plugin?");
                ui.add_space(6.0);
                ui.label(format!("“{name}” will be removed from the Plugins folder."));
                ui.label(
                    RichText::new(
                        "Its settings are kept, so they are there if you install it again.",
                    )
                    .small()
                    .color(pal.muted),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let delete = egui::Button::new(RichText::new("Delete").color(pal.on_accent))
                        .fill(pal.bad);
                    confirmed = ui.add(delete).clicked();
                    cancelled = ui.button("Cancel").clicked();
                });
            });
        if confirmed {
            self.confirm_plugin_delete = None;
            self.delete_plugin(&id);
        } else if cancelled || modal.should_close() {
            self.confirm_plugin_delete = None;
        }
    }

    /// Handle a file dropped on the window.
    pub(super) fn install_dropped(&mut self, path: &Path) {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "json" => self.import_profile_file(path),
            "mc" | "midimixerplugin" => self.install_plugin_file(path),
            _ => self.notify("MixerCraft can't use that file. Drop a profile (.json) or a MIDI Mixer plugin (.mc or .midiMixerPlugin).".into()),
        }
    }

    /// Install a `.mc` or `.midiMixerPlugin` file into the Plugins folder.
    pub(super) fn install_plugin_file(&mut self, path: &Path) {
        crate::log_info!("Installing a plugin from {}", path.display());
        match mixercraft_plugin_host::package::install_package_for(
            path,
            &self.paths.plugins,
            Some(env!("CARGO_PKG_VERSION")),
        ) {
            Ok(p) => {
                self.notify(format!("Installed plugin {}", p.manifest.name));
                self.reload_plugins();
            }
            Err(e) => self.notify(crate::problem::report("Couldn't install plugin", e)),
        }
    }

    /// The plugin with this id.
    pub(super) fn plugin_mut(&mut self, id: &str) -> Option<&mut PluginEntry> {
        self.plugins.iter_mut().find(|p| p.id() == id)
    }

    /// Draw the Plugins page.
    pub(super) fn plugins_page(&mut self, ui: &mut egui::Ui) {
        let Some(i) = self
            .plugins
            .len()
            .checked_sub(1)
            .map(|last| self.plugin_sel.min(last))
        else {
            ui.heading("Plugins");
            ui.label("Plugins from MIDI Mixer work here unmodified. Drop a .mc or .midiMixerPlugin file on this window, or enable MIDI Mixer's plugin folder in Settings.");
            if diag::safe_mode() {
                ui.label(
                    RichText::new("Safe mode is on: plugins are not loaded.")
                        .color(Color32::from_rgb(240, 180, 80)),
                );
            }
            return;
        };
        let (name, id, running, state) = {
            let p = &self.plugins[i];
            (
                p.installed.manifest.name.clone(),
                p.id().to_string(),
                p.is_running(),
                p.state.clone(),
            )
        };
        ui.horizontal(|ui| {
            ui.heading(&name);
            match &state {
                RunState::Running => badge(ui, "ON", Color32::from_rgb(30, 150, 100)),
                // The reason is in the plugin's log.
                RunState::Failed(_) => badge(ui, "PROBLEM", Color32::from_rgb(200, 70, 60)),
                RunState::Stopped => badge(ui, "OFF", Color32::from_gray(110)),
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if running {
                    if ui.button("Turn off").clicked() {
                        self.plugins[i].stop();
                        self.set_plugin_enabled(&id, false);
                    }
                } else if ui.button("Turn on").clicked() {
                    self.start_plugin(i);
                    self.set_plugin_enabled(&id, true);
                }
                if ui
                    .add_enabled(!running, egui::Button::new("Delete…"))
                    .on_hover_text("Remove this plugin from MixerCraft")
                    .on_disabled_hover_text("Turn the plugin off first")
                    .clicked()
                {
                    self.confirm_plugin_delete = Some(id.clone());
                }
            });
        });
        ui.separator();
        {
            let p = &self.plugins[i];
            ui.horizontal(|ui| {
                ui.label(format!("Memory: {:.0} MB", p.stats.ram_kb / 1024.0));
                ui.separator();
                ui.label(format!("Processor: {:.1}%", p.stats.cpu_percent));
                ui.separator();
                ui.label(format!(
                    "Running for: {}",
                    p.started.map_or("–".into(), |t| fmt_duration(t.elapsed()))
                ));
                ui.separator();
                ui.label(format!(
                    "v{} by {}",
                    p.installed.manifest.version, p.installed.manifest.author
                ));
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.plugin_tab, PluginTab::Info, "Info");
            ui.selectable_value(&mut self.plugin_tab, PluginTab::Settings, "Settings");
            // The plugin's own screens, one tab each.
            let screens: Vec<(String, String)> = self.plugins[i]
                .screens
                .iter()
                .map(|(id, s)| (id.clone(), s.title.clone()))
                .collect();
            for (sid, title) in &screens {
                let on = self.plugin_tab == PluginTab::Screen && self.plugin_screen == *sid;
                if ui.selectable_label(on, title).clicked() {
                    self.plugin_tab = PluginTab::Screen;
                    self.plugin_screen = sid.clone();
                }
            }
            ui.selectable_value(&mut self.plugin_tab, PluginTab::Log, "Log");
        });
        ui.separator();
        match self.plugin_tab {
            PluginTab::Info => {
                egui::ScrollArea::vertical().show(ui, |ui| match &self.plugins[i].page {
                    Some(md) => {
                        let pal = self.style.palette.clone();
                        // Parsed once per page text, not every frame.
                        let blocks = self
                            .page_cache
                            .entry(md.clone())
                            .or_insert_with(|| crate::markdown::parse(md));
                        crate::markdown::show(ui, blocks, &pal);
                    }
                    None => {
                        ui.label(RichText::new("This plugin has no PAGE.md or README.md.").weak());
                    }
                });
            }
            PluginTab::Settings => {
                egui::ScrollArea::both()
                    .id_salt("plugin_settings_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.plugin_settings(ui, i));
            }
            PluginTab::Screen => {
                let pal = self.style.palette.clone();
                let sid = self.plugin_screen.clone();
                let mut done = crate::screen_ui::Done::default();
                let mut channels = self.plugins[i].strip_channels();
                let chosen = self.store.get().mixer.colours.clone();
                let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
                let plugin = self.plugins[i].id().to_string();
                for (id, c) in &mut channels {
                    let leaf = Target::Plugin {
                        plugin_id: plugin.clone(),
                        assignment_id: id.clone(),
                    };
                    c.colours = crate::screen_ui::StripLights {
                        active: rgb(chosen.assigned),
                        muted: rgb(chosen.muted),
                        soloed: rgb(chosen.solo),
                    };
                    c.soloed = self.is_heard_by_solo(&leaf);
                    c.silenced = self.is_muted_by_solo(&leaf);
                }
                match self.plugins[i].screens.get_mut(&sid) {
                    Some(state) => {
                        egui::ScrollArea::both()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                done = crate::screen_ui::show(ui, state, &pal, &channels);
                            });
                    }
                    None => {
                        ui.label(
                            RichText::new(
                                "This screen is gone. The plugin removes it when it isn't needed (or isn't running).",
                            )
                            .color(pal.muted),
                        );
                        self.plugin_tab = PluginTab::Info;
                    }
                }
                for (element, value) in done.events {
                    self.plugins[i].send_screen_event(&sid, &element, value);
                }
                for event in done.channels {
                    match event {
                        ChannelEvent::Volume(id, volume) => {
                            self.plugins[i].send_volume(&id, volume);
                        }
                        ChannelEvent::Mute(id) => self.plugins[i].press(&id, ButtonKind::Mute),
                        ChannelEvent::Solo(id) => {
                            let plugin = self.plugins[i].id().to_string();
                            if let Err(e) = self.toggle_plugin_solo(&plugin, &id) {
                                self.notify(e);
                            }
                        }
                    }
                }
            }
            PluginTab::Log => {
                egui::ScrollArea::both()
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (level, msg) in &self.plugins[i].logs {
                            let color = match level.as_str() {
                                "error" => Color32::from_rgb(230, 100, 90),
                                "warn" => Color32::from_rgb(240, 180, 80),
                                _ => ui.visuals().text_color(),
                            };
                            ui.label(
                                RichText::new(format!("[{level}] {msg}"))
                                    .monospace()
                                    .color(color),
                            );
                        }
                    });
            }
        }
    }

    /// The Settings tab of one plugin, built from the settings it declares.
    pub(super) fn plugin_settings(&mut self, ui: &mut egui::Ui, i: usize) {
        let id = self.plugins[i].id().to_string();
        let defs: Vec<_> = self.plugins[i]
            .installed
            .manifest
            .settings
            .iter()
            .map(|(k, d)| (k.clone(), d.clone()))
            .collect();
        if defs.is_empty() {
            ui.label(RichText::new("This plugin has no settings.").weak());
            return;
        }
        let saved = self
            .store
            .get()
            .plugins
            .values
            .get(&id)
            .cloned()
            .unwrap_or_default();
        let mut edits: Vec<(String, String)> = Vec::new();
        let mut pressed: Option<String> = None;
        for (key, def) in &defs {
            let fallback = def
                .fallback
                .as_ref()
                .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
                .unwrap_or_default();
            let mut text = saved.get(key).cloned().unwrap_or_default();
            ui.horizontal(|ui| {
                if def.kind != SettingKind::Button {
                    ui.add_sized([200.0, 20.0], egui::Label::new(&def.label));
                }
                match def.kind {
                    SettingKind::Text | SettingKind::Password => {
                        let edit = egui::TextEdit::singleline(&mut text)
                            .hint_text(&fallback)
                            .password(def.kind == SettingKind::Password)
                            .desired_width(320.0);
                        if ui.add(edit).changed() {
                            edits.push((key.clone(), text.clone()));
                        }
                    }
                    SettingKind::Status => {
                        let shown = self.plugins[i]
                            .status_text
                            .get(key)
                            .cloned()
                            .unwrap_or(fallback.clone());
                        ui.label(shown);
                    }
                    SettingKind::Button => {
                        if ui
                            .add_enabled(
                                self.plugins[i].is_running(),
                                egui::Button::new(&def.label),
                            )
                            .clicked()
                        {
                            pressed = Some(key.clone());
                        }
                    }
                    SettingKind::Toggle => {
                        let mut on = saved.get(key).map_or(fallback == "true", |v| v == "true");
                        if crate::widgets::toggle(ui, &mut on, "").changed() {
                            edits.push((key.clone(), on.to_string()));
                        }
                    }
                    SettingKind::Integer | SettingKind::Slider => {
                        let (lo, hi) = (def.min.unwrap_or(0.0), def.max.unwrap_or(100.0));
                        let mut n: f64 = saved
                            .get(key)
                            .and_then(|v| v.parse().ok())
                            .or_else(|| fallback.parse().ok())
                            .unwrap_or(lo);
                        let changed = if def.kind == SettingKind::Slider {
                            ui.add(egui::Slider::new(&mut n, lo..=hi)).changed()
                        } else {
                            ui.add(egui::DragValue::new(&mut n).range(lo..=hi))
                                .changed()
                        };
                        if changed {
                            edits.push((key.clone(), n.to_string()));
                        }
                    }
                }
            });
        }
        if let Some(k) = pressed {
            self.plugins[i].settings_button(&k);
        }
        if !edits.is_empty() {
            if self.plugins[i].is_running() {
                self.plugins[i].settings_changed = true;
            }
            self.store.update(|p| {
                let m = p.plugins.values.entry(id.clone()).or_default();
                for (k, v) in edits {
                    m.insert(k, v);
                }
            });
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new("Changes take effect the next time the plugin starts.")
                .small()
                .weak(),
        );
        if self.plugins[i].settings_changed
            && self.plugins[i].is_running()
            && ui.button("Restart plugin now").clicked()
        {
            self.plugins[i].stop();
            self.start_plugin(i);
        }
    }
}
