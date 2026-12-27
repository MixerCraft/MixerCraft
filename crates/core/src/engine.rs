//! The mapping engine: MIDI in -> [`Command`]s out, and app state in -> [`Feedback`] out.
//!
//! It never touches the OS. The app turns `Command`s into WASAPI calls or plugin events and
//! feeds the resulting state back through [`Engine::set_state`].

use crate::config::{
    ButtonConfig, ButtonMode, FaderConfig, Feed, FeedConfig, LightMode, OutputMode, Pickup,
};
use crate::midi::{MidiAddress, MidiKind, MidiMessage, encode};
use crate::profile::{ButtonRole, ControlKind, IndicatorRole, KnobRole, Profile};
use std::collections::{HashMap, HashSet};

/// What a group is currently assigned to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Target {
    #[default]
    Unassigned,
    /// The default output device: the system master volume.
    Master,
    /// Whichever application has the focused window right now.
    Focus,
    /// An application's audio session, by executable name.
    Session(String),
    /// An audio endpoint, by device id.
    Device(String),
    /// A monitor's brightness, by the id the app gives it (`display1`).
    Monitor(String),
    /// A plugin-provided entry (see `mixercraft-plugin-host`).
    Plugin {
        plugin_id: String,
        assignment_id: String,
    },
    /// Several of the above driven together by one fader (never nested, never containing
    /// `Unassigned`; build one with [`Target::from_list`]).
    Multi(Vec<Target>),
}

impl Target {
    /// The right target for a list: nothing, the single entry, or a `Multi`.
    pub fn from_list(mut list: Vec<Target>) -> Target {
        list.retain(|t| *t != Target::Unassigned);
        let mut flat = Vec::new();
        for t in list {
            match t {
                Target::Multi(inner) => flat.extend(inner),
                other => flat.push(other),
            }
        }
        let mut seen = Vec::new();
        for t in flat {
            if !seen.contains(&t) {
                seen.push(t);
            }
        }
        match seen.len() {
            0 => Target::Unassigned,
            1 => seen.remove(0),
            _ => Target::Multi(seen),
        }
    }

    /// The individual targets: empty when unassigned, one entry for a plain target.
    pub fn members(&self) -> Vec<Target> {
        match self {
            Target::Unassigned => Vec::new(),
            Target::Multi(list) => list.clone(),
            other => vec![other.clone()],
        }
    }
}

/// An instruction for the app. `group` indexes `Profile::groups`; `control` indexes `Profile::controls`.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    SetVolume {
        group: usize,
        target: Target,
        volume: f32,
    },
    ToggleMute {
        group: usize,
        target: Target,
    },
    /// One of the channel's extra knobs moved.
    SetKnob {
        group: usize,
        role: KnobRole,
        target: Target,
        value: f32,
    },
    /// Un-assign when assigned, otherwise assign to whatever has focus.
    ToggleAssign {
        group: usize,
    },
    Run {
        group: usize,
        target: Target,
    },
    Generic {
        control: usize,
    },
    /// A spare button went down or up (whatever its press mode), for double-press and hold detection.
    GenericEdge {
        control: usize,
        down: bool,
    },
}

/// A message to send back to the device.
#[derive(Debug, Clone, PartialEq)]
pub struct Feedback(pub MidiMessage);

/// What one mixer channel is doing.
#[derive(Debug, Clone, Default)]
struct GroupState {
    target: Target,
    volume: f32,
    meter: f32,
    muted: bool,
    running: bool,
    /// The target exists right now (assigned and found). Inactive groups show dark indicators.
    active: bool,
    /// Nothing exists right now, but a volume and mute are remembered for when it does.
    held: bool,
    /// Fader position last seen, for pickup.
    last_fader: Option<f32>,
    /// Whether the physical fader currently "owns" the volume.
    engaged: bool,
    /// The extra knobs, by `KnobRole`.
    knobs: [KnobState; 4],
    /// The target is a light: its mute lights show "on" rather than "muted".
    light: bool,
}

/// One of a channel's extra knobs.
#[derive(Debug, Clone, Copy, Default)]
struct KnobState {
    value: f32,
    /// Where the physical knob was last, and whether it has picked up the value.
    last: Option<f32>,
    engaged: bool,
}

/// What an incoming MIDI message is connected to.
#[derive(Debug, Clone, Copy)]
enum InBind {
    Fader {
        group: usize,
        control: usize,
    },
    Button {
        group: usize,
        role: ButtonRole,
        control: usize,
    },
    Knob {
        group: usize,
        role: KnobRole,
        control: usize,
    },
    Generic {
        control: usize,
    },
}

/// What decides an indicator's value.
#[derive(Debug, Clone, Copy)]
enum Source {
    Group(usize, IndicatorRole),
    /// A spare button's own LED: lit while it has an action.
    Generic(usize),
    /// Defined by the profile but driven by nothing: kept dark.
    Orphan,
}

/// A light, ring or meter on the controller.
#[derive(Debug, Clone, Copy)]
struct IndBind {
    source: Source,
    /// The button whose settings decide when this light is on (a role light of a mute, assign or run
    /// button, or a spare button's own light).
    button: Option<usize>,
    /// For a level light: what it shows and whether it is inverted (defaults to the role's own).
    feed: FeedConfig,
    address: MidiAddress,
    min: u16,
    max: u16,
}

/// Turns MIDI messages into commands, and state into feedback.
pub struct Engine {
    profile: Profile,
    state: Vec<GroupState>,
    generic_lit: std::collections::HashSet<usize>,
    /// Per-control settings, by control id (see [`Engine::set_configs`]).
    button_cfg: HashMap<String, ButtonConfig>,
    fader_cfg: HashMap<String, FaderConfig>,
    /// The settings of each group's volume fader.
    group_fader: Vec<FaderConfig>,
    /// Buttons held down right now, and buttons whose own on/off switch is on (by control index).
    pressed: HashSet<usize>,
    toggled: HashSet<usize>,
    inputs: HashMap<MidiAddress, Vec<InBind>>,
    indicators: Vec<IndBind>,
    /// Soft-takeover for non-motorised absolute faders: ignore the fader until it reaches the
    /// current volume, so the volume never jumps. (Endless encoders never need it.)
    pub pickup: bool,
}

/// How close (in 0..1) a fader must get to the current volume to count as "reached".
const PICKUP_WINDOW: f32 = 0.03;

impl Engine {
    /// An engine for a profile.
    pub fn new(profile: Profile) -> Self {
        let mut e = Self {
            profile,
            state: Vec::new(),
            generic_lit: std::collections::HashSet::new(),
            button_cfg: HashMap::new(),
            fader_cfg: HashMap::new(),
            group_fader: Vec::new(),
            pressed: HashSet::new(),
            toggled: HashSet::new(),
            inputs: HashMap::new(),
            indicators: Vec::new(),
            pickup: true,
        };
        e.rebuild();
        e
    }

    /// Work out the MIDI connections again after the profile or settings change.
    fn rebuild(&mut self) {
        let p = &self.profile;
        let by_id: HashMap<&str, usize> = p
            .controls
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.as_str(), i))
            .collect();
        let bcfg = |ci: usize| self.button_cfg.get(&p.controls[ci].id);
        let mut inputs: HashMap<MidiAddress, Vec<InBind>> = HashMap::new();
        let mut indicators = Vec::new();
        let mut group_fader = Vec::new();

        let light_role = |r: ButtonRole| match r {
            ButtonRole::Mute => IndicatorRole::Mute,
            ButtonRole::Assign => IndicatorRole::Assign,
            ButtonRole::Run => IndicatorRole::Run,
        };
        // Which button decides each role light, and which lights the user moved to another address.
        let mut role_button: HashMap<(usize, IndicatorRole), usize> = HashMap::new();
        for (gi, g) in p.groups.iter().enumerate() {
            for role in [ButtonRole::Mute, ButtonRole::Assign, ButtonRole::Run] {
                if let Some(&ci) = g.buttons(role).iter().find_map(|id| by_id.get(id.as_str()))
                    && matches!(p.controls[ci].kind, ControlKind::Button(_))
                {
                    role_button.insert((gi, light_role(role)), ci);
                }
            }
        }

        for (gi, g) in p.groups.iter().enumerate() {
            let fader_ci = g
                .volume
                .iter()
                .filter_map(|id| by_id.get(id.as_str()).copied())
                .find(|&ci| matches!(p.controls[ci].kind, ControlKind::Fader(_)));
            let fcfg = fader_ci
                .and_then(|ci| self.fader_cfg.get(&p.controls[ci].id))
                .cloned()
                .unwrap_or_default();
            // A light following "Profile default" takes what the profile's Lights tab says.
            let ring = fcfg.ring.over(p.lights.volume);
            let meter = fcfg.meter.over(p.lights.meter);
            for id in &g.volume {
                if let Some(&ci) = by_id.get(id.as_str())
                    && matches!(p.controls[ci].kind, ControlKind::Fader(_))
                {
                    inputs
                        .entry(p.controls[ci].address)
                        .or_default()
                        .push(InBind::Fader {
                            group: gi,
                            control: ci,
                        });
                }
            }
            for role in KnobRole::ALL {
                for id in g.knobs.get(role) {
                    if let Some(&ci) = by_id.get(id.as_str())
                        && matches!(p.controls[ci].kind, ControlKind::Fader(_))
                    {
                        inputs
                            .entry(p.controls[ci].address)
                            .or_default()
                            .push(InBind::Knob {
                                group: gi,
                                role,
                                control: ci,
                            });
                    }
                }
            }
            for role in [ButtonRole::Mute, ButtonRole::Assign, ButtonRole::Run] {
                for id in g.buttons(role) {
                    if let Some(&ci) = by_id.get(id.as_str())
                        && matches!(p.controls[ci].kind, ControlKind::Button(_))
                    {
                        inputs
                            .entry(p.controls[ci].address)
                            .or_default()
                            .push(InBind::Button {
                                group: gi,
                                role,
                                control: ci,
                            });
                    }
                }
            }
            for role in [
                IndicatorRole::Volume,
                IndicatorRole::Meter,
                IndicatorRole::Mute,
                IndicatorRole::Assign,
                IndicatorRole::Run,
            ] {
                // A light moved to another address by the user replaces the profile's own.
                let moved = role_button
                    .get(&(gi, role))
                    .and_then(|&ci| bcfg(ci).and_then(|c| c.indicator).map(|a| (ci, a)));
                if let Some((ci, address)) = moved {
                    let max = match &p.controls[ci].kind {
                        ControlKind::Button(b) => u16::from(b.push_value),
                        _ => 127,
                    };
                    indicators.push(IndBind {
                        source: Source::Group(gi, role),
                        button: Some(ci),
                        feed: FeedConfig::default(),
                        address,
                        min: 0,
                        max,
                    });
                    continue;
                }
                if role == IndicatorRole::Volume && fcfg.feedback.is_some() {
                    continue;
                }
                for id in g.indicators(role) {
                    let Some(&ci) = by_id.get(id.as_str()) else {
                        continue;
                    };
                    let c = &p.controls[ci];
                    let button = role_button.get(&(gi, role)).copied();
                    match &c.kind {
                        ControlKind::Indicator(i) => indicators.push(IndBind {
                            source: Source::Group(gi, role),
                            button,
                            feed: match role {
                                IndicatorRole::Volume => ring,
                                IndicatorRole::Meter => meter,
                                _ => FeedConfig::default(),
                            },
                            address: c.address,
                            min: i.min,
                            max: i.max,
                        }),
                        // A button listed as its own indicator ("automatic"): same address, LED on = push value.
                        ControlKind::Button(b) => indicators.push(IndBind {
                            source: Source::Group(gi, role),
                            button,
                            feed: match role {
                                IndicatorRole::Volume => ring,
                                IndicatorRole::Meter => meter,
                                _ => FeedConfig::default(),
                            },
                            address: c.address,
                            min: 0,
                            max: u16::from(b.push_value),
                        }),
                        ControlKind::Fader(_) => {}
                    }
                }
            }
            // The fader's own feedback address and extra outputs.
            let span = |a: MidiAddress| {
                if a.kind == MidiKind::PitchBend {
                    16256
                } else {
                    127
                }
            };
            if let Some(address) = fcfg.feedback {
                indicators.push(IndBind {
                    source: Source::Group(gi, IndicatorRole::Volume),
                    button: None,
                    feed: ring,
                    address,
                    min: 0,
                    max: span(address),
                });
            }
            for out in fcfg.outputs.iter().filter(|o| o.enabled) {
                indicators.push(IndBind {
                    source: Source::Group(gi, IndicatorRole::Volume),
                    button: None,
                    feed: FeedConfig {
                        feed: match out.mode {
                            OutputMode::Value => Feed::Value,
                            OutputMode::Audio => Feed::Audio,
                            OutputMode::AlwaysOn => Feed::AlwaysOn,
                        },
                        invert: out.invert,
                    },
                    address: out.address,
                    min: out.low.unwrap_or(0),
                    max: out.high.unwrap_or(span(out.address)),
                });
            }
            group_fader.push(fcfg);
        }
        let generic = p.generic_buttons();
        for &ci in &generic {
            inputs
                .entry(p.controls[ci].address)
                .or_default()
                .push(InBind::Generic { control: ci });
            if let ControlKind::Button(b) = &p.controls[ci].kind {
                let moved = bcfg(ci).and_then(|c| c.indicator);
                if let Some(address) = moved {
                    indicators.push(IndBind {
                        source: Source::Generic(ci),
                        button: Some(ci),
                        feed: FeedConfig::default(),
                        address,
                        min: 0,
                        max: u16::from(b.push_value),
                    });
                } else if b.auto_indicator {
                    indicators.push(IndBind {
                        source: Source::Generic(ci),
                        button: Some(ci),
                        feed: FeedConfig::default(),
                        address: p.controls[ci].address,
                        min: 0,
                        max: u16::from(b.push_value),
                    });
                }
            }
        }
        // Anything the profile can light that nothing drives must not be left lit from an earlier session.
        let driven: std::collections::HashSet<MidiAddress> =
            indicators.iter().map(|i| i.address).collect();
        let mut dark: std::collections::HashSet<MidiAddress> = std::collections::HashSet::new();
        for (ci, c) in p.controls.iter().enumerate() {
            let lights = match &c.kind {
                ControlKind::Indicator(_) => true,
                // A button whose light the user moved elsewhere no longer owns its own address.
                ControlKind::Button(b) => {
                    b.auto_indicator && bcfg(ci).is_none_or(|c| c.indicator.is_none())
                }
                ControlKind::Fader(_) => false,
            };
            if lights && !driven.contains(&c.address) && dark.insert(c.address) {
                let (min, max) = match &c.kind {
                    ControlKind::Indicator(i) => (i.min, i.max),
                    _ => (0, 0),
                };
                indicators.push(IndBind {
                    source: Source::Orphan,
                    button: None,
                    feed: FeedConfig::default(),
                    address: c.address,
                    min,
                    max,
                });
            }
        }

        self.inputs = inputs;
        self.indicators = indicators;
        self.group_fader = group_fader;
        let pickup = self.pickup;
        self.state
            .resize_with(self.profile.groups.len(), || GroupState {
                engaged: !pickup,
                ..GroupState::default()
            });
        self.state.truncate(self.profile.groups.len());
    }

    /// Give the engine the per-control settings (by control id) and apply them. Controls without an entry
    /// behave as the profile says.
    pub fn set_configs(
        &mut self,
        buttons: HashMap<String, ButtonConfig>,
        faders: HashMap<String, FaderConfig>,
    ) {
        self.button_cfg = buttons;
        self.fader_cfg = faders;
        self.rebuild();
    }

    /// The settings of a button, or the defaults.
    fn button_config(&self, control: usize) -> ButtonConfig {
        self.button_cfg
            .get(&self.profile.controls[control].id)
            .cloned()
            .unwrap_or_default()
    }

    /// Whether a button is held down right now (for a live display).
    pub fn is_pressed(&self, control: usize) -> bool {
        self.pressed.contains(&control)
    }

    /// Whether a button's own on/off switch (Toggle light modes) is on.
    pub fn is_toggled(&self, control: usize) -> bool {
        self.toggled.contains(&control)
    }

    /// The profile in use.
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// Edit the profile (the profile editor). Group state is kept by position; bindings are rebuilt.
    pub fn edit_profile(&mut self, f: impl FnOnce(&mut Profile)) {
        f(&mut self.profile);
        self.rebuild();
    }

    /// Remove a group, keeping every later group's state (so targets don't shift onto the wrong strip).
    pub fn remove_group(&mut self, index: usize) {
        if index < self.profile.groups.len() {
            self.profile.groups.remove(index);
            self.state.remove(index);
            self.rebuild();
        }
    }

    /// Names of what a message is bound to, for the MIDI monitor. Empty means unmapped.
    pub fn describe(&self, msg: MidiMessage) -> Vec<String> {
        let Some(binds) = self.inputs.get(&msg.address()) else {
            return Vec::new();
        };
        binds
            .iter()
            .map(|b| match *b {
                InBind::Fader { group, control } => format!(
                    "{} › {} volume",
                    self.profile.controls[control].name, self.profile.groups[group].name
                ),
                InBind::Knob {
                    group,
                    role,
                    control,
                } => format!(
                    "{} › {} {}",
                    self.profile.controls[control].name,
                    self.profile.groups[group].name,
                    role.label().to_lowercase()
                ),
                InBind::Button { group, role, .. } => format!(
                    "{} {}",
                    self.profile.groups[group].name,
                    format!("{role:?}").to_lowercase()
                ),
                InBind::Generic { control } => self.profile.controls[control].name.clone(),
            })
            .collect()
    }

    /// What a channel controls.
    pub fn target(&self, group: usize) -> &Target {
        self.state
            .get(group)
            .map_or(&Target::Unassigned, |s| &s.target)
    }

    /// What a strip should display: volume, muted, running, meter.
    /// Every individual target any group uses.
    pub fn target_members_all(&self) -> Vec<Target> {
        self.state.iter().flat_map(|s| s.target.members()).collect()
    }

    /// Where the physical fader last was (0..1), if it has moved, and whether it currently
    /// controls the volume (false while it is still "picking up" the on-screen value).
    pub fn hardware_fader(&self, group: usize) -> Option<(f32, bool)> {
        let cfg = self.group_fader.get(group);
        self.state.get(group).and_then(|s| {
            s.last_fader
                .map(|v| (cfg.map_or(v, |c| c.volume_of(v)), s.engaged))
        })
    }

    /// Where the physical fader last was along its travel (0..1), before any curve is applied.
    pub fn fader_position(&self, group: usize) -> Option<f32> {
        self.state.get(group).and_then(|s| s.last_fader)
    }

    /// A channel's volume, mute, assigned state and level.
    pub fn view(&self, group: usize) -> (f32, bool, bool, f32) {
        self.state.get(group).map_or((0.0, false, false, 0.0), |s| {
            (s.volume, s.muted, s.running, s.meter)
        })
    }

    /// Whether the group's target exists right now.
    pub fn is_active(&self, group: usize) -> bool {
        self.state.get(group).is_some_and(|s| s.active)
    }

    /// Change what a channel controls.
    pub fn set_target(&mut self, group: usize, target: Target) {
        if let Some(s) = self.state.get_mut(group) {
            s.target = target;
            // A new target has its own volume; the fader must re-engage.
            s.engaged = !self.pickup;
            for k in &mut s.knobs {
                k.engaged = !self.pickup;
            }
        }
    }

    /// Report the real state of a group's target. Call whenever it changes (including when the user
    /// moves a volume slider in Windows), then send `feedback()` to the device.
    pub fn set_state(&mut self, group: usize, volume: f32, muted: bool, running: bool) {
        let Some(s) = self.state.get_mut(group) else {
            return;
        };
        s.volume = volume.clamp(0.0, 1.0);
        s.muted = muted;
        s.running = running;
    }

    /// Report the value (0..1) behind one of a channel's extra knobs.
    pub fn set_knob(&mut self, group: usize, role: KnobRole, value: f32) {
        if let Some(s) = self.state.get_mut(group) {
            s.knobs[role as usize].value = value.clamp(0.0, 1.0);
        }
    }

    /// Say that a channel controls a light. Its mute lights then show that it is on.
    pub fn set_light(&mut self, group: usize, light: bool) {
        if let Some(s) = self.state.get_mut(group) {
            s.light = light;
        }
    }

    /// Whether a group's target exists right now. An unassigned group, or one whose app has closed,
    /// is inactive and its volume and meter indicators go dark.
    pub fn set_active(&mut self, group: usize, active: bool) {
        if let Some(s) = self.state.get_mut(group) {
            s.active = active;
        }
    }

    /// Say that a channel's apps are closed but their volume and mute are remembered. Its volume and
    /// mute indicators then go on showing those, as they can still be changed.
    pub fn set_held(&mut self, group: usize, held: bool) {
        if let Some(s) = self.state.get_mut(group) {
            s.held = held;
        }
    }

    /// Light (or darken) a spare button's own LED: lit while it has an action assigned.
    pub fn set_generic_lit(&mut self, control: usize, lit: bool) {
        if lit {
            self.generic_lit.insert(control);
        } else {
            self.generic_lit.remove(&control);
        }
    }

    /// Record a channel's current level.
    pub fn set_meter(&mut self, group: usize, level: f32) {
        if let Some(s) = self.state.get_mut(group) {
            s.meter = level.clamp(0.0, 1.0);
        }
    }

    /// Feed one incoming MIDI message; returns what the app should do.
    pub fn handle_midi(&mut self, msg: MidiMessage) -> Vec<Command> {
        let Some(binds) = self.inputs.get(&msg.address()).cloned() else {
            return Vec::new();
        };
        let (raw, pressed) = (msg.raw(), msg.is_press());
        let mut out = Vec::new();
        for bind in binds {
            match bind {
                InBind::Fader { group, control } => {
                    if let Some(volume) = self.fader_moved(group, control, raw) {
                        out.push(Command::SetVolume {
                            group,
                            target: self.state[group].target.clone(),
                            volume,
                        });
                    }
                }
                InBind::Knob {
                    group,
                    role,
                    control,
                } => {
                    if let Some(value) = self.knob_moved(group, role, control, raw) {
                        out.push(Command::SetKnob {
                            group,
                            role,
                            target: self.state[group].target.clone(),
                            value,
                        });
                    }
                }
                InBind::Button {
                    group,
                    role,
                    control,
                } => {
                    if !self.button_acts(control, pressed) {
                        continue;
                    }
                    let target = self.state[group].target.clone();
                    let assigned = target != Target::Unassigned;
                    match role {
                        ButtonRole::Assign => out.push(Command::ToggleAssign { group }),
                        ButtonRole::Mute if assigned => {
                            out.push(Command::ToggleMute { group, target })
                        }
                        ButtonRole::Run if assigned => out.push(Command::Run { group, target }),
                        _ => {}
                    }
                }
                InBind::Generic { control } => {
                    out.push(Command::GenericEdge {
                        control,
                        down: pressed,
                    });
                    if self.button_acts(control, pressed) {
                        out.push(Command::Generic { control });
                    }
                }
            }
        }
        out
    }

    /// Track a button going down or up, and say whether this message should make it act (its mode).
    fn button_acts(&mut self, control: usize, down: bool) -> bool {
        if down {
            self.pressed.insert(control);
        } else {
            self.pressed.remove(&control);
        }
        let acts = match self.button_config(control).mode {
            ButtonMode::Press => down,
            ButtonMode::Release => !down,
            ButtonMode::Latching => true,
        };
        if acts {
            // The button's own on/off switch (for the Toggle light modes) flips whenever it acts.
            if !self.toggled.insert(control) {
                self.toggled.remove(&control);
            }
        }
        acts
    }

    /// Returns the volume to apply, or `None` (ignored, or not yet picked up).
    fn fader_moved(&mut self, group: usize, control: usize, raw: u16) -> Option<f32> {
        let c = &self.profile.controls[control];
        let ControlKind::Fader(fader) = &c.kind else {
            return None;
        };
        let cfg = self.fader_cfg.get(&c.id).cloned().unwrap_or_default();
        let (kind, fader) = (c.address.kind, fader.clone());
        let pickup = match cfg.pickup {
            Pickup::Default => self.pickup,
            Pickup::On => true,
            Pickup::Off => false,
        };
        let s = &mut self.state[group];

        if let Some(rel) = fader.relative {
            // Endless encoder: nudge the fader position (through the curve); nothing to pick up.
            let ticks = rel.ticks(raw)?;
            if s.target == Target::Unassigned {
                return None;
            }
            let pos = cfg.position_of(s.volume);
            let moved = (pos + ticks as f32 / f32::from(rel.steps.max(1))).clamp(0.0, 1.0);
            let v = cfg.volume_of(moved).clamp(0.0, 1.0);
            s.volume = v;
            return Some(v);
        }

        let (lo, hi) = fader.range(kind);
        let span = f32::from(hi.saturating_sub(lo).max(1));
        let value = ((f32::from(raw) - f32::from(lo)) / span).clamp(0.0, 1.0);
        let previous = s.last_fader.replace(value);
        let volume = cfg.volume_of(value);
        if !pickup || s.engaged {
            s.engaged = true;
            return Some(volume);
        }
        let reached = (volume - s.volume).abs() <= PICKUP_WINDOW;
        let crossed =
            previous.is_some_and(|p| (cfg.volume_of(p) - s.volume) * (volume - s.volume) <= 0.0);
        if reached || crossed {
            s.engaged = true;
            Some(volume)
        } else {
            None
        }
    }

    /// Like [`Engine::fader_moved`] for an extra knob: straight through, with no curve.
    fn knob_moved(
        &mut self,
        group: usize,
        role: KnobRole,
        control: usize,
        raw: u16,
    ) -> Option<f32> {
        let c = &self.profile.controls[control];
        let ControlKind::Fader(fader) = &c.kind else {
            return None;
        };
        let pickup = match self.fader_cfg.get(&c.id).map(|f| f.pickup) {
            Some(Pickup::On) => true,
            Some(Pickup::Off) => false,
            _ => self.pickup,
        };
        let (kind, fader) = (c.address.kind, fader.clone());
        let s = &mut self.state[group];
        if s.target == Target::Unassigned {
            return None;
        }
        let k = &mut s.knobs[role as usize];
        if let Some(rel) = fader.relative {
            let ticks = rel.ticks(raw)?;
            k.value = (k.value + ticks as f32 / f32::from(rel.steps.max(1))).clamp(0.0, 1.0);
            return Some(k.value);
        }
        let (lo, hi) = fader.range(kind);
        let span = f32::from(hi.saturating_sub(lo).max(1));
        let value = ((f32::from(raw) - f32::from(lo)) / span).clamp(0.0, 1.0);
        let previous = k.last.replace(value);
        let reached = (value - k.value).abs() <= PICKUP_WINDOW;
        let crossed = previous.is_some_and(|p| (p - k.value) * (value - k.value) <= 0.0);
        if !pickup || k.engaged || reached || crossed {
            k.engaged = true;
            k.value = value;
            Some(value)
        } else {
            None
        }
    }

    /// Everything the device should currently show, for every indicator the profile defines.
    pub fn feedback(&self) -> Vec<Feedback> {
        self.indicators
            .iter()
            .map(|ind| {
                // "Dark": LEDs and rings go to 0. A motor fader or a meter has no off, so it rests at its minimum.
                let dark = match ind.address.kind {
                    MidiKind::PitchBend | MidiKind::ChannelPressure => ind.min,
                    MidiKind::ControlChange | MidiKind::Note => 0,
                };
                let cfg = ind.button.map(|b| self.button_config(b));
                let mut light = cfg.as_ref().map_or(LightMode::Default, |c| c.light);
                if light == LightMode::Default {
                    let defaults = &self.profile.lights;
                    light = match ind.source {
                        Source::Generic(_) => defaults.other,
                        Source::Group(_, IndicatorRole::Mute) => defaults.mute,
                        Source::Group(_, IndicatorRole::Assign) => defaults.assign,
                        Source::Group(_, IndicatorRole::Run) => defaults.run,
                        _ => LightMode::Default,
                    };
                }
                let value = match ind.source {
                    Source::Orphan => dark,
                    Source::Generic(control) => {
                        let mapped = self.generic_lit.contains(&control);
                        let held = self.pressed.contains(&control);
                        let flipped = self.toggled.contains(&control);
                        let lit = match light {
                            LightMode::Default | LightMode::WhenMapped => mapped,
                            LightMode::Disabled => false,
                            LightMode::WhenOn | LightMode::WhilePressed => held,
                            LightMode::WhenOff => mapped && !held,
                            LightMode::Toggle => flipped,
                            LightMode::InvertedToggle => !flipped,
                            LightMode::AlwaysOn => true,
                        };
                        if lit { ind.max } else { dark }
                    }
                    Source::Group(g, role) => {
                        let s = &self.state[g];
                        let fader = &self.group_fader[g];
                        let scale = |v: f32| {
                            (f32::from(ind.min)
                                + (f32::from(ind.max) - f32::from(ind.min)) * v.clamp(0.0, 1.0))
                            .round() as u16
                        };
                        let on = |b: bool| if b { ind.max } else { ind.min };
                        match role {
                            IndicatorRole::Volume | IndicatorRole::Meter => {
                                // What the light shows: the fader's value or the live level (or neither),
                                // as set for it, else as the profile has it.
                                let feed = match (ind.feed.feed, role) {
                                    (Feed::Default, IndicatorRole::Meter) => Feed::Audio,
                                    (Feed::Default, _) => Feed::Value,
                                    (f, _) => f,
                                };
                                let level = match feed {
                                    Feed::Value if s.active || s.held => {
                                        Some(fader.position_of(s.volume))
                                    }
                                    Feed::Audio if s.active => Some(s.meter),
                                    Feed::AlwaysOn => Some(1.0),
                                    _ => None,
                                };
                                match level {
                                    Some(l) if ind.feed.invert => scale(1.0 - l),
                                    Some(l) => scale(l),
                                    None => dark,
                                }
                            }
                            _ => {
                                // A mute, assign or run light: the state it shows by default, or
                                // whatever the button's light setting asks for.
                                let (state, mapped, needs_active) = match role {
                                    // A muted light is one that is off.
                                    IndicatorRole::Mute => {
                                        (s.muted != s.light, s.target != Target::Unassigned, true)
                                    }
                                    IndicatorRole::Run => {
                                        (s.running, s.target != Target::Unassigned, true)
                                    }
                                    _ => (s.target != Target::Unassigned, true, false),
                                };
                                let remembered = s.held && role == IndicatorRole::Mute;
                                let live = !needs_active || s.active || remembered;
                                let held = ind.button.is_some_and(|b| self.pressed.contains(&b));
                                let flipped = ind.button.is_some_and(|b| self.toggled.contains(&b));
                                on(match light {
                                    LightMode::Default | LightMode::WhenOn => live && state,
                                    LightMode::Disabled => false,
                                    LightMode::WhenMapped => mapped,
                                    LightMode::WhenOff => live && !state,
                                    LightMode::Toggle => flipped,
                                    LightMode::InvertedToggle => !flipped,
                                    LightMode::WhilePressed => held,
                                    LightMode::AlwaysOn => true,
                                })
                            }
                        }
                    }
                };
                Feedback(encode(ind.address, value))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn target_lists_collapse_sensibly() {
        let a = Target::Session("a.exe".into());
        let b = Target::Session("b.exe".into());
        assert_eq!(Target::from_list(vec![]), Target::Unassigned);
        assert_eq!(
            Target::from_list(vec![Target::Unassigned]),
            Target::Unassigned
        );
        assert_eq!(Target::from_list(vec![a.clone()]), a);
        assert_eq!(
            Target::from_list(vec![a.clone(), b.clone(), a.clone()]),
            Target::Multi(vec![a.clone(), b.clone()])
        );
        assert_eq!(
            Target::Multi(vec![a.clone(), b.clone()]).members(),
            vec![a, b]
        );
        assert!(Target::Unassigned.members().is_empty());
    }

    use super::*;
    use crate::mmprofile;

    const SAMPLE: &str = include_str!("../tests/fixtures/x-touch-mini.json");

    fn engine() -> Engine {
        Engine::new(mmprofile::import(SAMPLE).unwrap().profile)
    }
    fn cc(channel: u8, controller: u8, value: u8) -> MidiMessage {
        MidiMessage::ControlChange {
            channel,
            controller,
            value,
        }
    }
    fn note_on(note: u8) -> MidiMessage {
        MidiMessage::NoteOn {
            channel: 0,
            note,
            velocity: 127,
        }
    }
    fn app(id: &str) -> Target {
        Target::Session(id.into())
    }

    #[test]
    fn endless_knob_nudges_volume_up_and_down() {
        let mut e = engine();
        e.set_target(0, app("spotify.exe"));
        e.set_state(0, 0.5, false, true);
        let up = e.handle_midi(cc(0, 16, 1));
        let Command::SetVolume { volume, .. } = up[0] else {
            panic!("{up:?}")
        };
        assert!((volume - (0.5 + 1.0 / 127.0)).abs() < 1e-5);
        // A faster turn (value 65+n means n ticks down) moves further, and compounds from the last value.
        let Command::SetVolume { volume: v2, .. } = e.handle_midi(cc(0, 16, 67))[0] else {
            panic!()
        };
        assert!((v2 - (volume - 3.0 / 127.0)).abs() < 1e-5);
        // Values that are neither up nor down are ignored.
        assert!(e.handle_midi(cc(0, 16, 64)).is_empty());
    }

    #[test]
    fn a_second_knob_drives_only_its_own_role() {
        // The second knob of the controller also turns the first channel's gain and temperature.
        let mut p = mmprofile::import(SAMPLE).unwrap().profile;
        let knob = p.groups[1].volume[0].clone();
        p.groups[0].knobs.gain = vec![knob.clone()];
        p.groups[0].knobs.temperature = vec![knob];
        p.groups[1].volume.clear();
        let mut e = Engine::new(p);
        e.set_target(0, app("spotify.exe"));
        e.set_knob(0, KnobRole::Gain, 0.5);
        e.set_knob(0, KnobRole::Temperature, 0.2);
        let out = e.handle_midi(cc(0, 17, 1));
        let values: Vec<(KnobRole, f32)> = out
            .iter()
            .filter_map(|c| match c {
                Command::SetKnob { role, value, .. } => Some((*role, *value)),
                _ => None,
            })
            .collect();
        assert_eq!(values.len(), 2, "{out:?}");
        assert!((values[0].1 - (0.5 + 1.0 / 127.0)).abs() < 1e-5);
        assert!((values[1].1 - (0.2 + 1.0 / 127.0)).abs() < 1e-5);
    }

    #[test]
    fn a_light_channels_mute_light_shows_that_it_is_on() {
        let mut e = engine();
        e.set_target(0, app("lamp"));
        e.set_active(0, true);
        let lights = |e: &Engine| e.feedback();
        e.set_state(0, 0.5, true, true);
        let muted_sound = lights(&e);
        e.set_state(0, 0.5, false, true);
        let playing_sound = lights(&e);
        assert_ne!(muted_sound, playing_sound);
        // As a light, "not muted" (on) lights what "muted" lights for sound.
        e.set_light(0, true);
        assert_eq!(lights(&e), muted_sound);
    }

    #[test]
    fn knob_on_an_unassigned_group_does_nothing() {
        assert!(engine().handle_midi(cc(0, 16, 1)).is_empty());
    }

    #[test]
    fn pitch_fader_spans_zero_to_16256_and_respects_its_channel() {
        let mut e = engine();
        e.pickup = false;
        e.set_target(8, app("chrome.exe"));
        let top = MidiMessage::PitchBend {
            channel: 8,
            value: 16256,
        };
        let Command::SetVolume { group, volume, .. } = e.handle_midi(top)[0] else {
            panic!()
        };
        assert_eq!((group, volume), (8, 1.0));
        let half = MidiMessage::PitchBend {
            channel: 8,
            value: 8128,
        };
        let Command::SetVolume { volume, .. } = e.handle_midi(half)[0] else {
            panic!()
        };
        assert!((volume - 0.5).abs() < 1e-4);
        assert!(
            e.handle_midi(MidiMessage::PitchBend {
                channel: 0,
                value: 100
            })
            .is_empty(),
            "wrong channel"
        );
    }

    #[test]
    fn pickup_applies_to_the_absolute_fader_only() {
        let mut e = engine();
        e.set_target(8, app("chrome.exe"));
        e.set_state(8, 0.5, false, true);
        assert!(
            e.handle_midi(MidiMessage::PitchBend {
                channel: 8,
                value: 0
            })
            .is_empty(),
            "far from current volume"
        );
        assert!(
            e.handle_midi(MidiMessage::PitchBend {
                channel: 8,
                value: 4000
            })
            .is_empty()
        );
        assert_eq!(
            e.handle_midi(MidiMessage::PitchBend {
                channel: 8,
                value: 12000
            })
            .len(),
            1,
            "swept past the current volume"
        );
        assert_eq!(
            e.handle_midi(MidiMessage::PitchBend {
                channel: 8,
                value: 0
            })
            .len(),
            1,
            "now engaged"
        );
    }

    #[test]
    fn buttons_follow_group_roles() {
        let mut e = engine();
        // "Knob 1 Press" (note 32) is Knob 1's assign button; "Knob 1 Button" (note 89) is mute.
        assert!(e.handle_midi(note_on(89)).is_empty(), "mute needs a target");
        assert_eq!(
            e.handle_midi(note_on(32)),
            vec![Command::ToggleAssign { group: 0 }]
        );
        e.set_target(0, Target::Device("dev".into()));
        assert!(matches!(
            e.handle_midi(note_on(89))[..],
            [Command::ToggleMute { group: 0, .. }]
        ));
        // Layer B (note 85) mutes the Fader group; Layer A (84) assigns it.
        e.set_target(8, app("a.exe"));
        assert!(matches!(
            e.handle_midi(note_on(85))[..],
            [Command::ToggleMute { group: 8, .. }]
        ));
        assert_eq!(
            e.handle_midi(note_on(84)),
            vec![Command::ToggleAssign { group: 8 }]
        );
    }

    #[test]
    fn unused_buttons_become_generic_commands() {
        let mut e = engine();
        // Media Play is CC? No: a button on note 94.
        let cmds = e.handle_midi(note_on(94));
        let [
            Command::GenericEdge { down: true, .. },
            Command::Generic { control },
        ] = cmds[..]
        else {
            panic!("{cmds:?}")
        };
        assert_eq!(e.profile().controls[control].name, "Media Play");
        // Releases do nothing but report the button coming up.
        assert_eq!(
            e.handle_midi(MidiMessage::NoteOff {
                channel: 0,
                note: 94,
                velocity: 0
            }),
            vec![Command::GenericEdge {
                control,
                down: false
            }]
        );
    }

    #[test]
    fn feedback_drives_ring_leds_and_button_leds() {
        let mut e = engine();
        e.set_target(0, app("a.exe"));
        e.set_active(0, true);
        e.set_state(0, 0.0, false, false);
        let fb = e.feedback();
        // Knob 1's LED ring (CC 48) spans 33..=43 with the volume.
        assert!(fb.contains(&Feedback(cc(0, 48, 33))));
        e.set_state(0, 1.0, true, false);
        let fb = e.feedback();
        assert!(fb.contains(&Feedback(cc(0, 48, 43))), "ring at full volume");
        assert!(
            fb.contains(&Feedback(MidiMessage::NoteOn {
                channel: 0,
                note: 89,
                velocity: 127
            })),
            "mute LED on"
        );
        assert!(
            fb.contains(&Feedback(MidiMessage::NoteOn {
                channel: 0,
                note: 84,
                velocity: 0
            })) || e.target(8) == &Target::Unassigned
        );
        // Assigning the Fader group lights its Layer A auto-indicator, even before the app is found.
        e.set_target(8, app("b.exe"));
        assert!(e.feedback().contains(&Feedback(MidiMessage::NoteOn {
            channel: 0,
            note: 84,
            velocity: 127
        })));
    }

    fn value_at(fb: &[Feedback], addr: MidiAddress) -> Option<u8> {
        fb.iter()
            .find(|f| f.0.address() == addr)
            .map(|f| f.0.raw() as u8)
    }
    fn cc_addr(n: u8) -> MidiAddress {
        MidiAddress {
            kind: crate::MidiKind::ControlChange,
            channel: 0,
            number: n,
        }
    }
    fn note_addr(n: u8) -> MidiAddress {
        MidiAddress {
            kind: crate::MidiKind::Note,
            channel: 0,
            number: n,
        }
    }

    #[test]
    fn unassigned_groups_are_completely_dark() {
        let mut e = engine();
        // Nothing assigned: every knob ring is off (0), not parked at its minimum (33).
        let fb = e.feedback();
        for ring in 48..=55 {
            assert_eq!(value_at(&fb, cc_addr(ring)), Some(0), "ring CC {ring}");
        }
        for mute_led in [89, 90, 40, 41, 42, 43, 44, 45, 85] {
            assert_eq!(
                value_at(&fb, note_addr(mute_led)),
                Some(0),
                "LED note {mute_led}"
            );
        }
        // Assigning lights the ring (its minimum shows a single LED) and the assign LED.
        e.set_target(0, app("a.exe"));
        e.set_active(0, true);
        assert_eq!(value_at(&e.feedback(), cc_addr(48)), Some(33));
        // The app closing darkens the ring again, but the group is still assigned.
        e.set_active(0, false);
        assert_eq!(value_at(&e.feedback(), cc_addr(48)), Some(0));
        // A mute LED never lights for a group with nothing to mute.
        e.set_state(0, 1.0, true, false);
        assert_eq!(value_at(&e.feedback(), note_addr(89)), Some(0));
    }

    #[test]
    fn a_closed_app_with_remembered_settings_keeps_its_ring_and_mute_light() {
        let mut e = engine();
        e.set_target(0, app("a.exe"));
        e.set_state(0, 1.0, true, false);
        e.set_active(0, false);
        assert_eq!(value_at(&e.feedback(), cc_addr(48)), Some(0));
        assert_eq!(value_at(&e.feedback(), note_addr(89)), Some(0));
        e.set_held(0, true);
        assert_eq!(value_at(&e.feedback(), cc_addr(48)), Some(43), "full ring");
        assert_eq!(value_at(&e.feedback(), note_addr(89)), Some(127), "muted");
    }

    #[test]
    fn spare_buttons_light_only_while_they_have_an_action() {
        let mut e = engine();
        let play = e
            .profile()
            .controls
            .iter()
            .position(|c| c.name == "Media Play")
            .unwrap();
        assert_eq!(value_at(&e.feedback(), note_addr(94)), Some(0));
        e.set_generic_lit(play, true);
        assert_eq!(value_at(&e.feedback(), note_addr(94)), Some(127));
        e.set_generic_lit(play, false);
        assert_eq!(value_at(&e.feedback(), note_addr(94)), Some(0));
    }

    #[test]
    fn indicators_nothing_drives_are_kept_dark() {
        let mut p = mmprofile::import(SAMPLE).unwrap().profile;
        // Drop Knob 8's group: its ring LED and mute button LED are now driven by nothing.
        p.groups.truncate(7);
        let e = Engine::new(p);
        let fb = e.feedback();
        assert_eq!(
            value_at(&fb, cc_addr(55)),
            Some(0),
            "Knob 8 ring is orphaned, so dark"
        );
        assert_eq!(
            value_at(&fb, note_addr(45)),
            Some(0),
            "Knob 8's button is now a spare button, unlit"
        );
    }

    #[test]
    fn describe_names_what_a_message_is_bound_to() {
        let e = engine();
        assert_eq!(e.describe(cc(0, 16, 1)), ["Knob 1 › Knob 1 volume"]);
        assert_eq!(e.describe(note_on(89)), ["Knob 1 mute"]);
        assert_eq!(e.describe(note_on(94)), ["Media Play"]);
        assert!(e.describe(cc(0, 99, 1)).is_empty(), "unmapped");
    }

    #[test]
    fn master_and_focus_targets_are_ordinary_targets() {
        let mut e = engine();
        e.set_target(0, Target::Focus);
        e.set_state(0, 0.5, false, true);
        let Command::SetVolume { target, .. } = e.handle_midi(cc(0, 16, 1))[0].clone() else {
            panic!()
        };
        assert_eq!(target, Target::Focus);
    }

    #[test]
    fn editing_the_profile_rebuilds_bindings() {
        let mut e = engine();
        e.edit_profile(|p| p.groups.truncate(1));
        // Layer B was the Fader group's mute button; with that group gone it is just a generic button.
        let cmds = e.handle_midi(note_on(85));
        let [
            Command::GenericEdge { down: true, .. },
            Command::Generic { control },
        ] = cmds[..]
        else {
            panic!("{cmds:?}")
        };
        assert_eq!(e.profile().controls[control].name, "Layer B");
        assert_eq!(e.view(5), (0.0, false, false, 0.0));
    }

    /// Every possible message against every shipped profile, with groups assigned and active, must never
    /// panic in mapping, description or LED feedback. (A device sends traffic the moment its port opens.)
    #[test]
    fn no_message_can_make_the_engine_panic_for_any_shipped_profile() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/Profiles");
        let mut sent = 0u64;
        for entry in std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        {
            let profile = mmprofile::import(&std::fs::read_to_string(entry.path()).unwrap())
                .unwrap()
                .profile;
            let name = profile.name.clone();
            for pickup in [true, false] {
                let mut e = Engine::new(profile.clone());
                e.pickup = pickup;
                for g in 0..e.profile().groups.len() {
                    e.set_target(
                        g,
                        if g % 3 == 0 {
                            Target::Focus
                        } else {
                            app(&format!("app{g}.exe"))
                        },
                    );
                    e.set_active(g, g % 2 == 0);
                    e.set_state(g, 0.5, g % 2 == 1, g % 4 == 0);
                    e.set_meter(g, 0.7);
                }
                let values = [0u8, 1, 2, 31, 63, 64, 65, 66, 100, 126, 127];
                for ch in 0..16u8 {
                    for n in 0..128u8 {
                        for &v in &values {
                            for msg in [
                                MidiMessage::ControlChange {
                                    channel: ch,
                                    controller: n,
                                    value: v,
                                },
                                MidiMessage::NoteOn {
                                    channel: ch,
                                    note: n,
                                    velocity: v,
                                },
                                MidiMessage::NoteOff {
                                    channel: ch,
                                    note: n,
                                    velocity: v,
                                },
                            ] {
                                let _ = e.describe(msg);
                                let _ = e.handle_midi(msg);
                                sent += 1;
                            }
                        }
                    }
                    for v in [0u16, 1, 100, 8000, 8192, 16000, 16256, 16383] {
                        let m = MidiMessage::PitchBend {
                            channel: ch,
                            value: v,
                        };
                        let _ = e.describe(m);
                        let _ = e.handle_midi(m);
                    }
                    for v in [0u8, 1, 15, 16, 30, 127] {
                        let m = MidiMessage::ChannelPressure {
                            channel: ch,
                            value: v,
                        };
                        let _ = e.describe(m);
                        let _ = e.handle_midi(m);
                    }
                }
                let fb = e.feedback();
                assert!(
                    !fb.is_empty()
                        || e.profile()
                            .controls
                            .iter()
                            .all(|c| !matches!(c.kind, ControlKind::Indicator(_))),
                    "{name}"
                );
                // And the device must be able to turn every LED off again.
                for g in 0..e.profile().groups.len() {
                    e.set_target(g, Target::Unassigned);
                    e.set_active(g, false);
                }
                let _ = e.feedback();
            }
        }
        assert!(sent > 1_000_000, "{sent}");
    }

    // ----- per-control settings -----

    use crate::config::{Curve, FaderOutput};
    use crate::profile::{Button, Control, Fader, Group, Indicator};

    fn addr(kind: MidiKind, channel: u8, number: u8) -> MidiAddress {
        MidiAddress {
            kind,
            channel,
            number,
        }
    }

    /// One channel: fader CC1, mute button note 10 with its light note 20, volume light CC30; a spare
    /// button note 40 that lights itself.
    fn little() -> Engine {
        let c = |id: &str, a: MidiAddress, kind: ControlKind| Control {
            id: id.into(),
            name: id.into(),
            address: a,
            kind,
        };
        let profile = Profile {
            controls: vec![
                c(
                    "fader",
                    addr(MidiKind::ControlChange, 0, 1),
                    ControlKind::Fader(Fader::default()),
                ),
                c(
                    "mute",
                    addr(MidiKind::Note, 0, 10),
                    ControlKind::Button(Button::default()),
                ),
                c(
                    "mute-led",
                    addr(MidiKind::Note, 0, 20),
                    ControlKind::Indicator(Indicator::default()),
                ),
                c(
                    "vol-led",
                    addr(MidiKind::ControlChange, 0, 30),
                    ControlKind::Indicator(Indicator::default()),
                ),
                c(
                    "spare",
                    addr(MidiKind::Note, 0, 40),
                    ControlKind::Button(Button {
                        auto_indicator: true,
                        ..Button::default()
                    }),
                ),
            ],
            groups: vec![Group {
                id: "g".into(),
                name: "G".into(),
                volume: vec!["fader".into()],
                mute: vec!["mute".into()],
                mute_indicators: vec!["mute-led".into()],
                volume_indicators: vec!["vol-led".into()],
                ..Group::default()
            }],
            ..Profile::default()
        };
        let mut e = Engine::new(profile);
        e.pickup = false;
        e
    }

    fn sent(e: &Engine, a: MidiAddress) -> Vec<u16> {
        e.feedback()
            .iter()
            .filter(|f| f.0.address() == a)
            .map(|f| f.0.raw())
            .collect()
    }
    fn note_off(note: u8) -> MidiMessage {
        MidiMessage::NoteOff {
            channel: 0,
            note,
            velocity: 0,
        }
    }
    fn configure(e: &mut Engine, buttons: &[(&str, ButtonConfig)], faders: &[(&str, FaderConfig)]) {
        e.set_configs(
            buttons
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
            faders
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        );
    }

    #[test]
    fn a_button_acts_on_press_release_or_every_change() {
        let mut e = little();
        e.set_target(0, app("a.exe"));
        let mute = |e: &mut Engine, m| e.handle_midi(m).len();
        assert_eq!(
            (mute(&mut e, note_on(10)), mute(&mut e, note_off(10))),
            (1, 0),
            "press is the default"
        );
        for (mode, down, up) in [(ButtonMode::Release, 0, 1), (ButtonMode::Latching, 1, 1)] {
            configure(
                &mut e,
                &[(
                    "mute",
                    ButtonConfig {
                        mode,
                        ..Default::default()
                    },
                )],
                &[],
            );
            assert_eq!(
                (mute(&mut e, note_on(10)), mute(&mut e, note_off(10))),
                (down, up),
                "{mode:?}"
            );
        }
    }

    #[test]
    fn a_mute_light_can_show_state_the_opposite_a_switch_or_the_press() {
        let mut e = little();
        let led = addr(MidiKind::Note, 0, 20);
        e.set_target(0, app("a.exe"));
        e.set_active(0, true);
        let light = |e: &mut Engine, light| {
            configure(
                e,
                &[(
                    "mute",
                    ButtonConfig {
                        light,
                        ..Default::default()
                    },
                )],
                &[],
            );
        };
        // Default and When on: lit while muted.
        e.set_state(0, 0.5, false, true);
        assert_eq!(sent(&e, led), [0]);
        e.set_state(0, 0.5, true, true);
        assert_eq!(sent(&e, led), [127]);
        light(&mut e, LightMode::WhenOff);
        assert_eq!(sent(&e, led), [0], "inverted: dark while muted");
        e.set_state(0, 0.5, false, true);
        assert_eq!(sent(&e, led), [127]);
        light(&mut e, LightMode::Disabled);
        assert_eq!(sent(&e, led), [0]);
        light(&mut e, LightMode::AlwaysOn);
        assert_eq!(sent(&e, led), [127]);
        // A switch of its own: flips on each press, whatever the audio does.
        light(&mut e, LightMode::Toggle);
        assert_eq!(sent(&e, led), [0]);
        e.handle_midi(note_on(10));
        e.handle_midi(note_off(10));
        assert_eq!(sent(&e, led), [127]);
        e.handle_midi(note_on(10));
        assert_eq!(sent(&e, led), [0]);
        light(&mut e, LightMode::InvertedToggle);
        assert_eq!(sent(&e, led), [127]);
        // Only while held.
        e.handle_midi(note_off(10));
        light(&mut e, LightMode::WhilePressed);
        assert_eq!(sent(&e, led), [0]);
        e.handle_midi(note_on(10));
        assert_eq!(sent(&e, led), [127]);
        e.handle_midi(note_off(10));
        assert_eq!(sent(&e, led), [0]);
        // When assigned: lit while the channel has something, muted or not.
        light(&mut e, LightMode::WhenMapped);
        assert_eq!(sent(&e, led), [127]);
        e.set_target(0, Target::Unassigned);
        assert_eq!(sent(&e, led), [0]);
    }

    #[test]
    fn a_light_can_be_sent_to_another_address() {
        let mut e = little();
        e.set_target(0, app("a.exe"));
        e.set_active(0, true);
        e.set_state(0, 0.5, true, true);
        let there = addr(MidiKind::Note, 9, 8);
        configure(
            &mut e,
            &[(
                "mute",
                ButtonConfig {
                    indicator: Some(there),
                    ..Default::default()
                },
            )],
            &[],
        );
        assert_eq!(sent(&e, there), [127]);
        assert_eq!(
            sent(&e, addr(MidiKind::Note, 0, 20)),
            [0],
            "the profile's own light is no longer driven, and is left dark"
        );
    }

    #[test]
    fn a_spare_buttons_light_can_be_set_up_too() {
        let mut e = little();
        let own = addr(MidiKind::Note, 0, 40);
        let spare = 4;
        e.set_generic_lit(spare, true);
        assert_eq!(sent(&e, own), [127], "default: lit while it has an action");
        let set = |e: &mut Engine, light| {
            configure(
                e,
                &[(
                    "spare",
                    ButtonConfig {
                        light,
                        ..Default::default()
                    },
                )],
                &[],
            )
        };
        set(&mut e, LightMode::WhilePressed);
        assert_eq!(sent(&e, own), [0]);
        e.handle_midi(note_on(40));
        assert_eq!(sent(&e, own), [127]);
        assert!(e.is_pressed(spare));
        set(&mut e, LightMode::WhenOff);
        assert_eq!(sent(&e, own), [0], "off while held");
        e.handle_midi(note_off(40));
        assert_eq!(sent(&e, own), [127]);
        set(&mut e, LightMode::Disabled);
        assert_eq!(sent(&e, own), [0]);
        // Moved to another address: the button's own is left alone.
        let there = addr(MidiKind::Note, 0, 41);
        configure(
            &mut e,
            &[(
                "spare",
                ButtonConfig {
                    indicator: Some(there),
                    ..Default::default()
                },
            )],
            &[],
        );
        assert_eq!(sent(&e, there), [127]);
        assert!(sent(&e, own).is_empty());
    }

    #[test]
    fn a_fader_curve_range_and_direction_shape_the_volume() {
        let mut e = little();
        e.set_target(0, app("a.exe"));
        let vol = |e: &mut Engine, raw: u8| {
            let Command::SetVolume { volume, .. } = e.handle_midi(cc(0, 1, raw))[0] else {
                panic!()
            };
            volume
        };
        assert!((vol(&mut e, 127) - 1.0).abs() < 1e-6);
        let cfg = FaderConfig {
            curve: Curve::Exponential,
            floor: 0.0,
            ceiling: 0.8,
            ..Default::default()
        };
        configure(&mut e, &[], &[("fader", cfg.clone())]);
        assert!(
            (vol(&mut e, 127) - 0.8).abs() < 1e-6,
            "never louder than the ceiling"
        );
        let half = vol(&mut e, 64);
        assert!((half - 0.8 * (64.0_f32 / 127.0).powi(2)).abs() < 1e-4);
        configure(
            &mut e,
            &[],
            &[(
                "fader",
                FaderConfig {
                    invert: true,
                    ..cfg
                },
            )],
        );
        assert!(
            (vol(&mut e, 127) - 0.0).abs() < 1e-6,
            "inverted: up is quiet"
        );
    }

    #[test]
    fn motor_feedback_follows_the_curve_back() {
        let mut e = little();
        e.set_target(0, app("a.exe"));
        e.set_active(0, true);
        let cfg = FaderConfig {
            curve: Curve::Exponential,
            ..Default::default()
        };
        configure(&mut e, &[], &[("fader", cfg.clone())]);
        // Volume 0.25 sits at half the travel on an x² curve, so the motor is sent half of 127.
        e.set_state(0, 0.25, false, true);
        let v = sent(&e, addr(MidiKind::ControlChange, 0, 30))[0];
        assert!((i32::from(v) - 64).abs() <= 1, "{v}");
        // The on-screen marker of the hardware fader is in volume terms.
        e.handle_midi(cc(0, 1, 127));
        assert_eq!(e.hardware_fader(0).map(|h| h.0), Some(1.0));
        // Another address for the feedback replaces the profile's.
        let there = addr(MidiKind::PitchBend, 3, 0);
        configure(
            &mut e,
            &[],
            &[(
                "fader",
                FaderConfig {
                    feedback: Some(there),
                    ..cfg
                },
            )],
        );
        assert!(!sent(&e, there).is_empty());
        assert_eq!(sent(&e, addr(MidiKind::ControlChange, 0, 30)), [0]);
    }

    #[test]
    fn extra_fader_outputs_follow_the_volume_the_audio_or_stay_on() {
        let mut e = little();
        e.set_target(0, app("a.exe"));
        e.set_active(0, true);
        e.set_state(0, 1.0, false, true);
        e.set_meter(0, 0.5);
        let out = |n, mode| FaderOutput {
            address: addr(MidiKind::ControlChange, 1, n),
            mode,
            ..Default::default()
        };
        let cfg = FaderConfig {
            outputs: vec![
                out(1, OutputMode::Value),
                out(2, OutputMode::Audio),
                out(3, OutputMode::AlwaysOn),
                FaderOutput {
                    enabled: false,
                    ..out(4, OutputMode::AlwaysOn)
                },
            ],
            ..Default::default()
        };
        configure(&mut e, &[], &[("fader", cfg)]);
        assert_eq!(sent(&e, addr(MidiKind::ControlChange, 1, 1)), [127]);
        assert_eq!(sent(&e, addr(MidiKind::ControlChange, 1, 2)), [64]);
        assert_eq!(sent(&e, addr(MidiKind::ControlChange, 1, 3)), [127]);
        assert!(sent(&e, addr(MidiKind::ControlChange, 1, 4)).is_empty());
        // Audio reactive goes dark in silence of the channel (inactive).
        e.set_active(0, false);
        assert_eq!(sent(&e, addr(MidiKind::ControlChange, 1, 2)), [0]);
    }

    #[test]
    fn lights_can_show_value_or_level_inverted_and_within_a_range() {
        let mut e = little();
        e.set_target(0, app("a.exe"));
        e.set_active(0, true);
        e.set_state(0, 0.5, false, true);
        e.set_meter(0, 1.0);
        let out = |n, mode, invert, low, high| FaderOutput {
            address: addr(MidiKind::ControlChange, 1, n),
            mode,
            invert,
            low,
            high,
            ..Default::default()
        };
        let cfg = FaderConfig {
            outputs: vec![
                out(1, OutputMode::Value, false, None, None),
                out(2, OutputMode::Value, true, None, None),
                out(3, OutputMode::Audio, false, Some(10), Some(20)),
            ],
            ..Default::default()
        };
        configure(&mut e, &[], &[("fader", cfg)]);
        assert_eq!(sent(&e, addr(MidiKind::ControlChange, 1, 1)), [64]);
        assert_eq!(sent(&e, addr(MidiKind::ControlChange, 1, 2)), [64]);
        assert_eq!(sent(&e, addr(MidiKind::ControlChange, 1, 3)), [20]);
        e.set_meter(0, 0.0);
        assert_eq!(sent(&e, addr(MidiKind::ControlChange, 1, 3)), [10]);
    }

    #[test]
    fn the_profiles_own_volume_lights_can_show_the_level_instead() {
        let mut e = little();
        e.set_target(0, app("a.exe"));
        e.set_active(0, true);
        e.set_state(0, 1.0, false, true);
        e.set_meter(0, 0.25);
        let ring = addr(MidiKind::ControlChange, 0, 30);
        assert_eq!(sent(&e, ring), [127]);
        let cfg = |f| FaderConfig {
            ring: FeedConfig {
                feed: f,
                invert: false,
            },
            ..Default::default()
        };
        configure(&mut e, &[], &[("fader", cfg(Feed::Audio))]);
        let v = sent(&e, ring)[0];
        assert!((i32::from(v) - 32).abs() <= 1, "{v}");
        configure(&mut e, &[], &[("fader", cfg(Feed::Off))]);
        assert_eq!(sent(&e, ring), [0]);
    }

    #[test]
    fn a_fader_can_override_pickup() {
        let mut e = little();
        e.pickup = true;
        e.set_target(0, app("a.exe"));
        e.set_state(0, 0.9, false, true);
        assert!(e.handle_midi(cc(0, 1, 10)).is_empty(), "picks up first");
        configure(
            &mut e,
            &[],
            &[(
                "fader",
                FaderConfig {
                    pickup: Pickup::Off,
                    ..Default::default()
                },
            )],
        );
        assert_eq!(
            e.handle_midi(cc(0, 1, 10)).len(),
            1,
            "no pickup for this fader"
        );
    }
}

#[cfg(test)]
mod profile_light_tests {
    use super::*;

    const SAMPLE: &str = include_str!("../tests/fixtures/x-touch-mini.json");

    #[test]
    fn the_profiles_defaults_apply_until_a_control_has_its_own() {
        let mut profile = crate::mmprofile::import(SAMPLE).unwrap().profile;
        profile.lights.mute = LightMode::AlwaysOn;
        let lit = |e: &Engine| {
            e.feedback()
                .iter()
                .filter(|f| format!("{f:?}").contains("velocity: 127"))
                .count()
        };
        let standard = Engine::new(crate::mmprofile::import(SAMPLE).unwrap().profile);
        let chosen = Engine::new(profile.clone());
        assert!(lit(&chosen) > lit(&standard));

        // The choice survives saving and loading.
        let text = crate::mmprofile::export(&profile);
        assert_eq!(
            crate::mmprofile::import(&text).unwrap().profile.lights,
            profile.lights
        );
        // A profile with no choices is written exactly as before.
        profile.lights = Default::default();
        assert!(!crate::mmprofile::export(&profile).contains("mixercraftLights"));
    }

    #[test]
    fn a_lights_own_choice_beats_the_profiles() {
        let follow = FeedConfig {
            feed: Feed::Default,
            invert: true,
        };
        let profile = FeedConfig {
            feed: Feed::Audio,
            invert: false,
        };
        assert_eq!(
            follow.over(profile),
            FeedConfig {
                feed: Feed::Audio,
                invert: true
            }
        );
        let own = FeedConfig {
            feed: Feed::Off,
            invert: false,
        };
        assert_eq!(own.over(profile), own);
    }
}
