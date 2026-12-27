//! The Mixer page: the channel strips and their target pickers.

use super::*;

impl MixerCraft {
    /// How a target is shown: its icon, name and grey note. Unavailable targets stay visible (greyed).
    pub(super) fn entry_for(&self, t: &Target) -> Entry<Target> {
        let e = |label: String, sub: String, kind, exe_path, available| Entry {
            key: t.clone(),
            label,
            sub,
            kind,
            exe_path,
            available,
            extra: Vec::new(),
        };
        match t {
            Target::Multi(list) => {
                // The first member stands in front; the rest add small icons and a "+N".
                let entries: Vec<Entry<Target>> = list.iter().map(|m| self.entry_for(m)).collect();
                let Some(first) = entries.first() else {
                    return self.entry_for(&Target::Unassigned);
                };
                Entry {
                    key: t.clone(),
                    label: format!("{} + {}", first.label, entries.len() - 1),
                    sub: entries
                        .iter()
                        .map(|x| x.label.clone())
                        .collect::<Vec<_>>()
                        .join(", "),
                    kind: first.kind,
                    exe_path: first.exe_path.clone(),
                    available: entries.iter().any(|x| x.available),
                    extra: entries
                        .iter()
                        .skip(1)
                        .map(|x| (x.kind, x.label.clone(), x.exe_path.clone()))
                        .collect(),
                }
            }
            Target::Unassigned => e(
                "Unassigned".into(),
                String::new(),
                IconKind::App,
                None,
                true,
            ),
            Target::Focus => e(
                "App in use".into(),
                self.focused
                    .clone()
                    .unwrap_or_else(|| "whichever app you are using".into()),
                IconKind::Focus,
                None,
                true,
            ),
            Target::Master => {
                let name = self
                    .devices
                    .iter()
                    .find(|d| d.flow == Flow::Output && d.is_default)
                    .map_or("default output".to_string(), |d| d.name.clone());
                e("Master volume".into(), name, IconKind::Master, None, true)
            }
            Target::Session(id) => match self.sessions.iter().find(|s| s.id == *id) {
                Some(s) => e(
                    s.name.clone(),
                    s.id.clone(),
                    IconKind::App,
                    s.exe_path.clone(),
                    true,
                ),
                None => e(
                    id.trim_end_matches(".exe").to_string(),
                    id.clone(),
                    IconKind::App,
                    None,
                    false,
                ),
            },
            Target::Device(id) => match self.devices.iter().find(|d| d.id == *id) {
                Some(d) => e(
                    d.name.clone(),
                    if d.is_default {
                        "Default".into()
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
                    "Device".into(),
                    "not connected".into(),
                    IconKind::Output,
                    None,
                    false,
                ),
            },
            Target::Monitor(id) => match self.monitors.get(id) {
                Some(m) => e(
                    m.name.clone(),
                    "brightness".into(),
                    IconKind::Monitor,
                    None,
                    true,
                ),
                None => e(
                    "Monitor".into(),
                    "not connected".into(),
                    IconKind::Monitor,
                    None,
                    false,
                ),
            },
            Target::Plugin {
                plugin_id,
                assignment_id,
            } => match self
                .plugins
                .iter()
                .find(|p| p.id() == plugin_id)
                .and_then(|p| p.assignments.get(assignment_id).map(|a| (p, a)))
            {
                Some((p, a)) => e(
                    a.name.clone(),
                    p.installed.manifest.name.clone(),
                    IconKind::App,
                    None,
                    true,
                ),
                None => e(
                    assignment_id.clone(),
                    plugin_id.clone(),
                    IconKind::App,
                    None,
                    false,
                ),
            },
        }
    }

    /// The picker's list: what to follow, applications making sound, then devices, in sections.
    pub(super) fn picker_sections(&self) -> Vec<Section<Target>> {
        let mut apps: Vec<&SessionInfo> = self.sessions.iter().collect();
        apps.sort_by_key(|s| (s.id == "system sounds", s.name.to_lowercase()));
        let device_entries = |flow: Flow, virt: bool| -> Vec<Entry<Target>> {
            self.devices
                .iter()
                .filter(|d| d.flow == flow && is_virtual_device(&d.name) == virt)
                .map(|d| self.entry_for(&Target::Device(d.id.clone())))
                .collect()
        };
        let mut virtual_cables = device_entries(Flow::Output, true);
        virtual_cables.extend(device_entries(Flow::Input, true));
        let mut sections = vec![Section {
            title: "Changes with what you do".into(),
            places: None,
            entries: vec![
                self.entry_for(&Target::Focus),
                self.entry_for(&Target::Master),
            ],
        }];
        if !virtual_cables.is_empty() {
            sections.push(Section {
                title: "Virtual cables".into(),
                places: None,
                entries: virtual_cables,
            });
        }
        sections.push(Section {
            title: "Apps playing sound".into(),
            places: None,
            entries: apps
                .iter()
                .map(|s| self.entry_for(&Target::Session(s.id.clone())))
                .collect(),
        });
        sections.push(Section {
            title: "Microphones and other inputs".into(),
            places: None,
            entries: device_entries(Flow::Input, false),
        });
        sections.push(Section {
            title: "Speakers and headphones".into(),
            places: None,
            entries: device_entries(Flow::Output, false),
        });
        if !self.monitors.all().is_empty() {
            sections.push(Section {
                title: "Monitor brightness".into(),
                places: None,
                entries: self
                    .monitors
                    .all()
                    .iter()
                    .map(|m| self.entry_for(&Target::Monitor(m.id.clone())))
                    .collect(),
            });
        }
        let mut plugins = Vec::new();
        for p in &self.plugins {
            if !p.assignments.is_empty() {
                let mut ids: Vec<_> = p.assignments.iter().collect();
                ids.sort_by_key(|(_, a)| a.order);
                let entries: Vec<Entry<Target>> = ids
                    .iter()
                    .map(|(id, _)| {
                        self.entry_for(&Target::Plugin {
                            plugin_id: p.id().into(),
                            assignment_id: (*id).clone(),
                        })
                    })
                    .collect();
                let places = p.places(ids.iter().map(|(id, a)| (id.as_str(), a.name.as_str())));
                plugins.push(Section {
                    title: p.installed.manifest.name.clone(),
                    entries,
                    places: Some(places),
                });
            }
        }
        // Anything chosen earlier that isn't running now stays listed, so it can be un-ticked.
        let missing: Vec<Entry<Target>> = self
            .engine
            .target_members_all()
            .into_iter()
            .filter(|t| {
                !sections
                    .iter()
                    .chain(&plugins)
                    .any(|s| s.entries.iter().any(|e| e.key == *t))
            })
            .map(|t| self.entry_for(&t))
            .collect();
        if !missing.is_empty() {
            sections.push(Section {
                title: "Not available now".into(),
                places: None,
                entries: missing,
            });
        }
        sections.extend(plugins);
        sections
    }

    /// The channel's selector. Tick several things to drive them all with one fader. Choosing an
    /// input or output device also makes it the Windows default.
    pub(super) fn target_combo(
        &mut self,
        ui: &mut egui::Ui,
        g: usize,
        width: f32,
        style: PickerStyle,
    ) {
        let target = self.engine.target(g).clone();
        let current = self.entry_for(&target);
        let none = self.entry_for(&Target::Unassigned);
        let sections = self.picker_sections();
        let pal = self.style.palette.clone();
        let selected = target.members();
        let locked = self.is_locked(g);
        if let Some(list) = picker::picker_multi(
            ui,
            ("target", g),
            width,
            style,
            &current,
            &none,
            &selected,
            &sections,
            &pal,
            &mut self.icons,
            !locked,
            false,
        ) {
            // A device that has just been ticked becomes the default one.
            let added: Vec<String> = list
                .iter()
                .filter(|t| !selected.contains(t))
                .filter_map(|t| match t {
                    Target::Device(id) => Some(id.clone()),
                    _ => None,
                })
                .collect();
            for id in added {
                if self.devices.iter().any(|d| d.id == id && !d.is_default)
                    && let Err(e) = self.audio.set_default_device(&id)
                {
                    self.notify(crate::problem::report(
                        "Couldn't change the default device",
                        e,
                    ));
                }
            }
            self.engine.set_target(g, Target::from_list(list));
            self.save_targets();
        }
    }

    /// The picker for a channel of a profile that is not loaded: it only changes what is saved.
    pub(super) fn saved_target_combo(&mut self, ui: &mut egui::Ui, g: usize, width: f32) {
        let id = self.shown().id.clone();
        let target = self
            .store
            .get()
            .mixer
            .targets
            .get(&id)
            .and_then(|t| t.get(g))
            .map_or(Target::Unassigned, |s| decode(s));
        let current = self.entry_for(&target);
        let none = self.entry_for(&Target::Unassigned);
        let sections = self.picker_sections();
        let pal = self.style.palette.clone();
        if let Some(list) = picker::picker_multi(
            ui,
            ("saved target", g),
            width,
            PickerStyle::Field,
            &current,
            &none,
            &target.members(),
            &sections,
            &pal,
            &mut self.icons,
            true,
            false,
        ) {
            let text = encode(&Target::from_list(list));
            self.store.update(|s| {
                let t = s.mixer.targets.entry(id).or_default();
                if t.len() <= g {
                    t.resize(g + 1, String::new());
                }
                t[g] = text;
            });
        }
    }

    /// A plain-language description of what is wrong with the MIDI connection, or None if all is well.
    pub(super) fn midi_problem(&self) -> Option<(String, String)> {
        let ports = if self.in_ports.is_empty() {
            String::new()
        } else {
            format!(" Ports found: {}.", self.in_ports.join(", "))
        };
        match &self.midi_in_state {
            ConnState::Open(_) => match &self.midi_out_state {
                ConnState::Failed(n, _) => Some((format!("Couldn't open the MIDI output “{n}”"), "Buttons and knobs will work, but its lights won't come on. Another program may be using the output.".into())),
                _ => None,
            },
            ConnState::NoDevice(_) if self.store.get().general.without_midi => None,
            ConnState::NoDevice(w) => Some((
                if w.is_empty() { "No MIDI input is selected.".into() } else { format!("No MIDI input matching “{w}” was found.") },
                format!("Plug the device in, or pick a port on the Profiles page.{ports}\nUsing MixerCraft without a MIDI device will have limited functionality."),
            )),
            ConnState::Failed(n, _) => Some((
                format!("Couldn't open the MIDI input “{n}”"),
                "On Windows a MIDI input can be used by only one program at a time. Close MIDI Mixer or any other MIDI tool that has it open; MixerCraft will connect by itself within a couple of seconds.".into(),
            )),
        }
    }

    /// A warning at the top of the page when the controller cannot be used.
    pub(super) fn problem_banner(&mut self, ui: &mut egui::Ui) {
        let mut rescan = false;
        let mut without = false;
        // Only a missing device can be waved away; one that can't be opened still needs attention.
        let missing = matches!(self.midi_in_state, ConnState::NoDevice(_));
        if let Some((title, hint)) = self.midi_problem() {
            let pal = &self.style.palette;
            egui::Frame::group(ui.style())
                .stroke(Stroke::new(1.0, pal.warn))
                .show(ui, |ui| {
                    ui.label(RichText::new(title).strong().color(pal.warn));
                    ui.label(RichText::new(hint).small().color(pal.muted));
                    ui.horizontal(|ui| {
                        rescan = ui.button("Rescan now").clicked();
                        without = missing && ui.button("Use without MIDI").clicked();
                    });
                });
            ui.add_space(6.0);
        }
        if without {
            self.store.update(|p| p.general.without_midi = true);
        }
        if rescan {
            self.last_scan = Instant::now() - Duration::from_secs(10);
            diag::probe_midi_async(self.probe.clone());
        }
    }

    /// Draw the Mixer page.
    pub(super) fn mixer_page(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        let mut strips_only = false;
        ui.horizontal(|ui| {
            ui.heading("Mixer");
            ui.add_space(4.0);
            ui.label(RichText::new(&self.engine.profile().name).color(pal.muted));
            ui.add_space(10.0);
            let mut pickup = self.engine.pickup;
            if ui
                .checkbox(&mut pickup, "Avoid volume jumps")
                .on_hover_text(
                    "A fader does nothing until you move it to where the volume already is",
                )
                .changed()
            {
                self.engine.pickup = pickup;
                self.store.update(|p| p.general.pickup = pickup);
            }
            let mut wrap = self.store.get().general.wrap_mixer;
            if ui
                .checkbox(&mut wrap, "Wrap channels onto rows")
                .on_hover_text("Off: one row that scrolls left and right")
                .changed()
            {
                self.store.update(|p| p.general.wrap_mixer = wrap);
            }
            if !self.profiles.is_empty() && !self.engine.profile().groups.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    strips_only = super::strips_view::view_button(
                        ui,
                        &self.style.palette,
                        super::strips_view::ViewIcon::Strips,
                        "Strips only: shrink the window to just the channels, for a corner of the screen or a touch screen",
                    );
                });
            }
        });
        if strips_only {
            self.show_strips_only(ui.ctx());
        }
        ui.separator();
        if self.profiles.is_empty() {
            self.no_profile_prompt(ui);
            return;
        }
        self.problem_banner(ui);
        let groups = self.engine.profile().groups.len();
        if groups == 0 {
            ui.label(
                RichText::new("This profile has no groups yet. Add some on the Profiles page.")
                    .color(pal.muted),
            );
        }
        self.strips_area(ui);
    }

    /// The channel strips at their chosen size, in one scrolling row or wrapped onto several.
    pub(super) fn strips_area(&mut self, ui: &mut egui::Ui) {
        let groups = self.engine.profile().groups.len();
        let scale = self.mixer_scale();
        let wrap = self.store.get().general.wrap_mixer;
        let mut cmds: Vec<Command> = Vec::new();
        let area = if wrap {
            egui::ScrollArea::vertical()
        } else {
            egui::ScrollArea::both()
        };
        let shown = area.auto_shrink([false, false]).show(ui, |ui| {
            super::zoom::scaled(ui, "mixer_zoom", scale, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(12.0, 12.0);
                if wrap {
                    // As many channels per row as fit; the rest go on the next row. (Laid out by hand:
                    // egui's wrapping layout doesn't wrap a card made of nested layouts.)
                    let gap = ui.spacing().item_spacing.x;
                    let per_row = (((ui.available_width() + gap) / (STRIP_OUTER_W + gap)).floor()
                        as usize)
                        .max(1);
                    let rows: Vec<Vec<usize>> = (0..groups)
                        .collect::<Vec<_>>()
                        .chunks(per_row)
                        .map(<[usize]>::to_vec)
                        .collect();
                    for row in rows {
                        ui.horizontal_top(|ui| {
                            for g in row {
                                self.strip(ui, g, &mut cmds);
                            }
                        });
                    }
                } else {
                    // One row; scroll sideways when the channels don't fit.
                    ui.horizontal_top(|ui| {
                        for g in 0..groups {
                            self.strip(ui, g, &mut cmds);
                        }
                    });
                }
            });
        });
        self.strips.top = shown.inner_rect.top();
        #[cfg(test)]
        {
            self.strips.drawn = (shown.content_size.y, shown.inner_rect.height());
        }
        // Pinching on a touch screen, or Ctrl and the mouse wheel, sizes the strips too.
        let pinch = ui.input(|i| i.zoom_delta());
        if pinch != 1.0 && ui.rect_contains_pointer(shown.inner_rect) {
            self.set_mixer_zoom(self.mixer_scale() * 100.0 * pinch);
        }
        for c in cmds {
            self.apply(c);
        }
    }

    /// Gain: scales the range the fader covers.
    fn gain_knob(&mut self, ui: &mut egui::Ui, g: usize, gain: f32) {
        use crate::channel;
        let pal = self.style.palette.clone();
        ui.horizontal(|ui| {
            ui.add_space(((STRIP_W - 84.0) / 2.0).max(0.0));
            let look = channel::Knob {
                size: 34.0,
                min: 0.05,
                default: Some(1.0),
                tint: pal.accent,
                hover: "Gain: how loud this channel is with its fader at the top. Drag, scroll, or double-click to reset",
            };
            if let Some(v) = channel::knob(ui, ui.make_persistent_id(("gain", g)), gain, look, &pal)
            {
                self.set_gain(g, v);
            }
            ui.vertical(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new("Gain").small().color(pal.muted));
                ui.label(RichText::new(format!("{:.0}%", gain * 100.0)).small());
            });
        });
    }

    /// A light's temperature, hue and saturation, for those it has.
    fn light_knobs(&mut self, ui: &mut egui::Ui, g: usize) {
        use crate::channel;
        let pal = self.style.palette.clone();
        let knobs: Vec<(KnobRole, f32)> =
            [KnobRole::Temperature, KnobRole::Hue, KnobRole::Saturation]
                .into_iter()
                .filter_map(|role| Some((role, self.knob_value(g, role)?)))
                .collect();
        let id = ui.make_persistent_id(("light knobs", g));
        if let Some((role, value)) = channel::light_knobs(ui, id, STRIP_W, &knobs, &pal) {
            self.set_knob(g, role, value);
        }
    }

    /// One mixer channel: name, selector, fader with level meter and gain (a light: fader and its own knobs), and mute / lock / settings.
    pub(super) fn strip(&mut self, ui: &mut egui::Ui, g: usize, cmds: &mut Vec<Command>) {
        use crate::channel;
        let pal = self.style.palette.clone();
        let (volume, muted, _running, _peak) = self.engine.view(g);
        let levels = self.meters.get(g).copied().unwrap_or([0.0; 2]);
        let target = self.engine.target(g).clone();
        let assigned = target != Target::Unassigned;
        let locked = self.is_locked(g);
        let active = self.engine.is_active(g);
        let gain = self.gain_of(g);
        let hardware = self.engine.hardware_fader(g).map(|(v, _)| v);
        let auto_name = self.label_of(g);
        let mut label = self
            .store
            .get()
            .mixer
            .labels
            .get(&self.group_key(g))
            .cloned()
            .unwrap_or_default();
        let cols = self.store.get().mixer.colours.clone();
        let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
        let (active_col, muted_col, locked_col, solo_col) = (
            rgb(cols.assigned),
            rgb(cols.muted),
            rgb(cols.locked),
            rgb(cols.solo),
        );
        // A light's strip: no meter or gain, its own knobs, and "muted" means off. A monitor's
        // has no meter or gain either, and "muted" means dimmed.
        let light = self.is_light(g);
        let monitor = !light && self.is_monitor(g);
        // A plugin says what its channels have; a light's and a monitor's are fixed.
        let style = self.strip_style(g);
        let sound = style.button == StripButton::Mute && !light;
        let meter = style.meter && !light;
        let solo = style.solo && !light && !monitor;
        let soloed = solo && self.is_soloed(g);
        let can_solo = solo && !self.present_leaves(g).is_empty();
        // Quiet only because something else is soloed: shown as dark, not as muted.
        let soloed_out = muted && self.is_silenced_by_solo(g);
        let muted_look = muted && sound && active && !soloed_out;
        let border = if assigned && muted_look {
            muted_col
        } else if locked {
            locked_col
        } else {
            pal.divider
        };
        // Every card is as tall as the tallest one seen so far, so rows line up when channels wrap.
        let height_id = ui.make_persistent_id("mixer_strip_height");
        let min_h: f32 = ui.data(|d| d.get_temp(height_id)).unwrap_or(0.0);
        let card = egui::Frame::new()
            .fill(pal.raised)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(f32::from(pal.radius).max(8.0) + 6.0)
            .inner_margin(STRIP_MARGIN)
            .show(ui, |ui| {
                ui.set_width(STRIP_W);
                ui.set_min_height(min_h);
                ui.vertical_centered(|ui| {
                    // The channel's name: type to rename it; empty = what it controls. Tab accepts the
                    // greyed-out name, so it can be kept and edited.
                    let name_id = ui.make_persistent_id(("strip_name", g));
                    let mut tabbed = false;
                    if label.trim().is_empty() && ui.memory(|m| m.has_focus(name_id)) {
                        ui.memory_mut(|m| {
                            m.set_focus_lock_filter(
                                name_id,
                                egui::EventFilter {
                                    tab: true,
                                    ..Default::default()
                                },
                            )
                        });
                        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)) {
                            label = auto_name.clone();
                            tabbed = true;
                        }
                    }
                    let name_resp = ui
                        .add(
                            egui::TextEdit::singleline(&mut label)
                                .id(name_id)
                                .hint_text(auto_name.clone())
                                .align(egui::Align2::CENTER_CENTER)
                                .desired_width(STRIP_W)
                                .frame(egui::Frame::NONE)
                                .font(egui::FontId::proportional(13.5)),
                        )
                        .on_hover_text(format!(
                            "{}\nClick to give this channel a name of your own (Tab keeps the grey name so you can edit it)",
                            if label.trim().is_empty() {
                                &auto_name
                            } else {
                                &label
                            }
                        ));
                    if tabbed {
                        // Put the cursor after the text that was just filled in.
                        if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), name_id) {
                            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                                egui::text::CCursor::new(label.chars().count()),
                            )));
                            st.store(ui.ctx(), name_id);
                        }
                    }
                    if name_resp.changed() || tabbed {
                        self.set_label(g, &label);
                    }
                    ui.add_space(2.0);
                    self.target_combo(ui, g, STRIP_W, PickerStyle::Tile);
                    if !assigned {
                        // Keep the faders level with those of assigned channels (a tile is taller).
                        ui.add_space(60.0);
                    }
                    ui.add_space(8.0);

                    // Fader, left/right level meters and readout, centred in the card.
                    let total = if !meter {
                        channel::FADER_W
                    } else {
                        channel::FADER_W + 8.0 + channel::METER_W
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.add_space(((STRIP_W - total) / 2.0).max(0.0));
                        if let Some(v) = channel::fader(
                            ui,
                            ui.make_persistent_id(("fader", g)),
                            volume,
                            assigned,
                            hardware,
                            &pal,
                        ) {
                            cmds.push(Command::SetVolume {
                                group: g,
                                target: target.clone(),
                                volume: v,
                            });
                        }
                        if meter {
                            channel::stereo_meter(
                                ui,
                                ui.make_persistent_id(("meter", g)),
                                levels,
                                assigned && active,
                                &pal,
                            );
                        }
                    });
                    ui.add_space(4.0);
                    let readout = if monitor && muted {
                        "Dimmed".to_string()
                    } else if !sound && muted {
                        "Off".to_string()
                    } else {
                        format!("{:.0}%", volume * 100.0)
                    };
                    ui.label(RichText::new(readout).strong().color(
                        if assigned && !(!sound && muted) {
                            pal.text
                        } else {
                            pal.faint
                        },
                    ));
                    ui.add_space(2.0);

                    if light {
                        self.light_knobs(ui, g);
                    } else if monitor {
                        // The room a gain knob takes, so the buttons line up across channels.
                        ui.add_space(58.0);
                    } else {
                        self.gain_knob(ui, g, gain);
                    }
                    ui.add_space(4.0);

                    // Mute | solo | lock | settings. Not every channel has something to solo.
                    let btn = egui::vec2(24.0, 26.0);
                    let count = if solo { 4.0 } else { 3.0 };
                    let total = btn.x * count + 3.0 * (count - 1.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        ui.add_space(((STRIP_W - total) / 2.0).max(0.0));
                        let kind = if light || style.button == StripButton::Power {
                            channel::MuteKind::Light(active_col)
                        } else if style.button == StripButton::Screen {
                            channel::MuteKind::Screen(active_col)
                        } else {
                            channel::MuteKind::Sound
                        };
                        let usable = assigned && (!monitor || active);
                        if channel::mute_button(ui, muted, usable, kind, btn, &pal) {
                            cmds.push(Command::ToggleMute {
                                group: g,
                                target: target.clone(),
                            });
                        }
                        if solo
                            && channel::solo_button(ui, soloed, can_solo, btn, solo_col, &pal)
                            && let Err(e) = self.toggle_channel_solo(g)
                        {
                            self.notify(e);
                        }
                        if channel::lock_button(ui, locked, btn, locked_col, &pal) {
                            self.set_locked(g, !locked);
                        }
                        if channel::cog_button(
                            ui,
                            btn,
                            "Settings for this channel's fader and buttons: curve, lights, press mode",
                            &pal,
                        ) {
                            self.open_channel_config(g);
                        }
                    });
                });
            });
        // A light along the top of the card: the channel's state, and dark when there is none.
        {
            // Black: nothing assigned, not running, switched off, or something else is soloed.
            let state = if !assigned || !active {
                None
            } else if soloed {
                Some(solo_col)
            } else if muted_look {
                Some(muted_col)
            } else if muted {
                None
            } else {
                Some(active_col)
            };
            channel::state_light(ui, card.response.rect, state);
        }
        let inner_h = card.response.rect.height() - STRIP_MARGIN * 2.0 - 2.0;
        self.strips.strip_h = self.strips.strip_h.max(card.response.rect.height());
        if inner_h > min_h + 0.5 {
            ui.data_mut(|d| d.insert_temp(height_id, inner_h));
        }
    }
}

/// Whether a device is a virtual cable rather than something with a plug.
pub(super) fn is_virtual_device(name: &str) -> bool {
    let n = name.to_lowercase();
    ["cable", "virtual", "voicemeeter", "vb-audio", "vac "]
        .iter()
        .any(|k| n.contains(k))
}
