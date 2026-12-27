//! The Settings page and its tabs.

use super::*;
use crate::prefs::SoloMode;

impl MixerCraft {
    /// Draw the Settings page.
    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        ui.heading("Settings");
        ui.horizontal(|ui| {
            for (tab, label) in [
                (SettingsTab::General, "General"),
                (SettingsTab::Soundboard, "Soundboard"),
                (SettingsTab::Logging, "Logs"),
                (SettingsTab::Diagnostics, "Troubleshooting"),
            ] {
                if ui
                    .add(egui::Button::selectable(self.settings_tab == tab, label))
                    .clicked()
                {
                    self.settings_tab = tab;
                }
            }
        });
        ui.separator();
        // Content wraps at the width of the window; if the window is narrower than a page can be
        // squeezed, it scrolls sideways instead of being cut off.
        let width = ui.available_width().max(520.0) - 16.0;
        egui::ScrollArea::both()
            .id_salt(("settings_scroll", self.settings_tab as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(width);
                match self.settings_tab {
                    SettingsTab::General => self.general_settings(ui, &pal),
                    SettingsTab::Soundboard => self.sound_settings(ui, &pal),
                    SettingsTab::Logging => self.logging_settings(ui, &pal),
                    SettingsTab::Diagnostics => self.diagnostics(ui),
                }
            });
    }

    /// The Soundboard tab: the virtual microphone.
    pub(super) fn sound_settings(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let devices = |flow: Flow| -> Vec<(String, bool)> {
            self.devices
                .iter()
                .filter(|d| d.flow == flow)
                .map(|d| (d.name.clone(), d.is_default))
                .collect()
        };
        let (inputs, outputs) = (devices(Flow::Input), devices(Flow::Output));
        let before = self.store.get().sound.clone();
        let mut p = before.clone();
        let mut get_cable = false;
        card(ui, pal, "Virtual microphone", |ui| {
            ui.label(RichText::new("Sends your microphone and your soundboard into a virtual cable, so people in Discord, a game or a meeting hear both. Sounds still play on your speakers or headphones too.").small().color(pal.muted));
            egui::Grid::new("virtual_mic")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Virtual cable");
                    egui::ComboBox::from_id_salt("cable")
                        .icon(crate::widgets::chevron)
                        .selected_text(if p.cable.is_empty() {
                            "Off".to_string()
                        } else {
                            p.cable.clone()
                        })
                        .width(340.0)
                        .truncate()
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut p.cable, String::new(), "Off");
                            for (n, _) in &outputs {
                                ui.selectable_value(&mut p.cable, n.clone(), n);
                            }
                        });
                    ui.end_row();
                    ui.label("Microphone");
                    egui::ComboBox::from_id_salt("cable_mic")
                        .icon(crate::widgets::chevron)
                        .selected_text(if p.mic.is_empty() {
                            "Default microphone".to_string()
                        } else {
                            p.mic.clone()
                        })
                        .width(340.0)
                        .truncate()
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut p.mic, String::new(), "Default microphone");
                            for (n, _) in &inputs {
                                ui.selectable_value(&mut p.mic, n.clone(), n);
                            }
                        });
                    ui.end_row();
                    ui.label("Include my microphone");
                    crate::widgets::toggle(ui, &mut p.mic_on, "");
                    ui.end_row();
                    ui.label("Microphone level");
                    ui.horizontal(|ui| {
                        crate::widgets::slider(ui, &mut p.mic_gain, 0.0..=2.0, 260.0);
                        ui.label(format!("{:.0}%", p.mic_gain * 100.0));
                    });
                    ui.end_row();
                });
            let mic_name = if p.mic.is_empty() {
                inputs
                    .iter()
                    .find(|d| d.1)
                    .map(|d| d.0.clone())
                    .unwrap_or_default()
            } else {
                p.mic.clone()
            };
            if !p.cable.is_empty() && p.mic_on && mic_name.to_lowercase().contains("cable") {
                ui.label(RichText::new("The microphone chosen is itself a virtual cable, which would feed back into itself. Pick your real microphone.").color(pal.warn));
            }
            ui.add_space(4.0);
            ui.label(RichText::new("Setting up: 1. Install a virtual cable, for example VB-CABLE (free, donations welcome). 2. Choose its \"CABLE Input\" above. 3. In Discord (Voice & Video), set the input device to \"CABLE Output\". If your sounds come through faint or cut off, turn off Discord's noise suppression.").small().color(pal.muted));
            if ui.button("Get VB-CABLE").clicked() {
                get_cable = true;
            }
        });
        if get_cable {
            crate::online::open_url("https://vb-audio.com/Cable/");
        }
        if p != before {
            self.store.update(|all| all.sound = p);
        }
    }

    /// The General tab.
    pub(super) fn general_settings(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        self.update_settings(ui, pal);
        card(ui, pal, "Shortcut", |ui| {
            let there = crate::shortcuts::in_start_menu();
            let mut outcome = None;
            ui.horizontal(|ui| {
                if ui.button("Add to Start menu").clicked() {
                    outcome = Some((crate::shortcuts::add(), "Added to the Start menu"));
                }
                if there && ui.button("Remove from Start menu").clicked() {
                    outcome = Some((crate::shortcuts::remove(), "Removed from the Start menu"));
                }
            });
            note(
                ui,
                pal,
                if there {
                    "MixerCraft is in your Start menu. If you move its folder, add it again."
                } else {
                    "Find MixerCraft by opening Start and typing its name."
                },
            );
            match outcome {
                Some((Ok(()), done)) => self.notify(done.into()),
                Some((Err(e), _)) => self.notify(e),
                None => {}
            }
        });

        card(ui, pal, "Folders", |ui| {
            ui.label(RichText::new("Everything MixerCraft saves is kept in its own folder, so you can move that folder, even to another computer.").small().color(pal.muted));
            let rows = [
                ("Settings", self.paths.settings.clone()),
                ("Profiles", self.paths.profiles.clone()),
                ("Plugins", self.paths.plugins.clone()),
                ("Themes", self.paths.themes.clone()),
                ("Sounds", self.paths.sounds.clone()),
                ("Recordings", self.paths.sounds.join("Recordings")),
                ("Logs", self.paths.logs.clone()),
            ];
            egui::Grid::new("folders")
                .num_columns(3)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    for (label, path) in &rows {
                        ui.label(*label);
                        ui.label(
                            RichText::new(path.display().to_string())
                                .small()
                                .color(pal.muted),
                        );
                        if ui.button("Open").clicked() {
                            // Recordings only exists once something has been recorded.
                            let _ = std::fs::create_dir_all(path);
                            open_folder(path);
                        }
                        ui.end_row();
                    }
                });
        });

        card(ui, pal, "Plugins", |ui| {
            let mut node = self.store.get().general.node_path.clone();
            ui.horizontal(|ui| {
                ui.label("Node.js");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut node)
                            .hint_text(format!("{} (bundled)", self.paths.node().display()))
                            .desired_width(360.0),
                    )
                    .changed()
                {
                    self.store.update(|p| p.general.node_path = node.clone());
                }
            });
            ui.label(RichText::new("Leave empty to use the bundled Node.js (or one on your PATH if it was removed).").small().color(pal.muted));
            ui.add_space(8.0);
            ui.label(RichText::new("Plugins from MIDI Mixer").strong());
            ui.label(RichText::new("If you used MIDI Mixer, the plugins you installed there can be copied into MixerCraft's Plugins folder so they work here too. MIDI Mixer's own folder is not changed, and you are shown what will be copied before anything happens.").small().color(pal.muted));
            if ui.button("Import from MIDI Mixer…").clicked() {
                match self.scan_midi_mixer_plugins() {
                    Some(list) => self.mm_import = Some(list),
                    None => self
                        .notify("MIDI Mixer's plugin folder was not found on this computer".into()),
                }
            }
        });

        card(ui, pal, "MIDI controller", |ui| {
            let mut on = self.store.get().general.without_midi;
            if crate::widgets::toggle(ui, &mut on, "Use without a MIDI device").changed() {
                self.store.update(|p| p.general.without_midi = on);
            }
            note(
                ui,
                pal,
                "Hides the warning when no controller is found. Some things need a controller, such as recording. A controller still connects by itself when you plug it in.",
            );
        });
        card(ui, pal, "Solo", |ui| self.solo_settings(ui, pal));
        card(ui, pal, "Mixer colours", |ui| self.colour_settings(ui, pal));
        card(ui, pal, "Scribble strips", |ui| {
            self.scribble_settings(ui, pal)
        });
        card(ui, pal, "Window and tray", |ui| self.window_settings(ui));
        card(ui, pal, "On-screen display", |ui| self.osd_settings(ui));
        card(ui, pal, "Appearance", |ui| self.appearance_settings(ui));
    }

    /// What a second Solo does.
    pub(super) fn solo_settings(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let mut mode = self.store.get().mixer.solo_mode;
        let before = mode;
        note(
            ui,
            pal,
            "Solo (the S button) mutes everything else so you hear one thing. Choose what happens when you press S on a second one.",
        );
        for (value, label, help) in [
            (
                SoloMode::Move,
                "Move the solo to it",
                "Only the newest one is heard. Press its lit S again to put everything back.",
            ),
            (
                SoloMode::Add,
                "Add it to the solo",
                "Every one you press is heard. Press a lit S to drop that one; dropping the last puts everything back.",
            ),
        ] {
            ui.radio_value(&mut mode, value, label).on_hover_text(help);
            ui.indent(label, |ui| note(ui, pal, help));
        }
        note(
            ui,
            pal,
            "Either way, anything you had muted yourself is still muted afterwards. Apps, microphones, speakers, lights and each plugin's channels are soloed separately.",
        );
        if mode != before {
            // A solo made the old way would not follow the new rules.
            if let Err(e) = self.end_solo() {
                self.notify(e);
            }
            self.store.update(|p| p.mixer.solo_mode = mode);
        }
    }

    /// The colours of the strip lights and outlines.
    pub(super) fn colour_settings(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let mut c = self.store.get().mixer.colours.clone();
        let before = c.clone();
        note(
            ui,
            pal,
            "The colours of the channel strips. Pick a colour, or type a hex code or red, green and blue numbers. A channel's top light is black while it has nothing running, or while something else is soloed. Scribble strips (below) have their own colour for each channel.",
        );
        egui::Grid::new("strip_colours")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                for (label, value) in [
                    ("Active Channel", &mut c.assigned),
                    ("Muted channel", &mut c.muted),
                    ("Locked channel", &mut c.locked),
                    ("Soloed channel", &mut c.solo),
                ] {
                    ui.label(label);
                    crate::colour::rgb_edit(ui, label, value);
                    ui.end_row();
                }
            });
        if ui.button("Reset colours").clicked() {
            c = crate::prefs::StripColours::default();
        }
        if c != before {
            self.scribble.invalidate();
            self.store.update(|p| p.mixer.colours = c);
        }
    }

    /// Names and colours on the displays above a controller's faders, for this profile.
    pub(super) fn scribble_settings(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let id = self.engine.profile().id.clone();
        let guess = mixercraft_core::scribble::ScribbleConfig::guess(&self.engine.profile().name);
        let stored = self.store.get().mixer.scribble.contains_key(&id);
        let mut c = self.scribble_config();
        let before = c.clone();
        note(
            ui,
            pal,
            "Controllers with a small display above each fader (Behringer X-Touch and X-Touch Extender, X32 Producer, iCON QCon and Platform, Mackie Control units) can show each channel's name, volume and colour. They need to be in Mackie Control mode, and MixerCraft needs the controller's MIDI output (see the Profiles page). This is saved separately for each profile, so a profile added later can be switched on here too.",
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("Profile: {}", self.engine.profile().name)).color(pal.muted),
        );
        crate::widgets::toggle(
            ui,
            &mut c.enabled,
            "Show channel names on this controller's scribble strips",
        );
        ui.add_enabled_ui(c.enabled, |ui| {
            ui.horizontal(|ui| {
                ui.label("Controller");
                egui::ComboBox::from_id_salt("scribble_dev")
                    .icon(crate::widgets::chevron)
                    .selected_text(if c.device == 0x15 {
                        "Extender (second unit)"
                    } else {
                        "Main unit"
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.device, 0x14, "Main unit");
                        ui.selectable_value(&mut c.device, 0x15, "Extender (second unit)");
                    });
                ui.label("Strips");
                ui.add(egui::DragValue::new(&mut c.strips).range(1..=8));
            });
            crate::widgets::toggle(
                ui,
                &mut c.colours,
                "Colour the strips (X-Touch and X-Touch Extender)",
            );
            crate::widgets::toggle(ui, &mut c.show_volume, "Show the volume on the second line");
        });
        if c.enabled && c.colours {
            self.strip_colour_choices(ui, pal, usize::from(c.strips));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(stored, egui::Button::new("Use the detected settings"))
                .on_hover_text("Forget the choices above and go back to what MixerCraft guesses from the profile's name")
                .clicked()
            {
                c = guess;
                self.store.update(|p| {
                    p.mixer.scribble.remove(&id);
                });
                self.scribble.invalidate();
            }
        });
        if c != before {
            self.scribble.invalidate();
            self.store.update(|p| {
                p.mixer.scribble.insert(id, c);
            });
        }
    }

    /// The colour of each channel's scribble strip, from the few the displays can show.
    fn strip_colour_choices(&mut self, ui: &mut egui::Ui, pal: &Palette, strips: usize) {
        use mixercraft_core::scribble::COLOURS;
        const FOLLOW: &str = "Same as Active Channel";
        ui.add_space(4.0);
        note(
            ui,
            pal,
            "The colour of each channel's strip. It stays the same whatever the channel is doing.",
        );
        let count = self.engine.profile().groups.len().min(strips);
        egui::Grid::new("scribble_colours")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                for g in 0..count {
                    let key = self.group_key(g);
                    let before = self.store.get().mixer.strip_colours.get(&key).copied();
                    let mut chosen = before;
                    ui.label(format!("{}. {}", g + 1, self.label_of(g)));
                    let name = chosen
                        .and_then(|n| COLOURS.get(usize::from(n).wrapping_sub(1)))
                        .map_or(FOLLOW, |c| c.0);
                    egui::ComboBox::from_id_salt(("scribble_colour", g))
                        .icon(crate::widgets::chevron)
                        .selected_text(name)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut chosen, None, FOLLOW);
                            for (number, (name, _)) in (1..).zip(COLOURS) {
                                ui.selectable_value(&mut chosen, Some(number), name);
                            }
                        });
                    ui.end_row();
                    if chosen != before {
                        self.store.update(|p| {
                            match chosen {
                                Some(n) => p.mixer.strip_colours.insert(key, n),
                                None => p.mixer.strip_colours.remove(&key),
                            };
                        });
                        self.scribble.invalidate();
                    }
                }
            });
    }

    /// The Logs tab.
    pub(super) fn logging_settings(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        use crate::logger::{self, Level, Which};
        let mut l = self.store.get().logging.clone();
        let before = l.clone();

        card(ui, pal, "Activity log", |ui| {
            crate::widgets::toggle(ui, &mut l.enabled, "Keep a log of what MixerCraft does");
            ui.label(
                RichText::new(
                    "Written to Logs\\MixerCraft.log. It records what the program is doing: starting up, \
                     the devices it found, profiles loaded, plugins started and stopped, and anything \
                     that went wrong. It does not record your audio or anything you type. If you ask for \
                     help, this is the file to send.",
                )
                .small()
                .color(pal.muted),
            );
            ui.add_space(6.0);
            ui.add_enabled_ui(l.enabled, |ui| {
                ui.label(RichText::new("How much to write").strong());
                let cur = Level::from_id(&l.level);
                ui.spacing_mut().item_spacing.y = 2.0;
                for lvl in Level::ALL {
                    ui.horizontal_top(|ui| {
                        if ui.radio(cur == lvl, lvl.label()).clicked() {
                            l.level = lvl.id().into();
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        let help = RichText::new(lvl.describe()).small().color(pal.muted);
                        ui.add(egui::Label::new(help).wrap());
                    });
                }
            });
        });

        card(ui, pal, "MIDI message log", |ui| {
            crate::widgets::toggle(ui, &mut l.midi, "Record every MIDI message");
            ui.label(
                RichText::new(
                    "Written to Logs\\MixerCraft-MIDI.log: each message your controller sends, what \
                     MixerCraft matched it to, and each light update it sends back. Switched off by \
                     default because a moving fader writes a lot. (The live list under Troubleshooting shows \
                     the same thing on screen without writing a file.)",
                )
                .small()
                .color(pal.muted),
            );
        });

        if l != before {
            logger::configure(l.enabled, Level::from_id(&l.level), l.midi);
            crate::log_info!(
                "Logging changed: activity log {}, level {}, MIDI log {}",
                if l.enabled { "on" } else { "off" },
                l.level,
                if l.midi { "on" } else { "off" }
            );
            self.store.update(|p| p.logging = l);
            self.log_text = None;
        }

        card(ui, pal, "View a log", |ui| {
            ui.horizontal(|ui| {
                for (w, label) in [
                    (Which::General, "Activity"),
                    (Which::Midi, "MIDI messages"),
                    (Which::Crash, "Crash reports"),
                ] {
                    if ui
                        .add(egui::Button::selectable(self.log_view == w, label))
                        .clicked()
                    {
                        self.log_view = w;
                        self.log_text = None;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Open folder").clicked() {
                        open_folder(&self.paths.logs);
                    }
                    if ui.button("Clear").on_hover_text("Empty this log").clicked() {
                        logger::clear(self.log_view);
                        self.log_text = None;
                    }
                    if ui.button("Refresh").clicked() {
                        self.log_text = None;
                    }
                });
            });
            if self
                .log_text
                .as_ref()
                .is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(2))
            {
                self.log_text = Some((Instant::now(), logger::tail(self.log_view, 300)));
            }
            let text = self.log_text.as_ref().map_or("", |(_, t)| t.as_str());
            ui.label(
                RichText::new(
                    logger::path(self.log_view).map_or(String::new(), |p| p.display().to_string()),
                )
                .small()
                .color(pal.faint),
            );
            egui::ScrollArea::both()
                .id_salt("log_view")
                .max_height((ui.ctx().content_rect().height() - 260.0).clamp(160.0, 640.0))
                .stick_to_bottom(true)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if text.is_empty() {
                        ui.label(
                            RichText::new(match self.log_view {
                                Which::General => {
                                    "Nothing logged yet (or the activity log is off)."
                                }
                                Which::Midi => "Nothing logged yet (or the MIDI log is off).",
                                Which::Crash => "No crashes have been recorded. Good.",
                            })
                            .color(pal.muted),
                        );
                    } else {
                        ui.add(egui::Label::new(RichText::new(text).monospace().small()).extend());
                    }
                });
        });
    }

    /// Theme choice and the custom theme maker.
    pub(super) fn appearance_settings(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        let mut a = self.store.get().appearance.clone();
        let before = a.clone();

        ui.horizontal(|ui| {
            ui.label("Mode");
            for (value, label) in [("system", "System"), ("light", "Light"), ("dark", "Dark")] {
                if ui
                    .add(egui::Button::selectable(a.mode == value, label))
                    .clicked()
                {
                    a.mode = value.to_string();
                }
            }
        });
        crate::widgets::toggle(
            ui,
            &mut a.follow_suite,
            "Follow the ArtCraft suite theme (shared with other ArtCraft apps)",
        );

        ui.add_enabled_ui(!a.follow_suite, |ui| {
            ui.horizontal(|ui| {
                ui.label("Theme");
                let current = self
                    .style
                    .library()
                    .iter()
                    .find(|t| t.id == a.theme)
                    .map_or(a.theme.clone(), |t| t.name.clone());
                egui::ComboBox::from_id_salt("theme_pick")
                    .icon(crate::widgets::chevron)
                    .width(260.0)
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        let (builtin, custom): (Vec<_>, Vec<_>) = self
                            .style
                            .library()
                            .iter()
                            .cloned()
                            .partition(|t| !t.custom);
                        for t in builtin {
                            ui.selectable_value(&mut a.theme, t.id.clone(), t.name);
                        }
                        if !custom.is_empty() {
                            ui.separator();
                            ui.label(RichText::new("My themes").small().color(pal.muted));
                            for t in custom {
                                ui.selectable_value(&mut a.theme, t.id.clone(), t.name);
                            }
                        }
                    });
                let is_custom = self
                    .style
                    .library()
                    .iter()
                    .any(|t| t.id == a.theme && t.custom);
                if is_custom
                    && ui
                        .button("Delete")
                        .on_hover_text("Delete this custom theme")
                        .clicked()
                {
                    self.confirm_theme_delete = Some(a.theme.clone());
                }
            });
        });
        if a.follow_suite {
            ui.label(
                RichText::new(
                    "The theme and light/dark choice come from the shared ArtCraft theme settings.",
                )
                .small()
                .color(pal.muted),
            );
        }

        if let Some(id) = self.confirm_theme_delete.clone() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Delete this custom theme?").color(pal.warn));
                if ui
                    .add(
                        egui::Button::new(RichText::new("Yes, delete").color(pal.on_accent))
                            .fill(pal.bad),
                    )
                    .clicked()
                {
                    match self.style.delete_custom(&id) {
                        Ok(()) => {
                            if a.theme == id {
                                a.theme = crate::style::DEFAULT_THEME.into();
                            }
                        }
                        Err(e) => {
                            self.toast = Some((
                                crate::problem::report("Couldn't delete the theme", e),
                                Instant::now(),
                            ))
                        }
                    }
                    self.confirm_theme_delete = None;
                }
                if ui.button("Cancel").clicked() {
                    self.confirm_theme_delete = None;
                }
            });
        }

        ui.add_space(6.0);
        egui::CollapsingHeader::new("Create a custom theme").id_salt("custom_theme").show(ui, |ui| {
            ui.label(RichText::new("Pick two colours; the light and dark versions and all other colours are worked out for you. The theme is saved in the Themes folder.").small().color(pal.muted));
            ui.horizontal(|ui| {
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut self.new_theme_name).desired_width(200.0));
                ui.label("Accent");
                crate::colour::color32_edit(ui, "theme_accent", &mut self.new_theme_accent);
                ui.label("Background");
                crate::colour::color32_edit(ui, "theme_neutral", &mut self.new_theme_neutral);
                if ui.button("Create and use").clicked() {
                    match self.style.create_custom(&self.new_theme_name, self.new_theme_accent, self.new_theme_neutral) {
                        Ok(id) => {
                            a.theme = id;
                            a.follow_suite = false;
                            self.new_theme_name.clear();
                        }
                        Err(e) => self.toast = Some((crate::problem::report("Couldn't create the theme", e), Instant::now())),
                    }
                }
            });
        });
        ui.label(
            RichText::new(format!("In use: {}", self.style.theme_name))
                .small()
                .color(pal.muted),
        );

        if a != before {
            self.style.set_appearance(&a);
            self.store.update(|p| p.appearance = a);
        }
    }

    /// Everything needed to answer "why does nothing happen?" without a debugger.
    pub(super) fn diagnostics(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        if diag::safe_mode() {
            ui.label(
                RichText::new(
                    "Safe mode is on: MixerCraft is using pretend audio, with no controller and no plugins.",
                )
                .color(pal.warn),
            );
        }
        let state_line = |ui: &mut egui::Ui, what: &str, st: &ConnState| {
            let (txt, col) = match st {
                ConnState::Open(n) => (format!("connected to “{n}”"), pal.good),
                ConnState::NoDevice(w) if w.is_empty() => {
                    ("no port selected".to_string(), pal.warn)
                }
                ConnState::NoDevice(w) => (format!("“{w}” not found"), pal.warn),
                ConnState::Failed(n, _) => (format!("Couldn't open “{n}”"), pal.bad),
            };
            ui.horizontal(|ui| {
                ui.label(what);
                ui.label(RichText::new(txt).color(col));
            });
        };
        state_line(ui, "MIDI input:", &self.midi_in_state.clone());
        state_line(ui, "MIDI output (lights):", &self.midi_out_state.clone());
        let list = |v: &[String]| {
            if v.is_empty() {
                "none".to_string()
            } else {
                v.join(", ")
            }
        };
        ui.label(
            RichText::new(format!("Inputs found: {}", list(&self.in_ports)))
                .small()
                .color(pal.muted),
        );
        ui.label(
            RichText::new(format!("Outputs found: {}", list(&self.out_ports)))
                .small()
                .color(pal.muted),
        );
        if self.scan_error.is_some() {
            ui.label(RichText::new("Couldn't get the list of MIDI devices").color(pal.bad));
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("What Windows can see").strong());
            if ui.button("Re-check").clicked() {
                *self.probe.lock().expect("probe lock") = None;
                diag::probe_midi_async(self.probe.clone());
            }
        });
        let probe = self.probe.lock().ok().and_then(|p| p.clone());
        match probe {
            None => {
                ui.label(RichText::new("checking…").small().color(pal.muted));
            }
            Some(p) => {
                let join = |v: &[String]| {
                    if v.is_empty() {
                        "none".to_string()
                    } else {
                        v.join(", ")
                    }
                };
                let rt = |r: &Result<Vec<String>, String>| match r {
                    Ok(v) => join(v),
                    Err(_) => "unavailable".to_string(),
                };
                ui.label(
                    RichText::new(format!(
                        "Inputs (the usual Windows way): {}",
                        join(&p.winmm_inputs)
                    ))
                    .small(),
                );
                ui.label(
                    RichText::new(format!(
                        "Outputs (the usual Windows way): {}",
                        join(&p.winmm_outputs)
                    ))
                    .small(),
                );
                ui.label(
                    RichText::new(format!(
                        "Inputs (the newer Windows way): {}",
                        rt(&p.winrt_inputs)
                    ))
                    .small(),
                );
                ui.label(
                    RichText::new(format!(
                        "Outputs (the newer Windows way): {}",
                        rt(&p.winrt_outputs)
                    ))
                    .small(),
                );
                ui.label(RichText::new(p.verdict()).small().color(pal.warn));
            }
        }
        ui.add_space(4.0);
        ui.label(format!(
            "Audio: {} · {} applications, {} devices · focused app: {}",
            self.audio_name,
            self.sessions.len(),
            self.devices.len(),
            self.focused.as_deref().unwrap_or("none yet")
        ));
        if let Some((e, at)) = &self.last_error {
            ui.label(
                RichText::new(format!(
                    "Last audio error ({}s ago): {e}",
                    at.elapsed().as_secs()
                ))
                .color(pal.bad),
            );
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(format!(
                "Signals received: {} this profile uses, {} it doesn't",
                self.mapped_count, self.unmapped_count
            ));
            if ui.button("Clear").clicked() {
                self.monitor.clear();
                self.mapped_count = 0;
                self.unmapped_count = 0;
            }
        });
        if self.unmapped_count > 0 && self.mapped_count == 0 {
            ui.label(
                RichText::new("Your controller is sending signals, but this profile doesn't recognise any of them. The controller is probably set up differently from what the profile expects (for example the X-Touch Mini's Standard and Mackie Control modes differ). Check the controller's mode, or use Detect on Profiles › Controls.")
                    .small()
                    .color(pal.warn),
            );
        }
        if self.monitor.is_empty() {
            ui.label(
                RichText::new("Move a knob or press a button on your device; it will appear here.")
                    .small()
                    .color(pal.faint),
            );
        }
        egui::ScrollArea::vertical()
            .id_salt("monitor")
            .max_height(220.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for line in &self.monitor {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:>4.1}s", line.at.elapsed().as_secs_f32()))
                                .monospace()
                                .small()
                                .color(pal.faint),
                        );
                        ui.label(RichText::new(&line.text).monospace().small());
                        if line.mapped.is_empty() {
                            ui.label(RichText::new("unmapped").small().color(pal.warn));
                        } else {
                            ui.label(
                                RichText::new(format!("› {}", line.mapped.join(", ")))
                                    .small()
                                    .color(pal.good),
                            );
                        }
                    });
                }
            });
    }
}
