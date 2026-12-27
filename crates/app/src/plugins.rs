//! App-side state for each installed plugin: process, assignments it published, logs, stats.

use crate::logger::Level;
use crate::picker::{self, Place};
use crate::plugin_log::{self, PluginLog};
use crate::screen_ui::lookalikes;
use mixercraft_core::profile::KnobRole;
use mixercraft_plugin_host::manifest::SettingKind;
use mixercraft_plugin_host::protocol::{StripButton, StripStyle};
use mixercraft_plugin_host::{
    AmountSpec, ButtonKind, IndicatorKind, InstalledPlugin, PluginEvent, PluginProcess, ToPlugin,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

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
    /// The strip's small lamp: `None` if it has none, else whether it is lit.
    pub lamp: Option<bool>,
    pub muted: bool,
    pub assigned: bool,
    pub running: bool,
    pub throttle_ms: u32,
    /// The order the plugin offered things in, which the lists keep.
    pub order: u32,
    last_sent: Option<Instant>,
    /// The newest fader position still waiting for the throttle to allow it.
    unsent: Option<f32>,
    /// When the user last moved it, until it has settled.
    moved: Option<Instant>,
    /// What the plugin reported meanwhile.
    reported: Option<f32>,
}

/// How long after the user's last move a plugin's own reports of a level wait. A plugin answers
/// late, and often rounded, which would drag a fader or knob backwards while it is being turned.
const SETTLE: Duration = Duration::from_secs(1);

impl PluginAssignment {
    /// The user put it at `value`.
    fn user_moved(&mut self, value: f32) {
        self.volume = value;
        self.unsent = Some(value);
        self.moved = Some(Instant::now());
        self.reported = None;
    }

    /// The plugin says it is at `value`.
    fn plugin_reported(&mut self, value: f32) {
        if self.moved.is_some() {
            self.reported = Some(value);
        } else {
            self.volume = value;
        }
    }

    /// Once the user has left it alone, take the plugin's word again.
    fn settle(&mut self, now: Instant) {
        if self.moved.is_some_and(|t| now.duration_since(t) >= SETTLE) {
            self.moved = None;
            if let Some(value) = self.reported.take() {
                self.volume = value;
            }
        }
    }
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
    pub log: PluginLog,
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
            log: PluginLog::default(),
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
                    lamp: a.lamp,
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
        let settings = &self.installed.manifest.settings;
        self.log.set_secrets(
            values
                .iter()
                .filter(|(k, _)| {
                    settings
                        .iter()
                        .any(|(key, def)| key == *k && def.kind == SettingKind::Password)
                })
                .map(|(_, v)| v.clone()),
        );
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
                self.record(Level::Info, "plugin started");
            }
            Err(e) => {
                self.state = RunState::Failed(e.to_string());
                self.record(Level::Error, &e.to_string());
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
        self.record(Level::Info, "plugin stopped");
    }

    /// Keep a line from the plugin, or about its starting and stopping.
    pub fn record(&mut self, level: Level, message: &str) {
        self.log.add(level, message);
        // In MixerCraft's own log these are Detailed, apart from problems.
        let lvl = if level <= Level::Warn {
            level
        } else {
            Level::Debug
        };
        crate::log_at!(lvl, "Plugin {}: {message}", self.installed.manifest.id);
    }

    /// Note something that passed between MixerCraft and the plugin, in the plugin's log only.
    /// The text is built only if the log's level asks for it.
    fn note(&mut self, level: Level, text: impl FnOnce() -> String) {
        if self.log.wants(level) {
            self.log.add(level, &text());
        }
    }

    /// Send the plugin something the user did.
    fn tell(&mut self, message: ToPlugin, level: Level, what: impl FnOnce() -> String) {
        if let Some(p) = self.process.as_ref() {
            let _ = p.send(&message);
            self.note(level, what);
        }
    }

    /// Drain plugin events into state. Returns notification texts to show the user.
    pub fn poll(&mut self) -> Vec<String> {
        self.send_waiting();
        let now = Instant::now();
        for a in self.assignments.values_mut() {
            a.settle(now);
        }
        let Some(p) = self.process.as_mut() else {
            return Vec::new();
        };
        let mut notes = Vec::new();
        for ev in p.poll() {
            match ev {
                PluginEvent::Log { level, message } => {
                    self.record(plugin_log::level_of(&level), &message);
                }
                PluginEvent::Notification(m) => {
                    self.note(Level::Debug, || format!("Notification: {m}"));
                    notes.push(format!("{}: {m}", self.installed.manifest.name))
                }
                PluginEvent::Ready => {}
                PluginEvent::AssignmentUpdated { id, name } => {
                    let name = name.map(|n| lookalikes(&n));
                    self.offered += 1;
                    let order = self.offered;
                    if let Some(n) = &name
                        && self.assignments.get(&id).is_none_or(|a| a.name != *n)
                    {
                        self.note(Level::Debug, || format!("Offers the channel {n}"));
                    }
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
                    let name = name.map(|n| lookalikes(&n));
                    self.offered += 1;
                    let order = self.offered;
                    if let Some(n) = &name
                        && self.button_types.get(&id).is_none_or(|b| b.name != *n)
                    {
                        self.note(Level::Debug, || format!("Offers the button action {n}"));
                    }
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
                    self.note(Level::Debug, || format!("Took away {id}"));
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
                    if indicator == IndicatorKind::Volume {
                        self.note(Level::Trace, || format!("{id} is at {:.0}%", level * 100.0));
                    }
                    if let Some(a) = self.assignments.get_mut(&id) {
                        match indicator {
                            IndicatorKind::Volume => a.plugin_reported(level),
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
                PluginEvent::StripLamp { id, on } => {
                    if let Some(a) = self.assignments.get_mut(&id) {
                        a.lamp = Some(on);
                    }
                }
                PluginEvent::SettingsStatus { key, text } => {
                    if self.status_text.get(&key) != Some(&text) {
                        self.note(Level::Info, || format!("Status: {text}"));
                    }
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
                    self.record(Level::Warn, &msg);
                    break;
                }
            }
        }
        notes
    }

    /// Tell the plugin what the user did on one of its screens.
    pub fn send_screen_event(&mut self, screen: &str, element: &str, value: Value) {
        let message = ToPlugin::ScreenEvent {
            screen: screen.into(),
            element: element.into(),
            value,
        };
        // Not the value: a screen may ask for a password.
        self.tell(message, Level::Debug, || {
            format!("Sent: {element} used on the {screen} screen")
        });
    }

    /// Forward a fader move, honouring the plugin's requested throttle. Keeps the local copy in
    /// step so the UI and the engine's pickup logic see the new value immediately.
    pub fn send_volume(&mut self, assignment_id: &str, volume: f32) {
        let Some(a) = self.assignments.get_mut(assignment_id) else {
            return;
        };
        a.user_moved(volume);
        self.send_waiting();
    }

    /// Send the fader positions whose throttle time has passed, so the last one is never lost.
    fn send_waiting(&mut self) {
        let Some(p) = self.process.as_ref() else {
            return;
        };
        let trace = self.log.wants(Level::Trace);
        let mut sent = Vec::new();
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
                if trace {
                    sent.push(format!("Sent: {id} set to {:.0}%", value * 100.0));
                }
            }
        }
        for line in sent {
            self.log.add(Level::Trace, &line);
        }
    }

    /// Tell the plugin one of its buttons was pressed.
    pub fn press(&mut self, id: &str, button: ButtonKind) {
        let message = ToPlugin::Press {
            id: id.into(),
            button,
        };
        self.tell(message, Level::Debug, || {
            format!("Sent: {} button for {id}", button.as_str())
        });
    }

    /// Press one of the plugin's buttons; one that takes a number is given `amount`, or its default.
    pub fn press_button(&mut self, id: &str, amount: Option<u16>) {
        let Some(spec) = self.button_types.get(id).and_then(|b| b.amount.as_ref()) else {
            return self.press(id, ButtonKind::Generic);
        };
        let amount = amount.unwrap_or(spec.default).clamp(spec.min, spec.max);
        let message = ToPlugin::ButtonAmount {
            id: id.into(),
            amount,
        };
        self.tell(message, Level::Debug, || {
            format!("Sent: {id} button with {amount}")
        });
    }

    /// Tell the plugin a button on its settings page was pressed.
    pub fn settings_button(&mut self, key: &str) {
        let message = ToPlugin::SettingsButton { key: key.into() };
        self.tell(message, Level::Debug, || {
            format!("Sent: {key} button on the settings page")
        });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugins_late_answers_do_not_drag_a_control_back() {
        let mut a = PluginAssignment::default();
        a.user_moved(0.50);
        a.user_moved(0.52);
        a.plugin_reported(0.50); // the answer to the first move, arriving late
        assert_eq!(a.volume, 0.52);
        a.plugin_reported(0.53); // the second, rounded by the device
        a.settle(Instant::now());
        assert_eq!(a.volume, 0.52, "still being turned");
        a.settle(Instant::now() + SETTLE);
        assert_eq!(a.volume, 0.53, "then the plugin has the last word");
        a.plugin_reported(0.10);
        assert_eq!(a.volume, 0.10);
    }
}
