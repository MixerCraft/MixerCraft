//! What buttons do: action lists, gestures, the soundboard, recording and key capture.

use super::*;

impl MixerCraft {
    /// The actions of a button, in the order they run.
    pub(super) fn button_actions(&self, key: &str) -> Vec<Action> {
        mixercraft_core::action::parse_list(
            self.store
                .get()
                .mixer
                .buttons
                .get(key)
                .map_or("", String::as_str),
        )
    }

    /// Store the list of actions for a button (or button and gesture); an empty list is removed.
    pub(super) fn set_button_actions(&mut self, key: &str, list: &[Action]) {
        // Trailing empty rows are kept (the user is still filling them in); a list with nothing in
        // it at all is stored as nothing.
        let text = if list.iter().all(|a| *a == Action::None) && list.len() <= 1 {
            String::new()
        } else {
            mixercraft_core::action::encode_list(list)
        };
        let key = key.to_string();
        self.store.update(|p| {
            if text.is_empty() {
                p.mixer.buttons.remove(&key);
            } else {
                p.mixer.buttons.insert(key, text);
            }
        });
    }

    /// Set one row of a button's list. `key` is the button's key, or `key#row` for a later row.
    pub(super) fn set_button_action(&mut self, key: &str, action: &Action) {
        let (base, row) = split_row(key);
        let mut list = self.button_actions(base);
        if list.len() <= row {
            list.resize(row + 1, Action::None);
        }
        // One action of each kind per button: a second input device, say, is refused.
        if let Some(slot) = self.action_slot(action)
            && self.taken_slots(&list, row).contains(&slot)
        {
            self.notify("This button already has an action of that kind.".into());
            return;
        }
        list[row] = action.clone();
        self.set_button_actions(base, &list);
    }

    /// Carry out a spare button's action (from the Test button).
    pub(super) fn perform(&mut self, action: &Action) {
        // A test never leaves a "while held" sound or recording running.
        let action = momentary(action);
        self.perform_keyed(&action, "test");
    }

    /// Carry out an action for the button row `key` (which names the sound or recording it starts).
    pub(super) fn perform_keyed(&mut self, action: &Action, key: &str) {
        match action {
            Action::Sound(s) => {
                if s.path.trim().is_empty() {
                    self.notify("No sound is chosen for this button yet".into());
                } else {
                    crate::log_debug!("Soundboard: play {}", s.path);
                    self.sound.play(key, s);
                }
            }
            Action::Record(r) => {
                // The same go again stops it (a hold is stopped by letting go).
                if self.rec_active.contains(key) {
                    self.stop_recording(key);
                } else {
                    let source = match r.source {
                        RecordFrom::Mic => Source::Mic(r.device.clone()),
                        RecordFrom::Output => Source::Output(r.device.clone()),
                        RecordFrom::App if r.app.is_empty() => {
                            self.notify("Choose the app this button records".into());
                            return;
                        }
                        RecordFrom::App => Source::App(r.app.clone()),
                    };
                    self.sound.record(key, self.recording_path(&r.name), source);
                    self.rec_active.insert(key.to_string());
                    self.notify("Recording…".into());
                }
            }
            Action::StopSounds => self.sound.stop_all(),
            other => self.perform_plain(other),
        }
    }

    /// Where a record button called `name` saves.
    pub(super) fn recording_path(&self, name: &str) -> PathBuf {
        let file = format!("{}.wav", mixercraft_core::safe_file_name(name));
        self.paths.sounds.join("Recordings").join(file)
    }

    /// The recordings there are, and the ones record buttons will make.
    pub(super) fn recordings(&self) -> Vec<(String, PathBuf)> {
        let mut names: Vec<String> = std::fs::read_dir(self.paths.sounds.join("Recordings"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")))
            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .collect();
        for text in self.store.get().mixer.buttons.values() {
            for a in mixercraft_core::action::parse_list(text) {
                if let Action::Record(r) = a {
                    names.push(mixercraft_core::safe_file_name(&r.name));
                }
            }
        }
        names.sort();
        names.dedup();
        names
            .into_iter()
            .map(|n| {
                let path = self.recording_path(&n);
                (n, path)
            })
            .collect()
    }

    /// Open the soundboard editor for the sound on one action row.
    pub(super) fn open_sound_editor(&mut self, key: String, s: SoundSettings) {
        let recordings = self.recordings();
        self.sound_edit = Some(sound_editor::SoundEditor::new(key, s, recordings));
    }

    /// Tells the sound engine when the virtual microphone's settings change.
    pub(super) fn sync_route(&mut self) {
        let p = &self.store.get().sound;
        let route = mixercraft_sound::MicRoute {
            cable: p.cable.clone(),
            mic: p.mic.clone(),
            mic_on: p.mic_on,
            mic_gain: p.mic_gain,
        };
        if route != self.routed {
            self.routed = route.clone();
            self.sound.set_route(route);
        }
    }

    /// Finish the recording started by the action row `key`, if it is running.
    pub(super) fn stop_recording(&mut self, key: &str) {
        if self.rec_active.remove(key) {
            self.sound.stop_record(key);
        }
    }

    /// A held button was let go: sounds that play while held stop, and recording ends.
    pub(super) fn end_action(&mut self, action: &Action, key: &str) {
        match action {
            Action::Sound(s) if s.mode == mixercraft_core::action::SoundMode::WhileHeld => {
                self.sound.stop(key);
            }
            Action::Record(_) => self.stop_recording(key),
            _ => {}
        }
    }

    /// Show errors and finished recordings reported by the sound engine.
    pub(super) fn poll_sound(&mut self) {
        for e in self.sound.events() {
            match e {
                mixercraft_sound::Event::Error(t) => {
                    let shown = crate::problem::plain(t);
                    self.last_error = Some((shown.clone(), Instant::now()));
                    self.notify(shown);
                }
                mixercraft_sound::Event::Recorded { path, seconds } => {
                    let name = path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    crate::log_info!("Soundboard: saved recording {}", path.display());
                    self.notify(format!("Saved {name} ({seconds:.1} s)"));
                    // An open editor showing this recording gets the new take.
                    if let Some(ed) = &mut self.sound_edit {
                        ed.recorded(&path);
                    }
                }
            }
        }
    }

    /// A saved "press once" gesture is the same thing as the plain press, so fold it in.
    pub(super) fn fold_press_once(&mut self) {
        let bases: Vec<String> = self.store.get().mixer.gestures.keys().cloned().collect();
        for base in bases {
            let mut list = self.button_gestures(&base);
            if !list.contains(&PRESS_ONCE) {
                continue;
            }
            let extra = format!("{base}{}", PRESS_ONCE.suffix());
            let mut plain = self.button_actions(&base);
            plain.extend(self.button_actions(&extra));
            plain.retain(|a| *a != Action::None);
            list.retain(|g| *g != PRESS_ONCE);
            self.set_button_actions(&base, &plain);
            self.set_button_actions(&extra, &[]);
            self.set_button_gestures(&base, &list);
        }
    }

    /// The gestures added to a button.
    pub(super) fn button_gestures(&self, base: &str) -> Vec<Gesture> {
        self.store
            .get()
            .mixer
            .gestures
            .get(base)
            .map(|v| v.iter().filter_map(|c| Gesture::from_code(c)).collect())
            .unwrap_or_default()
    }

    /// Store which gestures a button has.
    pub(super) fn set_button_gestures(&mut self, base: &str, list: &[Gesture]) {
        let (base, codes): (String, Vec<String>) =
            (base.to_string(), list.iter().map(|g| g.code()).collect());
        self.store.update(|p| {
            if codes.is_empty() {
                p.mixer.gestures.remove(&base);
            } else {
                p.mixer.gestures.insert(base, codes);
            }
        });
    }

    /// Add a gesture to a button.
    pub(super) fn add_button_gesture(&mut self, base: &str, g: Gesture) {
        let mut list = self.button_gestures(base);
        if !list.contains(&g) {
            list.push(g);
            list.sort();
            self.set_button_gestures(base, &list);
        }
    }

    /// Remove a gesture from a button, along with its actions.
    pub(super) fn remove_button_gesture(&mut self, base: &str, g: Gesture) {
        let mut list = self.button_gestures(base);
        list.retain(|x| *x != g);
        self.set_button_gestures(base, &list);
        self.set_button_actions(&format!("{base}{}", g.suffix()), &[]);
    }

    /// Whether a button has anything to do, by any gesture.
    pub(super) fn button_has_action(&self, base: &str) -> bool {
        self.button_actions(base).iter().any(Action::is_ready)
            || self.button_gestures(base).iter().any(|g| {
                self.button_actions(&format!("{base}{}", g.suffix()))
                    .iter()
                    .any(Action::is_ready)
            })
    }

    /// Milliseconds since the app started, the clock that gesture timing uses.
    pub(super) fn now_ms(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }

    /// The added gestures that have something to do. While there are any, the plain press counts as
    /// "press once" and waits to see whether more follows.
    pub(super) fn active_gestures(&self, base: &str) -> Vec<Gesture> {
        self.button_gestures(base)
            .into_iter()
            .filter(|g| {
                self.button_actions(&format!("{base}{}", g.suffix()))
                    .iter()
                    .any(|a| *a != Action::None)
            })
            .collect()
    }

    /// A spare button went down or came up: work out whether that completes a gesture.
    pub(super) fn on_generic_edge(&mut self, control: usize, down: bool) {
        let Some(base) = self.button_key(control) else {
            return;
        };
        let mut wanted = self.active_gestures(&base);
        let has_plain = self
            .button_actions(&base)
            .iter()
            .any(|a| *a != Action::None);
        if wanted.is_empty() {
            if !down {
                for (row, action) in self.button_actions(&base).into_iter().enumerate() {
                    // A plain press isn't a hold: recording carries on until the next press.
                    if !matches!(action, Action::Record(_)) {
                        self.end_action(&action, &format!("{base}#{row}"));
                    }
                }
            }
        } else if has_plain {
            wanted.push(PRESS_ONCE);
        }
        let g = &self.store.get().general;
        (self.gestures.hold_ms, self.gestures.gap_ms) =
            (u64::from(g.hold_ms), u64::from(g.press_gap_ms));
        let events = self.gestures.edge(control, down, self.now_ms(), &wanted);
        self.run_gesture_events(events);
    }

    /// Carry out the actions of the gestures that have just been recognised or released.
    pub(super) fn run_gesture_events(&mut self, events: Vec<GestureEvent>) {
        for ev in events {
            let Some(base) = self.button_key(ev.control) else {
                continue;
            };
            let key = if ev.gesture == PRESS_ONCE {
                base
            } else {
                format!("{base}{}", ev.gesture.suffix())
            };
            crate::log_debug!("Button gesture: {} {:?}", ev.gesture.label(), ev.phase);
            for (row, action) in self.button_actions(&key).into_iter().enumerate() {
                let row_key = format!("{key}#{row}");
                match ev.phase {
                    // Nothing is held after a counted press, so "while held" actions become
                    // ordinary ones (a sound plays through).
                    mixercraft_core::gesture::Phase::Start if !ev.gesture.hold => {
                        self.perform_keyed(&momentary(&action), &row_key);
                    }
                    mixercraft_core::gesture::Phase::Start => {
                        self.perform_keyed(&action, &row_key);
                    }
                    mixercraft_core::gesture::Phase::End if ev.gesture.hold => {
                        self.end_action(&action, &row_key);
                    }
                    mixercraft_core::gesture::Phase::End => {}
                }
            }
        }
    }

    /// Fires holds and settles presses that were waiting for a possible next press.
    pub(super) fn pump_gestures(&mut self, ctx: &egui::Context) {
        let events = self.gestures.tick(self.now_ms());
        self.run_gesture_events(events);
        if let Some(at) = self.gestures.next_deadline() {
            let wait = at.saturating_sub(self.now_ms()).max(5);
            ctx.request_repaint_after(Duration::from_millis(wait));
        }
    }

    /// Carry out an action that needs no release: media keys, devices, programs, keys, plugins.
    pub(super) fn perform_plain(&mut self, action: &Action) {
        let result: Result<(), String> = match action {
            Action::None => Ok(()),
            Action::Media(k) => crate::actions::send_combo(KeyCombo {
                ctrl: false,
                shift: false,
                alt: false,
                win: false,
                vk: k.vk(),
            }),
            Action::SetDefaultDevice(id) => {
                self.audio.set_default_device(id).map_err(|e| e.to_string())
            }
            Action::CycleOutput(chosen) | Action::CycleInput(chosen) => {
                let flow = if matches!(action, Action::CycleOutput(_)) {
                    Flow::Output
                } else {
                    Flow::Input
                };
                // Look at the devices as they are right now, so two quick presses don't use stale data.
                if let Ok(d) = self.audio.devices() {
                    self.devices = d;
                }
                // Only the devices picked for this button (every device if none were picked).
                let list: Vec<(String, bool)> = self
                    .devices
                    .iter()
                    .filter(|d| d.flow == flow && (chosen.is_empty() || chosen.contains(&d.id)))
                    .map(|d| (d.id.clone(), d.is_default))
                    .collect();
                match next_in_cycle(&list).map(str::to_string) {
                    Some(id) => {
                        let name = self
                            .devices
                            .iter()
                            .find(|d| d.id == id)
                            .map(|d| d.name.clone())
                            .unwrap_or_default();
                        let r = self
                            .audio
                            .set_default_device(&id)
                            .map_err(|e| e.to_string());
                        if r.is_ok() {
                            self.notify(format!(
                                "Default {}: {name}",
                                if flow == Flow::Output {
                                    "output"
                                } else {
                                    "input"
                                }
                            ));
                        }
                        r
                    }
                    None => Err("Pick at least two devices to switch between".into()),
                }
            }
            Action::RunFile { path, args } if path.trim().is_empty() => {
                let _ = args;
                Err("No file is chosen for this button yet".into())
            }
            Action::RunFile { path, args } => crate::actions::run_file(path, args),
            Action::Keys(text) => KeyCombo::parse(text).and_then(crate::actions::send_combo),
            Action::Plugin {
                plugin_id,
                button_id,
                amount,
            } => {
                if let Some(p) = self.plugin_mut(plugin_id) {
                    p.press_button(button_id, *amount);
                }
                Ok(())
            }
            // Handled in perform_keyed.
            Action::Sound(_) | Action::Record(_) | Action::StopSounds => Ok(()),
        };
        crate::log_debug!("Button action: {action:?}");
        if let Err(e) = result {
            let shown = crate::problem::plain(e);
            self.last_error = Some((shown.clone(), Instant::now()));
            self.notify(shown);
        }
    }

    /// The settings key of a profile control: the profile id and the control id.
    pub(super) fn button_key(&self, control: usize) -> Option<String> {
        let p = self.engine.profile();
        p.controls
            .get(control)
            .map(|c| format!("{}|{}", p.id, c.id))
    }

    /// While recording, every key combination pressed becomes the button's combination (the last
    /// one wins) until the user clicks Stop. Keys are read straight from the keyboard state so that
    /// Tab, the function keys, the Windows key and lone modifiers are all seen.
    pub(super) fn poll_key_recording(&mut self, ctx: &egui::Context) {
        let Some(key) = self.recording_keys.clone() else {
            self.rec_down.clear();
            self.rec_best.clear();
            return;
        };
        // Keep the window from reacting to the keys (Tab moving focus, Enter pressing a button).
        ctx.input_mut(|i| {
            i.events
                .retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
        });
        if let Some(f) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(f));
        }
        ctx.request_repaint_after(Duration::from_millis(30));
        if !ctx.input(|i| i.focused) {
            return;
        }
        let now = crate::actions::pressed_keys();
        self.record_step(&key, now);
    }

    /// One look at the keyboard while recording: `now` is every key held down.
    pub(super) fn record_step(&mut self, key: &str, now: Vec<u16>) {
        self.rec_down.retain(|k| now.contains(k));
        for k in now {
            if !self.rec_down.contains(&k) {
                self.rec_down.push(k);
            }
        }
        if self.rec_down.len() >= self.rec_best.len() {
            self.rec_best = self.rec_down.clone();
        }
        // Everything released: that was one combination. Keep it, and carry on listening.
        if self.rec_down.is_empty()
            && !self.rec_best.is_empty()
            && let Some(combo) = KeyCombo::from_pressed(&self.rec_best)
        {
            self.set_button_action(key, &Action::Keys(combo.to_text()));
            self.rec_best.clear();
        }
    }

    /// What is being held while recording, as text.
    pub(super) fn recording_preview(&self) -> String {
        KeyCombo::from_pressed(&self.rec_best).map_or_else(String::new, KeyCombo::to_text)
    }
}
