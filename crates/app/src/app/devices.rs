//! Keeping the MIDI ports and the audio system up to date.

use super::*;

impl MixerCraft {
    /// Handle every MIDI message that has arrived since the last frame.
    pub(super) fn pump_midi(&mut self) {
        let msgs: Vec<MidiMessage> = self
            .midi_in
            .as_ref()
            .map(|m| m.messages.try_iter().collect())
            .unwrap_or_default();
        for msg in msgs {
            let mapped = self.engine.describe(msg);
            if crate::logger::midi_on() {
                crate::logger::midi(&format!(
                    "IN   {msg:?}  ->  {}",
                    if mapped.is_empty() {
                        "not matched to anything in the profile".to_string()
                    } else {
                        mapped.join(", ")
                    }
                ));
            }
            if mapped.is_empty() {
                self.unmapped_count += 1;
            } else {
                self.mapped_count += 1;
            }
            self.activity.push_front(format!("{msg:?}"));
            self.activity.truncate(40);
            self.monitor.push_front(MonitorLine {
                text: format!("{msg:?}"),
                mapped,
                at: Instant::now(),
            });
            self.monitor.truncate(60);
            self.last_activity = Some(Instant::now());
            if let Some(slot) = self.cfg_learn.take() {
                self.apply_learned(slot, msg.address());
                continue;
            }
            if let Some(ci) = self.learning.take() {
                let address = msg.address();
                self.edit_shown(|p| {
                    if let Some(c) = p.controls.get_mut(ci) {
                        c.address = address;
                    }
                });
                continue;
            }
            for cmd in self.engine.handle_midi(msg) {
                // What the on-screen display should show, known right now rather than after the
                // audio system has caught up.
                let shown = match &cmd {
                    Command::SetVolume { group, volume, .. } => Some((*group, Some(*volume), None)),
                    Command::ToggleMute { group, target } => {
                        Some((*group, None, Some(!self.muted_of(target))))
                    }
                    _ => None,
                };
                self.apply(cmd);
                if let Some((g, volume, muted)) = shown {
                    self.osd_trigger(g, volume, muted);
                }
            }
        }
    }

    /// The port to use: the user's explicit choice, else the first port whose name contains the profile's device name.
    pub(super) fn pick_port(
        explicit: &str,
        wanted: Option<&str>,
        ports: &[String],
    ) -> Option<String> {
        if !explicit.is_empty() {
            return ports
                .contains(&explicit.to_string())
                .then(|| explicit.to_string());
        }
        let wanted = wanted?.to_lowercase();
        ports
            .iter()
            .find(|p| p.to_lowercase().contains(&wanted))
            .cloned()
    }

    /// Every couple of seconds, open or reopen the MIDI ports the profile asks for.
    pub(super) fn scan_ports(&mut self) {
        if diag::safe_mode() || self.last_scan.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_scan = Instant::now();
        let mut errors = Vec::new();
        self.in_ports = mixercraft_midi::input_ports().unwrap_or_else(|e| {
            errors.push(format!("listing inputs: {e}"));
            Vec::new()
        });
        self.out_ports = mixercraft_midi::output_ports().unwrap_or_else(|e| {
            errors.push(format!("listing outputs: {e}"));
            Vec::new()
        });
        let scan_error = (!errors.is_empty()).then(|| errors.join("; "));
        // Scans repeat every few seconds, so a fault is logged when it first appears.
        if let Some(e) = &scan_error
            && self.scan_error.as_ref() != Some(e)
        {
            crate::log_warn!("Couldn't list the MIDI ports. Details: {e}");
        }
        self.scan_error = scan_error;
        let prefs = self.store.get().midi.clone();
        let profile = self.engine.profile();
        let (prof_in, prof_out) = (profile.input.clone(), profile.output.clone());
        let want_in = Self::pick_port(&prefs.input, prof_in.as_deref(), &self.in_ports);
        let want_out = Self::pick_port(&prefs.output, prof_out.as_deref(), &self.out_ports);

        // Input.
        match want_in {
            None => {
                self.midi_in = None;
                let wanted = if prefs.input.is_empty() {
                    prof_in.unwrap_or_default()
                } else {
                    prefs.input.clone()
                };
                self.midi_in_state = ConnState::NoDevice(wanted);
            }
            Some(name) if self.midi_in.is_none() => match MidiInputStream::open_with_wake(&name, {
                let ctx = self.egui_ctx.clone();
                move || {
                    if let Some(c) = &ctx {
                        c.request_repaint();
                    }
                }
            }) {
                Ok(s) => {
                    diag::step(&format!("MIDI input opened: {name}"));
                    self.midi_in = Some(s);
                    self.midi_in_state = ConnState::Open(name);
                }
                Err(e) => {
                    if !matches!(&self.midi_in_state, ConnState::Failed(n, _) if *n == name) {
                        diag::step(&format!(
                            "Couldn't open the MIDI input {name}. Details: {e}"
                        ));
                    }
                    self.midi_in_state = ConnState::Failed(name, e.to_string());
                }
            },
            Some(_) => {}
        }

        // Output (LEDs / motor faders). A fresh connection has to be told everything again.
        match want_out {
            None => {
                self.midi_out = None;
                let wanted = if prefs.output.is_empty() {
                    prof_out.unwrap_or_default()
                } else {
                    prefs.output.clone()
                };
                self.midi_out_state = ConnState::NoDevice(wanted);
            }
            Some(name) if self.midi_out.is_none() => match MidiOutputPort::open(&name) {
                Ok(o) => {
                    diag::step(&format!("MIDI output opened: {name}"));
                    self.midi_out = Some(o);
                    self.midi_out_state = ConnState::Open(name);
                    self.feedback.invalidate();
                    self.scribble.invalidate();
                }
                Err(e) => {
                    if !matches!(&self.midi_out_state, ConnState::Failed(n, _) if *n == name) {
                        diag::step(&format!(
                            "Couldn't open the MIDI output {name}. Details: {e}"
                        ));
                    }
                    self.midi_out_state = ConnState::Failed(name, e.to_string());
                }
            },
            Some(_) => {}
        }
    }

    /// Tell the audio backend which microphones are on a channel (see `AudioBackend::watch_inputs`).
    pub(super) fn watch_assigned_inputs(&mut self) {
        let mut ids: Vec<String> = Vec::new();
        for g in 0..self.engine.profile().groups.len() {
            let t = self.engine.target(g).clone();
            let list = match t {
                Target::Multi(l) => l,
                one => vec![one],
            };
            for m in list {
                if let Target::Device(id) = m
                    && self
                        .devices
                        .iter()
                        .any(|d| d.id == id && d.flow == Flow::Input)
                    && !ids.contains(&id)
                {
                    ids.push(id);
                }
            }
        }
        ids.sort();
        if ids != self.watched_inputs {
            crate::log_info!(
                "Keeping {} microphone(s) awake for their level meters",
                ids.len()
            );
            self.watched_inputs = ids.clone();
            self.watched_inputs_failed = false;
        }
        if let Err(e) = self.audio.watch_inputs(&ids)
            && !self.watched_inputs_failed
        {
            self.watched_inputs_failed = true;
            crate::log_warn!("Couldn't open a microphone for its level meter. Details: {e}");
        }
    }

    /// How this profile's scribble strips are driven: what the user chose, else a guess from its name.
    pub(super) fn scribble_config(&self) -> mixercraft_core::scribble::ScribbleConfig {
        let p = self.engine.profile();
        self.store
            .get()
            .mixer
            .scribble
            .get(&p.id)
            .cloned()
            .unwrap_or_else(|| mixercraft_core::scribble::ScribbleConfig::guess(&p.name))
    }

    /// Names, volumes and colours onto the controller's displays (only what changed, at most ~12 times a second).
    pub(super) fn send_scribble(&mut self) {
        use mixercraft_core::scribble::StripView;
        if self.midi_out.is_none() || self.scribble_at.elapsed() < Duration::from_millis(80) {
            return;
        }
        let cfg = self.scribble_config();
        if !cfg.enabled {
            return;
        }
        self.scribble_at = Instant::now();
        let mixer = &self.store.get().mixer;
        let (active_colour, chosen) = (mixer.colours.assigned, mixer.strip_colours.clone());
        let groups = self.engine.profile().groups.len().min(8);
        let strips: Vec<StripView> = (0..groups)
            .map(|g| {
                let (mut volume, mut muted, _, _) = self.engine.view(g);
                // A light or screen that is off is not "muted": show it at nothing instead.
                if muted && (self.is_light(g) || self.is_monitor(g)) {
                    (volume, muted) = (0.0, false);
                }
                StripView {
                    name: self.label_of(g),
                    assigned: *self.engine.target(g) != Target::Unassigned,
                    muted,
                    volume,
                    // Each strip keeps its own colour, whatever the channel is doing.
                    colour: chosen
                        .get(&self.group_key(g))
                        .and_then(|n| mixercraft_core::scribble::colour(*n))
                        .unwrap_or(active_colour),
                }
            })
            .collect();
        let messages = self.scribble.messages(&cfg, &strips);
        if let Some(out) = self.midi_out.as_mut() {
            for m in messages {
                if crate::logger::midi_on() {
                    crate::logger::midi(&format!("OUT  scribble strip SysEx {m:02X?}"));
                }
                if let Err(e) = out.send_bytes(&m) {
                    crate::log_warn!("Couldn't write to the scribble strips. Details: {e}");
                    break;
                }
            }
        }
    }

    /// Refresh the list of apps and devices, their volumes and their levels.
    pub(super) fn poll_audio(&mut self) {
        // The focused app: when MixerCraft itself has the focus there is no answer, and the last one stands.
        if self.last_focus.elapsed() >= Duration::from_millis(200) {
            self.last_focus = Instant::now();
            if let Ok(Some(id)) = self.audio.foreground_app() {
                self.focused = Some(id);
            }
        }
        if self.last_audio.elapsed() >= Duration::from_millis(100) {
            self.last_audio = Instant::now();
            // Microphones on a channel are kept awake so their level shows even when no other program
            // is recording from them. Done before reading the levels, so they are the first to show.
            self.watch_assigned_inputs();
            // Logged once when Windows audio stops answering and once when it is back.
            match self.audio.sessions() {
                Ok(s) => {
                    self.sessions = s;
                    self.apps_read = true;
                    if std::mem::take(&mut self.audio_failing) {
                        crate::log_info!("Windows audio is answering again");
                    }
                }
                Err(e) => {
                    if !std::mem::replace(&mut self.audio_failing, true) {
                        crate::log_warn!("Windows audio stopped answering. Details: {e}");
                    }
                }
            }
            if let Ok(p) = self.audio.device_peaks() {
                self.device_peaks = p.into_iter().collect();
            }
        }
        if self.last_devices.elapsed() >= Duration::from_millis(500) {
            self.last_devices = Instant::now();
            if let Ok(d) = self.audio.devices() {
                self.devices = d;
            }
        }
    }
}
