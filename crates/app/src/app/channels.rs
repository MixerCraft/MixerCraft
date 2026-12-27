//! What each mixer channel controls, and carrying out volume and mute commands.

use super::*;

impl MixerCraft {
    /// Whether one resolved target is muted (for several: all of them that exist are).
    pub(super) fn muted_of(&self, t: &Target) -> bool {
        let leaves: Vec<Target> = self.leaves(t);
        let known: Vec<bool> = leaves
            .iter()
            .filter_map(|l| match l {
                Target::Session(id) => self.sessions.iter().find(|s| s.id == *id).map(|s| s.muted),
                Target::Device(id) => self.devices.iter().find(|d| d.id == *id).map(|d| d.muted),
                Target::Monitor(id) => self.monitors.get(id).map(|m| m.dimmed()),
                Target::Plugin {
                    plugin_id,
                    assignment_id,
                } => self
                    .plugins
                    .iter()
                    .find(|p| p.id() == plugin_id)
                    .and_then(|p| p.assignments.get(assignment_id))
                    .map(|a| a.muted),
                _ => None,
            })
            .collect();
        !known.is_empty() && known.iter().all(|m| *m)
    }

    /// Master and Focus are dynamic: turn them into the concrete device or app they mean right now.
    pub(super) fn resolve(&self, t: &Target) -> Target {
        match t {
            Target::Master => self
                .devices
                .iter()
                .find(|d| d.flow == Flow::Output && d.is_default)
                .map_or(Target::Unassigned, |d| Target::Device(d.id.clone())),
            Target::Focus => self
                .focused
                .clone()
                .map_or(Target::Unassigned, Target::Session),
            Target::Multi(list) => {
                Target::from_list(list.iter().map(|m| self.resolve(m)).collect())
            }
            other => other.clone(),
        }
    }

    /// The individual, resolved things a target stands for.
    pub(super) fn leaves(&self, t: &Target) -> Vec<Target> {
        self.resolve(t).members()
    }

    /// The settings key of a mixer channel in the current profile.
    pub(super) fn group_key(&self, group: usize) -> String {
        format!("{}|{group}", self.engine.profile().id)
    }

    /// Whether the channel is locked against re-assignment.
    pub(super) fn is_locked(&self, group: usize) -> bool {
        let k = self.group_key(group);
        self.store.get().mixer.locked.contains(&k)
    }

    /// Lock or unlock a channel, so that pressing Assign cannot change what it controls.
    pub(super) fn set_locked(&mut self, group: usize, on: bool) {
        let k = self.group_key(group);
        self.store.update(|p| {
            p.mixer.locked.retain(|x| *x != k);
            if on {
                p.mixer.locked.push(k);
            }
        });
    }

    /// Whether this is an app, device or plugin channel that isn't there at the moment.
    pub(super) fn is_missing(&self, leaf: &Target) -> bool {
        match leaf {
            Target::Session(id) => !self.sessions.iter().any(|s| s.id == *id),
            Target::Device(id) => !self.devices.iter().any(|d| d.id == *id),
            Target::Plugin {
                plugin_id,
                assignment_id,
            } => !self
                .plugins
                .iter()
                .any(|p| p.id() == plugin_id && p.assignments.contains_key(assignment_id)),
            _ => false,
        }
    }

    /// The things a channel controls that are there now.
    pub(super) fn present_leaves(&self, group: usize) -> Vec<Target> {
        let mut leaves = self.leaves(self.engine.target(group));
        leaves.retain(|l| !self.is_missing(l));
        leaves
    }

    /// Whether everything the channel controls is a monitor.
    pub(super) fn is_monitor(&self, group: usize) -> bool {
        let leaves = self.leaves(self.engine.target(group));
        !leaves.is_empty() && leaves.iter().all(|l| matches!(l, Target::Monitor(_)))
    }

    /// What the channel's strip has. Monitors are dimmed; a plugin says what its channels have;
    /// with several things on one channel, a meter or Solo is shown if any of them has it.
    pub(super) fn strip_style(&self, group: usize) -> StripStyle {
        if self.is_monitor(group) {
            return StripStyle::default().with(&serde_json::json!({ "button": "screen" }));
        }
        let styles: Vec<StripStyle> = self
            .leaves(self.engine.target(group))
            .iter()
            .map(|leaf| match leaf {
                Target::Plugin {
                    plugin_id,
                    assignment_id,
                } => self
                    .plugins
                    .iter()
                    .find(|p| p.id() == plugin_id)
                    .map_or_else(StripStyle::default, |p| p.strip_style(assignment_id)),
                _ => StripStyle::default(),
            })
            .collect();
        let Some(first) = styles.first() else {
            return StripStyle::default();
        };
        StripStyle {
            meter: styles.iter().any(|s| s.meter),
            solo: styles.iter().any(|s| s.solo),
            button: if styles.iter().all(|s| s.button == first.button) {
                first.button
            } else {
                StripButton::Mute
            },
        }
    }

    /// Whether everything the channel controls is a light.
    pub(super) fn is_light(&self, group: usize) -> bool {
        let leaves = self.leaves(self.engine.target(group));
        !leaves.is_empty()
            && leaves.iter().all(|leaf| match leaf {
                Target::Plugin {
                    plugin_id,
                    assignment_id,
                } => self
                    .plugins
                    .iter()
                    .find(|p| p.id() == plugin_id)
                    .is_some_and(|p| p.is_light_channel(assignment_id)),
                _ => false,
            })
    }

    /// The plugin channels behind a light channel's temperature, hue or saturation knob. Empty when
    /// the light has no such thing (or the knob is Gain).
    pub(super) fn knob_targets(&self, group: usize, role: KnobRole) -> Vec<Target> {
        let part = match role {
            KnobRole::Gain => return Vec::new(),
            KnobRole::Temperature => ":tmp",
            KnobRole::Hue => ":hue",
            KnobRole::Saturation => ":sat",
        };
        if !self.is_light(group) {
            return Vec::new();
        }
        self.leaves(self.engine.target(group))
            .into_iter()
            .filter_map(|leaf| match leaf {
                Target::Plugin {
                    plugin_id,
                    assignment_id,
                } => {
                    let p = self.plugins.iter().find(|p| p.id() == plugin_id)?;
                    let assignment_id = p.light_companion(&assignment_id, part)?;
                    Some(Target::Plugin {
                        plugin_id,
                        assignment_id,
                    })
                }
                _ => None,
            })
            .collect()
    }

    /// Where one of a channel's knobs stands (0..1), or `None` if the channel does not have it.
    pub(super) fn knob_value(&self, group: usize, role: KnobRole) -> Option<f32> {
        if role == KnobRole::Gain {
            let has_gain = !self.is_light(group) && !self.is_monitor(group);
            return has_gain.then(|| self.gain_of(group));
        }
        match self.knob_targets(group, role).first()? {
            Target::Plugin {
                plugin_id,
                assignment_id,
            } => self
                .plugins
                .iter()
                .find(|p| p.id() == plugin_id)
                .and_then(|p| p.assignments.get(assignment_id))
                .map(|a| a.volume),
            _ => None,
        }
    }

    /// Turn one of a channel's knobs. A knob the channel does not have does nothing.
    pub(super) fn set_knob(&mut self, group: usize, role: KnobRole, value: f32) {
        if role == KnobRole::Gain {
            if !self.is_light(group) && !self.is_monitor(group) {
                self.set_gain(group, value.max(0.05));
            }
            return;
        }
        for t in self.knob_targets(group, role) {
            let _ = self.set_leaf_volume(&t, value.clamp(0.0, 1.0));
        }
    }

    /// The channel's gain, 0.05..=1 (1 = the fader covers the full range). Lights and monitors have
    /// none.
    pub(super) fn gain_of(&self, group: usize) -> f32 {
        if self.is_light(group) || self.is_monitor(group) {
            return 1.0;
        }
        self.store
            .get()
            .mixer
            .gain
            .get(&self.group_key(group))
            .copied()
            .unwrap_or(1.0)
            .clamp(0.05, 1.0)
    }

    /// Set how much a channel scales its fader value.
    pub(super) fn set_gain(&mut self, group: usize, gain: f32) {
        let k = self.group_key(group);
        self.store.update(|p| {
            if (gain - 1.0).abs() < 0.005 {
                p.mixer.gain.remove(&k);
            } else {
                p.mixer.gain.insert(k, gain.clamp(0.05, 1.0));
            }
        });
        // The fader stays where it is; only the volume that is sent changes.
        let pos = self
            .fader_pos
            .get(group)
            .copied()
            .flatten()
            .unwrap_or_else(|| self.engine.view(group).0);
        self.remember_fader(group, pos);
        let volume = (pos * self.gain_of(group)).clamp(0.0, 1.0);
        let target = self.engine.target(group).clone();
        for leaf in self.leaves(&target) {
            let _ = self.set_leaf_volume(&leaf, volume);
        }
    }

    /// Note where a channel's fader is, separately from the volume it produces.
    pub(super) fn remember_fader(&mut self, group: usize, pos: f32) {
        if self.fader_pos.len() <= group {
            self.fader_pos.resize(group + 1, None);
            self.fader_set_at.resize(group + 1, None);
        }
        self.fader_pos[group] = Some(pos.clamp(0.0, 1.0));
        self.fader_set_at[group] = Some(Instant::now());
    }

    /// The name shown above a channel: the user's own, or what it controls, or the profile's.
    pub(super) fn label_of(&self, group: usize) -> String {
        if let Some(l) = self
            .store
            .get()
            .mixer
            .labels
            .get(&self.group_key(group))
            .filter(|l| !l.trim().is_empty())
        {
            return l.clone();
        }
        let t = self.engine.target(group).clone();
        let members = t.members();
        match members.len() {
            0 => self.engine.profile().groups[group].name.clone(),
            1 => self.entry_for(&members[0]).label,
            n => format!("{} + {}", self.entry_for(&members[0]).label, n - 1),
        }
    }

    /// Give a channel a name of the user's choosing; blank restores the default.
    pub(super) fn set_label(&mut self, group: usize, text: &str) {
        let k = self.group_key(group);
        let text = text.to_string();
        self.store.update(|p| {
            if text.trim().is_empty() {
                p.mixer.labels.remove(&k);
            } else {
                p.mixer.labels.insert(k, text);
            }
        });
    }

    /// Set the volume of one app, device or plugin entry.
    pub(super) fn set_leaf_volume(&mut self, t: &Target, volume: f32) -> Result<(), String> {
        match t {
            Target::Session(id) => {
                self.audio
                    .set_session_volume(id, volume)
                    .map_err(|e| e.to_string())?;
                for s in self.sessions.iter_mut().filter(|s| s.id == *id) {
                    s.volume = volume;
                }
                Ok(())
            }
            Target::Device(id) => self
                .audio
                .set_device_volume(id, volume)
                .map_err(|e| e.to_string()),
            Target::Monitor(id) => {
                self.monitors.set(id, volume);
                Ok(())
            }
            Target::Plugin {
                plugin_id,
                assignment_id,
            } => {
                if let Some(p) = self.plugin_mut(plugin_id) {
                    p.send_volume(assignment_id, volume);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Mute or unmute one app, device or plugin entry.
    pub(super) fn set_leaf_mute(&mut self, t: &Target, muted: bool) -> Result<(), String> {
        match t {
            // The lists are only read back a few times a second, so note the change straight away:
            // a second press before then must see it, or "toggle" would mute twice.
            Target::Session(id) => {
                self.audio
                    .set_session_mute(id, muted)
                    .map_err(|e| e.to_string())?;
                for s in self.sessions.iter_mut().filter(|s| s.id == *id) {
                    s.muted = muted;
                }
                Ok(())
            }
            Target::Device(id) => {
                self.audio
                    .set_device_mute(id, muted)
                    .map_err(|e| e.to_string())?;
                for d in self.devices.iter_mut().filter(|d| d.id == *id) {
                    d.muted = muted;
                }
                Ok(())
            }
            // A monitor has no mute, so "muted" means turned right down until it is unmuted.
            Target::Monitor(id) => {
                self.monitors.set_dimmed(id, muted);
                Ok(())
            }
            Target::Plugin {
                plugin_id,
                assignment_id,
            } => {
                // Plugins only know "press mute"; press it when the state has to change.
                if self.muted_of(t) != muted
                    && let Some(p) = self.plugin_mut(plugin_id)
                {
                    p.press(assignment_id, ButtonKind::Mute);
                    // Take it as done until the plugin reports, so that anything decided meanwhile
                    // (a solo, above all) does not press it a second time.
                    if let Some(a) = p.assignments.get_mut(assignment_id) {
                        a.muted = muted;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Carry out a command from the mapping engine or the screen.
    pub(super) fn apply(&mut self, cmd: Command) {
        let mut errors: Vec<String> = Vec::new();
        crate::log_trace!("Command: {cmd:?}");
        match cmd {
            Command::SetVolume {
                group,
                target,
                volume,
            } => {
                // The fader and the gain are separate: the fader keeps its own position, and the
                // volume that is sent is the fader's position times the gain.
                self.remember_fader(group, volume);
                self.hold(group, |h| h.position = volume);
                let volume = (volume * self.gain_of(group)).clamp(0.0, 1.0);
                for leaf in self.leaves(&target) {
                    // A closed app gets the new volume when it starts again.
                    if matches!(leaf, Target::Session(_)) && self.is_missing(&leaf) {
                        continue;
                    }
                    errors.extend(self.set_leaf_volume(&leaf, volume).err());
                }
            }
            Command::ToggleMute { group, target } => {
                let mut leaves = self.leaves(&target);
                leaves.retain(|l| !(matches!(l, Target::Session(_)) && self.is_missing(l)));
                // One press mutes everything, or unmutes everything if it was all muted. With the
                // apps closed it changes what they will start with.
                let muted = if leaves.is_empty() {
                    !self.held(group).is_some_and(|h| h.muted)
                } else {
                    !self.muted_of(&target)
                };
                self.hold(group, |h| h.muted = muted);
                for leaf in leaves {
                    errors.extend(self.set_leaf_mute(&leaf, muted).err());
                }
            }
            Command::SetKnob {
                group, role, value, ..
            } => self.set_knob(group, role, value),
            Command::ToggleAssign { group } => {
                if self.is_locked(group) {
                    self.notify(
                        "This channel is locked; unlock it to change what it controls".into(),
                    );
                } else if *self.engine.target(group) != Target::Unassigned {
                    self.engine.set_target(group, Target::Unassigned);
                    self.save_targets();
                } else if let Some(id) = self
                    .focused
                    .clone()
                    .filter(|id| self.sessions.iter().any(|s| s.id == *id))
                {
                    // Assign the application whose window has the focus.
                    self.engine.set_target(group, Target::Session(id));
                    self.save_targets();
                } else {
                    self.notify("No focused application with audio was found to assign".into());
                }
            }
            Command::Run { target, .. } => {
                for leaf in self.leaves(&target) {
                    match &leaf {
                        Target::Device(id) => {
                            errors.extend(
                                self.audio
                                    .set_default_device(id)
                                    .map_err(|e| e.to_string())
                                    .err(),
                            );
                        }
                        Target::Plugin {
                            plugin_id,
                            assignment_id,
                        } => {
                            if let Some(p) = self.plugin_mut(plugin_id) {
                                p.press(assignment_id, ButtonKind::Run);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Command::Generic { control } => {
                if let Some(base) = self.button_key(control)
                    && self.active_gestures(&base).is_empty()
                {
                    // Everything the button is set to do, top to bottom.
                    let steps = self.button_actions(&base);
                    self.run_steps(&base, steps);
                }
            }
            Command::GenericEdge { control, down } => self.on_generic_edge(control, down),
        }
        if let Some(e) = errors.into_iter().next() {
            let shown = crate::problem::plain(e);
            self.last_error = Some((shown.clone(), Instant::now()));
            self.notify(shown);
        }
    }

    /// Remember what each channel of this profile controls.
    pub(super) fn save_targets(&mut self) {
        let id = self.engine.profile().id.clone();
        let targets: Vec<String> = (0..self.engine.profile().groups.len())
            .map(|g| encode(self.engine.target(g)))
            .collect();
        self.store.update(|p| {
            p.mixer.targets.insert(id, targets);
        });
    }

    /// Push the real state of every group's target into the engine, then send changed LED/motor feedback.
    pub(super) fn sync_engine(&mut self) {
        self.mute_new_apps_during_solo();
        for g in 0..self.engine.profile().groups.len() {
            self.restore_returned_apps(g);
            let target = self.engine.target(g).clone();
            let gain = self.gain_of(g);
            // (volume, muted, running, left/right level) of each member that exists right now.
            let live: Vec<(f32, bool, bool, Peaks)> = self
                .leaves(&target)
                .iter()
                .filter_map(|l| match l {
                    Target::Session(id) => self
                        .sessions
                        .iter()
                        .find(|s| s.id == *id)
                        .map(|s| (s.volume, s.muted, true, s.peaks)),
                    Target::Device(id) => self.devices.iter().find(|d| d.id == *id).map(|d| {
                        (
                            d.volume,
                            d.muted,
                            d.is_default,
                            self.device_peaks.get(&d.id).copied().unwrap_or_default(),
                        )
                    }),
                    Target::Monitor(id) => self
                        .monitors
                        .get(id)
                        .map(|m| (m.brightness, m.dimmed(), true, Peaks::default())),
                    Target::Plugin {
                        plugin_id,
                        assignment_id,
                    } => self
                        .plugins
                        .iter()
                        .find(|p| p.id() == plugin_id)
                        .and_then(|p| p.assignments.get(assignment_id))
                        // A plugin reports one level, so it is a mono source.
                        .map(|a| (a.volume, a.muted, a.running, Peaks::mono(a.meter))),
                    _ => None,
                })
                .collect();
            let active = !live.is_empty();
            // The fader keeps its own position. Only when the real volume was changed from outside
            // (Windows, another program) does it follow, and then it is that volume divided by the gain.
            if self.fader_pos.len() <= g {
                self.fader_pos.resize(g + 1, None);
                self.fader_set_at.resize(g + 1, None);
            }
            let settling =
                self.fader_set_at[g].is_some_and(|t| t.elapsed() < Duration::from_millis(500));
            let actual = live.first().map(|l| l.0);
            // With nothing there, a channel with apps shows what they will start with.
            let held = if active { None } else { self.held(g) };
            let v = match (actual, self.fader_pos[g]) {
                (None, _) => held.as_ref().map_or(0.0, |h| h.position),
                (Some(a), Some(pos)) if settling || (a - pos * gain).abs() < 0.02 => pos,
                (Some(a), _) => {
                    let pos = (a / gain).clamp(0.0, 1.0);
                    self.fader_pos[g] = Some(pos);
                    pos
                }
            };
            let held_settings = held.is_some();
            let m = if active {
                live.iter().all(|l| l.1)
            } else {
                held.is_some_and(|h| h.muted)
            };
            if active && self.apps_read {
                self.note_channel(g, v, m);
            }
            let r = live.iter().any(|l| l.2);
            let levels = live
                .iter()
                .map(|l| l.3)
                .reduce(Peaks::with)
                .unwrap_or_default();
            self.engine.set_state(g, v, m, r);
            // A light or a screen has no mute: its button shows that it is on.
            self.engine
                .set_light(g, self.is_light(g) || self.is_monitor(g));
            for role in KnobRole::ALL {
                if let Some(value) = self.knob_value(g, role) {
                    self.engine.set_knob(g, role, value);
                }
            }
            self.engine.set_meter(g, levels.loudest());
            if self.meters.len() <= g {
                self.meters.resize(g + 1, Peaks::default());
            }
            self.meters[g] = if m {
                Peaks {
                    sides: [0.0; 2],
                    ..levels
                }
            } else {
                levels
            };
            self.engine.set_active(g, active);
            // A closed app's channel still shows its volume and mute on the controller.
            self.engine.set_held(g, held_settings);
        }
        // A spare button's LED is lit while it has an action it can carry out.
        let lit: Vec<(usize, bool)> = self
            .engine
            .profile()
            .generic_buttons()
            .into_iter()
            .map(|ci| {
                (
                    ci,
                    self.button_key(ci)
                        .is_some_and(|k| self.button_has_action(&k)),
                )
            })
            .collect();
        for (ci, on) in lit {
            self.engine.set_generic_lit(ci, on);
        }
        // Send what the device needs to show. Nothing is recorded as delivered while the port is closed.
        let wanted = self.engine.feedback();
        let due = self
            .feedback
            .due(&wanted, self.midi_out.is_some(), Instant::now());
        self.send_scribble();
        if let Some(out) = self.midi_out.as_mut() {
            for m in due {
                if crate::logger::midi_on() {
                    crate::logger::midi(&format!("OUT  {m:?}"));
                }
                if let Err(e) = out.send(m) {
                    crate::log_warn!("Lost the connection to the MIDI output. Details: {e}");
                    self.midi_out = None;
                    self.midi_out_state = ConnState::Failed(String::new(), e.to_string());
                    self.feedback.invalidate();
                    self.scribble.invalidate();
                    break;
                }
            }
        }
    }
}
