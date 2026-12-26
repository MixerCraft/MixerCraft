//! App-side state for each installed plugin: process, assignments it published, logs, stats.

use crate::picker::{self, Place};
use mixercraft_core::profile::KnobRole;
use mixercraft_plugin_host::manifest::SettingKind;
use mixercraft_plugin_host::protocol::{StripButton, StripStyle};
use mixercraft_plugin_host::{
    AmountSpec, ButtonKind, IndicatorKind, InstalledPlugin, PluginEvent, PluginProcess, ToPlugin,
};
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::time::{Duration, Instant};

/// How many of a plugin's log lines are kept.
const MAX_LOG_LINES: usize = 500;

/// Whether a plugin is running.
#[derive(Debug, Clone, PartialEq)]
pub enum RunState {
    Stopped,
    Running,
    Failed(String),
}

/// Something a plugin offers to put on a fader.
#[derive(Debug, Clone, Default)]
pub struct PluginAssignment {
    pub name: String,
    pub volume: f32,
    pub meter: f32,
    pub muted: bool,
    pub assigned: bool,
    pub running: bool,
    pub throttle_ms: u32,
    /// The order the plugin offered things in, which the lists keep.
    pub order: u32,
    last_sent: Option<Instant>,
    /// The newest fader position still waiting for the throttle to allow it.
    unsent: Option<f32>,
}

/// Something a plugin offers to put on a button.
#[derive(Debug, Clone, Default)]
pub struct ButtonType {
    pub name: String,
    pub active: bool,
    /// The number the button asks for, if it takes one.
    pub amount: Option<AmountSpec>,
    /// The order the plugin offered things in, which the lists keep.
    pub order: u32,
}

/// A plugin's memory and processor use.
#[derive(Debug, Clone, Copy, Default)]
pub struct Stats {
    pub ram_kb: f64,
    pub cpu_percent: f64,
}

/// The endings of a light plugin's channel ids: brightness, temperature, hue, saturation.
const LIGHT_PARTS: [&str; 4] = [":bri", ":tmp", ":hue", ":sat"];

/// The store tag that marks a plugin as controlling lights.
const LIGHT_TAG: &str = "light";

/// An installed plugin and everything it has told us.
pub struct PluginEntry {
    pub installed: InstalledPlugin,
    /// Found in MIDI Mixer's own plugin folder (read-only for us).
    pub state: RunState,
    pub logs: VecDeque<(String, String)>,
    pub stats: Stats,
    pub started: Option<Instant>,
    pub assignments: BTreeMap<String, PluginAssignment>,
    pub button_types: BTreeMap<String, ButtonType>,
    /// Text a plugin set on its `status` settings (`$MM.setSettingsStatus`).
    pub status_text: BTreeMap<String, String>,
    /// The plugin's own info page (`PAGE.md`, else `README.md`).
    pub page: Option<String>,
    /// What the plugin chose for the mixer strip of each assignment, by id.
    pub strips: BTreeMap<String, StripStyle>,
    /// The sub-menu (and short name) the plugin put each assignment or button type in, by id.
    pub groups: BTreeMap<String, picker::Given>,
    /// How many things the plugin has offered, to keep them in that order.
    offered: u32,
    /// A setting was changed while the plugin was running, so it has not seen it yet.
    pub settings_changed: bool,
    /// Screens (sub-menus) the plugin published, by id.
    pub screens: BTreeMap<String, crate::screen_ui::ScreenState>,
    process: Option<PluginProcess>,
}

impl PluginEntry {
    /// A plugin that is installed but not yet started.
    pub fn new(installed: InstalledPlugin) -> Self {
        let page = ["PAGE.md", "README.md"]
            .iter()
            .find_map(|f| std::fs::read_to_string(installed.dir.join(f)).ok());
        Self {
            installed,
            state: RunState::Stopped,
            logs: VecDeque::new(),
            stats: Stats::default(),
            started: None,
            assignments: BTreeMap::new(),
            button_types: BTreeMap::new(),
            status_text: BTreeMap::new(),
            page,
            groups: BTreeMap::new(),
            strips: BTreeMap::new(),
            offered: 0,
            settings_changed: false,
            screens: BTreeMap::new(),
            process: None,
        }
    }

    /// The plugin's unique id.
    pub fn id(&self) -> &str {
        &self.installed.manifest.id
    }

    /// Whether this channel is part of a light: the plugin is tagged `light` and the channel's id
    /// ends in `:bri`, `:tmp`, `:hue` or `:sat`.
    pub fn is_light_channel(&self, assignment_id: &str) -> bool {
        self.installed
            .manifest
            .mixercraft
            .as_ref()
            .is_some_and(|m| m.tags.iter().any(|t| t.eq_ignore_ascii_case(LIGHT_TAG)))
            && LIGHT_PARTS.iter().any(|part| assignment_id.ends_with(part))
    }

    /// For a light's brightness channel: the id of the same light's channel with `part`
    /// (`:tmp`, `:hue` or `:sat`), if the plugin offers one.
    pub fn light_companion(&self, assignment_id: &str, part: &str) -> Option<String> {
        if !self.is_light_channel(assignment_id) {
            return None;
        }
        let id = format!("{}{part}", assignment_id.strip_suffix(":bri")?);
        self.assignments.contains_key(&id).then_some(id)
    }

    /// Where each of `ids` (with its full name) sits in this plugin's sub-menu: what the plugin said,
    /// or else worked out from the names.
    pub fn places<'a>(&self, items: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<Place> {
        let items: Vec<(&str, Option<&picker::Given>)> = items
            .into_iter()
            .map(|(id, name)| (name, self.groups.get(id)))
            .collect();
        picker::places(&items)
    }

    /// What the mixer strip of one of the plugin's channels has. A light is a light whatever else
    /// was said about it.
    pub fn strip_style(&self, assignment_id: &str) -> StripStyle {
        if self.is_light_channel(assignment_id) {
            return StripStyle {
                meter: false,
                solo: false,
                button: StripButton::Power,
            };
        }
        self.strips.get(assignment_id).copied().unwrap_or_default()
    }

    /// Whether a button can solo this channel. For a light that means turning the others off, and
    /// it is the brightness channel that stands for the light. A plugin says `solo: false` for a
    /// channel there is no point in soloing, such as one that is every light at once.
    pub fn can_solo(&self, assignment_id: &str) -> bool {
        if self.is_light_channel(assignment_id) {
            return assignment_id.ends_with(":bri")
                && self.strips.get(assignment_id).is_none_or(|s| s.solo);
        }
        self.strip_style(assignment_id).solo
    }

    /// The plugin's channels as the strips on its screens show them.
    pub fn strip_channels(&self) -> BTreeMap<String, crate::screen_ui::StripChannel> {
        self.assignments
            .iter()
            .map(|(id, a)| {
                let channel = crate::screen_ui::StripChannel {
                    volume: a.volume,
                    meter: a.meter,
                    muted: a.muted,
                    style: self.strip_style(id),
                    knobs: [
                        (KnobRole::Temperature, ":tmp"),
                        (KnobRole::Hue, ":hue"),
                        (KnobRole::Saturation, ":sat"),
                    ]
                    .into_iter()
                    .filter_map(|(role, part)| {
                        let knob = self.light_companion(id, part)?;
                        let value = self.assignments.get(&knob)?.volume;
                        Some((role, knob, value))
                    })
                    .collect(),
                    ..Default::default()
                };
                (id.clone(), channel)
            })
            .collect()
    }

    /// Whether its process is alive.
    pub fn is_running(&self) -> bool {
        self.process.is_some()
    }

    /// Start the plugin's process.
    pub fn start(&mut self, node: &Path, values: &BTreeMap<String, String>, data_dir: &Path) {
        if self.process.is_some() {
            return;
        }
        self.settings_changed = false;
        match PluginProcess::spawn(
            node,
            &self.installed,
            typed_values(&self.installed, values),
            data_dir,
        ) {
            Ok(p) => {
                self.process = Some(p);
                self.state = RunState::Running;
                self.started = Some(Instant::now());
                self.log("info", "plugin started");
            }
            Err(e) => {
                self.state = RunState::Failed(e.to_string());
                self.log("error", &e.to_string());
            }
        }
    }

    /// Ask the plugin to close, and end it if it does not.
    pub fn stop(&mut self) {
        crate::log_info!("Stopping the plugin {}", self.installed.manifest.id);
        if let Some(mut p) = self.process.take() {
            p.stop(Duration::from_secs(10));
        }
        self.assignments.clear();
        self.button_types.clear();
        self.groups.clear();
        self.strips.clear();
        self.screens.clear();
        self.started = None;
        if self.state == RunState::Running {
            self.state = RunState::Stopped;
        }
        self.log("info", "plugin stopped");
    }

    /// Keep a line from the plugin.
    pub fn log(&mut self, level: &str, message: &str) {
        if self.logs.len() >= MAX_LOG_LINES {
            self.logs.pop_front();
        }
        self.logs
            .push_back((level.to_string(), message.to_string()));
        // The plugin's own lines are at Detailed level in the program log, apart from problems.
        let lvl = match level {
            "error" => crate::logger::Level::Error,
            "warn" => crate::logger::Level::Warn,
            _ => crate::logger::Level::Debug,
        };
        crate::log_at!(lvl, "Plugin {}: {message}", self.installed.manifest.id);
    }

    /// Drain plugin events into state. Returns notification texts to show the user.
    pub fn poll(&mut self) -> Vec<String> {
        self.send_waiting();
        let Some(p) = self.process.as_mut() else {
            return Vec::new();
        };
        let mut notes = Vec::new();
        for ev in p.poll() {
            match ev {
                PluginEvent::Log { level, message } => self.log(&level, &message),
                PluginEvent::Notification(m) => {
                    notes.push(format!("{}: {m}", self.installed.manifest.name))
                }
                PluginEvent::Ready => {}
                PluginEvent::AssignmentUpdated { id, name } => {
                    self.offered += 1;
                    let order = self.offered;
                    let a = self
                        .assignments
                        .entry(id)
                        .or_insert_with(|| PluginAssignment {
                            volume: 1.0,
                            throttle_ms: 50,
                            order,
                            ..Default::default()
                        });
                    if let Some(n) = name {
                        a.name = n;
                    }
                }
                PluginEvent::ButtonTypeUpdated { id, name } => {
                    self.offered += 1;
                    let order = self.offered;
                    let b = self.button_types.entry(id).or_insert_with(|| ButtonType {
                        order,
                        ..Default::default()
                    });
                    if let Some(n) = name {
                        b.name = n;
                    }
                }
                PluginEvent::ButtonAmount { id, spec } => {
                    self.button_types.entry(id).or_default().amount = Some(spec);
                }
                PluginEvent::Group { id, path, label } => {
                    if path.is_empty() && label.is_none() {
                        self.groups.remove(&id);
                    } else if self.groups.len() < 5000 {
                        self.groups.insert(id, (path, label));
                    }
                }
                PluginEvent::StripStyle { id, style } => {
                    if style == StripStyle::default() {
                        self.strips.remove(&id);
                    } else if self.strips.len() < 5000 {
                        self.strips.insert(id, style);
                    }
                }
                PluginEvent::Removed { id } => {
                    self.strips.remove(&id);
                    self.assignments.remove(&id);
                    self.button_types.remove(&id);
                    self.groups.remove(&id);
                }
                PluginEvent::ButtonIndicator { id, button, on } => match button {
                    ButtonKind::Generic => {
                        if let Some(b) = self.button_types.get_mut(&id) {
                            b.active = on;
                        }
                    }
                    other => {
                        if let Some(a) = self.assignments.get_mut(&id) {
                            match other {
                                ButtonKind::Mute => a.muted = on,
                                ButtonKind::Assign => a.assigned = on,
                                ButtonKind::Run => a.running = on,
                                ButtonKind::Generic => {}
                            }
                        }
                    }
                },
                PluginEvent::Indicator {
                    id,
                    indicator,
                    level,
                } => {
                    if let Some(a) = self.assignments.get_mut(&id) {
                        match indicator {
                            IndicatorKind::Volume => a.volume = level,
                            IndicatorKind::Meter => a.meter = level,
                        }
                    }
                }
                PluginEvent::Throttle { id, ms } => {
                    if let Some(a) = self.assignments.get_mut(&id) {
                        a.throttle_ms = ms;
                    }
                }
                PluginEvent::Screen { id, title, tree } => {
                    // A plugin can't flood the window with screens.
                    if self.screens.contains_key(&id) || self.screens.len() < 20 {
                        match self.screens.get_mut(&id) {
                            Some(s) => s.replace(title, tree),
                            None => {
                                self.screens
                                    .insert(id, crate::screen_ui::ScreenState::new(title, tree));
                            }
                        }
                    }
                }
                PluginEvent::ScreenRemoved { id } => {
                    self.screens.remove(&id);
                }
                PluginEvent::SettingsStatus { key, text } => {
                    self.status_text.insert(key, text);
                }
                PluginEvent::Stats {
                    ram_kb,
                    cpu_percent,
                    ..
                } => {
                    self.stats = Stats {
                        ram_kb,
                        cpu_percent,
                    }
                }
                PluginEvent::Exited { code } => {
                    self.process = None;
                    self.started = None;
                    self.assignments.clear();
                    self.button_types.clear();
                    self.groups.clear();
                    self.strips.clear();
                    self.screens.clear();
                    self.state = if code == Some(0) {
                        RunState::Stopped
                    } else {
                        RunState::Failed(format!(
                            "exited with code {}",
                            code.map_or("?".into(), |c| c.to_string())
                        ))
                    };
                    let msg = format!("plugin exited ({code:?})");
                    self.log("warn", &msg);
                    break;
                }
            }
        }
        notes
    }

    /// Tell the plugin what the user did on one of its screens.
    pub fn send_screen_event(&mut self, screen: &str, element: &str, value: Value) {
        if let Some(p) = self.process.as_ref() {
            let _ = p.send(&ToPlugin::ScreenEvent {
                screen: screen.into(),
                element: element.into(),
                value,
            });
        }
    }

    /// Forward a fader move, honouring the plugin's requested throttle. Keeps the local copy in
    /// step so the UI and the engine's pickup logic see the new value immediately.
    pub fn send_volume(&mut self, assignment_id: &str, volume: f32) {
        let Some(a) = self.assignments.get_mut(assignment_id) else {
            return;
        };
        a.volume = volume;
        a.unsent = Some(volume);
        self.send_waiting();
    }

    /// Send the fader positions whose throttle time has passed, so the last one is never lost.
    fn send_waiting(&mut self) {
        let Some(p) = self.process.as_ref() else {
            return;
        };
        for (id, a) in &mut self.assignments {
            let wait = Duration::from_millis(u64::from(a.throttle_ms));
            if a.last_sent.is_some_and(|t| t.elapsed() < wait) {
                continue;
            }
            if let Some(value) = a.unsent.take() {
                a.last_sent = Some(Instant::now());
                let _ = p.send(&ToPlugin::Volume {
                    id: id.clone(),
                    value,
                });
            }
        }
    }

    /// Tell the plugin one of its buttons was pressed.
    pub fn press(&self, id: &str, button: ButtonKind) {
        if let Some(p) = &self.process {
            let _ = p.send(&ToPlugin::Press {
                id: id.into(),
                button,
            });
        }
    }

    /// Press one of the plugin's buttons; one that takes a number is given `amount`, or its default.
    pub fn press_button(&self, id: &str, amount: Option<u16>) {
        let Some(spec) = self.button_types.get(id).and_then(|b| b.amount.as_ref()) else {
            return self.press(id, ButtonKind::Generic);
        };
        if let Some(p) = &self.process {
            let _ = p.send(&ToPlugin::ButtonAmount {
                id: id.into(),
                amount: amount.unwrap_or(spec.default).clamp(spec.min, spec.max),
            });
        }
    }

    /// Tell the plugin a button on its settings page was pressed.
    pub fn settings_button(&self, key: &str) {
        if let Some(p) = &self.process {
            let _ = p.send(&ToPlugin::SettingsButton { key: key.into() });
        }
    }
}

impl Drop for PluginEntry {
    fn drop(&mut self) {
        if let Some(mut p) = self.process.take() {
            p.stop(Duration::from_secs(2));
        }
    }
}

/// The user's text values, converted to the type each setting declares.
fn typed_values(
    plugin: &InstalledPlugin,
    values: &BTreeMap<String, String>,
) -> BTreeMap<String, Value> {
    values
        .iter()
        .filter_map(|(k, v)| {
            let kind = plugin.manifest.settings.get(k)?.kind;
            let value = match kind {
                SettingKind::Toggle => Value::Bool(v == "true"),
                SettingKind::Integer | SettingKind::Slider => {
                    v.parse::<f64>().ok().map(Value::from)?
                }
                _ => Value::String(v.clone()),
            };
            Some((k.clone(), value))
        })
        .collect()
}
