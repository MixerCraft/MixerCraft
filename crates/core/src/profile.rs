//! The profile model, shaped like MIDI Mixer's so profiles import without loss:
//! a profile has a pool of **controls** (faders, buttons, indicators), and **groups** that
//! reference controls *by id* for each role (volume, peak meter, mute, assign, run).
//! A button no group uses is a *generic button* (bound to plugin actions on the Buttons page).

use crate::config::LightDefaults;
use crate::midi::{MidiAddress, MidiKind};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, Ordering};

/// A description of one controller: its controls and mixer channels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// MIDI input port this profile is for (matched by name, case-insensitively, as a substring).
    pub input: Option<String>,
    /// MIDI output port used for LEDs and motor faders.
    pub output: Option<String>,
    /// Presets ship with the app; they are read-only and can be copied.
    pub preset: bool,
    /// In display order.
    pub controls: Vec<Control>,
    /// In display order.
    pub groups: Vec<Group>,
    /// What "Profile default" means for this profile's lights.
    pub lights: LightDefaults,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: new_id(),
            name: "New profile".into(),
            input: None,
            output: None,
            preset: false,
            controls: Vec::new(),
            groups: Vec::new(),
            lights: LightDefaults::default(),
        }
    }
}

/// One physical fader, button or light.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Control {
    pub id: String,
    pub name: String,
    pub address: MidiAddress,
    #[serde(flatten)]
    pub kind: ControlKind,
}

/// What sort of control it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlKind {
    Fader(Fader),
    Button(Button),
    Indicator(Indicator),
}

/// A fader, knob or slider that sets a group's volume.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Fader {
    /// Value range the control sends. Defaults: 0..=127, or 0..=16256 for pitch bend (what
    /// MIDI Mixer shows for the X-Touch Mini fader).
    pub min: Option<u16>,
    pub max: Option<u16>,
    /// Endless rotary encoders send "up"/"down" values instead of a position.
    pub relative: Option<Relative>,
}

/// How an endless knob reports movement.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Relative {
    pub up: u8,
    pub down: u8,
    /// Ticks for a full sweep. MIDI Mixer uses 127.
    #[serde(default = "default_steps")]
    pub steps: u16,
}

/// The number of steps in a full sweep when a profile does not say.
fn default_steps() -> u16 {
    127
}

impl Relative {
    /// Signed ticks for an incoming value, or `None` if it isn't an up/down value.
    /// Exact matches move one tick. Encoders in the common sign-magnitude mode (down = up + 64,
    /// e.g. 1 / 65) also send 2, 3... / 66, 67... for faster turns, counted as that many ticks.
    pub fn ticks(&self, raw: u16) -> Option<i32> {
        let (up, down) = (i32::from(self.up), i32::from(self.down));
        let raw = i32::from(raw);
        if raw == up {
            return Some(1);
        }
        if raw == down {
            return Some(-1);
        }
        if down == up + 64 {
            if (up..up + 63).contains(&raw) {
                return Some(raw - up + 1);
            }
            if (down..down + 63).contains(&raw) {
                return Some(-(raw - down + 1));
            }
        }
        None
    }
}

impl Fader {
    /// The value range, with per-kind defaults.
    pub fn range(&self, kind: MidiKind) -> (u16, u16) {
        let default_max = if kind == MidiKind::PitchBend {
            16256
        } else {
            127
        };
        (self.min.unwrap_or(0), self.max.unwrap_or(default_max))
    }
}

/// A button or pad. With `auto_indicator`, the same address lights the device's LED for
/// whatever role the group lists it under as an indicator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Button {
    pub auto_indicator: bool,
    pub push_value: u8,
    /// Pads that send varying velocities. Any non-zero value still counts as a press.
    pub velocity_sensitive: bool,
}

impl Default for Button {
    fn default() -> Self {
        Self {
            auto_indicator: false,
            push_value: 127,
            velocity_sensitive: false,
        }
    }
}

/// Output to the device: LEDs, ring LEDs, motor faders. Binary roles send `min` (off) / `max` (on);
/// volume and meter indicators scale between them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Indicator {
    /// 7-bit for CC / note / aftertouch outputs; up to 14-bit for pitch-bend motor faders.
    pub min: u16,
    pub max: u16,
}

impl Default for Indicator {
    fn default() -> Self {
        Self { min: 0, max: 127 }
    }
}

/// What a channel's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonRole {
    Mute,
    /// Unassigned: assign to the focused app. Assigned: un-assign.
    Assign,
    /// Device: make default. App: start or focus it.
    Run,
}

/// What a channel's light shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndicatorRole {
    Volume,
    Meter,
    Mute,
    Assign,
    Run,
}

/// What a channel's extra knobs set. A fader or knob can be listed for several: only the ones that
/// suit what the channel controls do anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnobRole {
    /// How much of the fader's range an audio channel uses.
    Gain,
    /// A light's warmth.
    Temperature,
    /// A light's colour.
    Hue,
    /// How strong a light's colour is.
    Saturation,
}

impl KnobRole {
    /// Every role, in the order they are shown.
    pub const ALL: [KnobRole; 4] = [Self::Gain, Self::Temperature, Self::Hue, Self::Saturation];

    /// The role's name on screen.
    pub fn label(self) -> &'static str {
        match self {
            Self::Gain => "Gain",
            Self::Temperature => "Temperature",
            Self::Hue => "Hue",
            Self::Saturation => "Saturation",
        }
    }
}

/// The controls (by id) that turn a channel's extra knobs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Knobs {
    pub gain: Vec<String>,
    pub temperature: Vec<String>,
    pub hue: Vec<String>,
    pub saturation: Vec<String>,
}

impl Knobs {
    /// The controls with a role.
    pub fn get(&self, role: KnobRole) -> &Vec<String> {
        match role {
            KnobRole::Gain => &self.gain,
            KnobRole::Temperature => &self.temperature,
            KnobRole::Hue => &self.hue,
            KnobRole::Saturation => &self.saturation,
        }
    }

    /// The controls with a role, for editing.
    pub fn get_mut(&mut self, role: KnobRole) -> &mut Vec<String> {
        match role {
            KnobRole::Gain => &mut self.gain,
            KnobRole::Temperature => &mut self.temperature,
            KnobRole::Hue => &mut self.hue,
            KnobRole::Saturation => &mut self.saturation,
        }
    }
}

/// A mixer channel. Every list holds control ids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub volume: Vec<String>,
    pub volume_indicators: Vec<String>,
    pub meter_indicators: Vec<String>,
    pub mute: Vec<String>,
    pub mute_indicators: Vec<String>,
    pub assign: Vec<String>,
    pub assign_indicators: Vec<String>,
    pub run: Vec<String>,
    pub run_indicators: Vec<String>,
    /// Extra knobs: gain, and a light's temperature, hue and saturation.
    pub knobs: Knobs,
}

impl Default for Group {
    fn default() -> Self {
        Self {
            id: new_id(),
            name: "New group".into(),
            volume: Vec::new(),
            volume_indicators: Vec::new(),
            meter_indicators: Vec::new(),
            mute: Vec::new(),
            mute_indicators: Vec::new(),
            assign: Vec::new(),
            assign_indicators: Vec::new(),
            run: Vec::new(),
            run_indicators: Vec::new(),
            knobs: Knobs::default(),
        }
    }
}

impl Group {
    /// The buttons with a role.
    pub fn buttons(&self, role: ButtonRole) -> &Vec<String> {
        match role {
            ButtonRole::Mute => &self.mute,
            ButtonRole::Assign => &self.assign,
            ButtonRole::Run => &self.run,
        }
    }

    /// The lights with a role.
    pub fn indicators(&self, role: IndicatorRole) -> &Vec<String> {
        match role {
            IndicatorRole::Volume => &self.volume_indicators,
            IndicatorRole::Meter => &self.meter_indicators,
            IndicatorRole::Mute => &self.mute_indicators,
            IndicatorRole::Assign => &self.assign_indicators,
            IndicatorRole::Run => &self.run_indicators,
        }
    }

    /// The buttons with a role, for editing.
    pub fn buttons_mut(&mut self, role: ButtonRole) -> &mut Vec<String> {
        match role {
            ButtonRole::Mute => &mut self.mute,
            ButtonRole::Assign => &mut self.assign,
            ButtonRole::Run => &mut self.run,
        }
    }

    /// The lights with a role, for editing.
    pub fn indicators_mut(&mut self, role: IndicatorRole) -> &mut Vec<String> {
        match role {
            IndicatorRole::Volume => &mut self.volume_indicators,
            IndicatorRole::Meter => &mut self.meter_indicators,
            IndicatorRole::Mute => &mut self.mute_indicators,
            IndicatorRole::Assign => &mut self.assign_indicators,
            IndicatorRole::Run => &mut self.run_indicators,
        }
    }
}

impl Profile {
    /// Find a control by id.
    pub fn control(&self, id: &str) -> Option<&Control> {
        self.controls.iter().find(|c| c.id == id)
    }

    /// Indices of buttons that no group uses for mute, assign or run.
    pub fn generic_buttons(&self) -> Vec<usize> {
        self.controls
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(c.kind, ControlKind::Button(_)))
            .filter(|(_, c)| {
                !self.groups.iter().any(|g| {
                    [ButtonRole::Mute, ButtonRole::Assign, ButtonRole::Run]
                        .iter()
                        .any(|r| g.buttons(*r).contains(&c.id))
                })
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// The id a profile with this name gets: stable across restarts, since files store names, not ids.
    pub fn id_from_name(name: &str) -> String {
        format!(
            "mm-{}",
            name.to_ascii_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("-")
        )
    }

    /// A copy of this profile under a new name, as the user's own.
    pub fn copy(&self) -> Profile {
        let name = format!("{} (copy)", self.name);
        Profile {
            id: Profile::id_from_name(&name),
            name,
            preset: false,
            ..self.clone()
        }
    }

    /// Remove a control and every reference to it.
    pub fn remove_control(&mut self, id: &str) {
        self.controls.retain(|c| c.id != id);
        for g in &mut self.groups {
            for list in [
                &mut g.volume,
                &mut g.volume_indicators,
                &mut g.meter_indicators,
                &mut g.mute,
                &mut g.mute_indicators,
                &mut g.assign,
                &mut g.assign_indicators,
                &mut g.run,
                &mut g.run_indicators,
            ] {
                list.retain(|x| x != id);
            }
        }
    }
}

/// A unique id for new controls, groups and profiles (time + counter; no extra dependency).
pub fn new_id() -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!(
        "mc{nanos:x}{:03x}",
        COUNTER.fetch_add(1, Ordering::Relaxed) & 0xfff
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_ticks_exact_and_sign_magnitude() {
        let r = Relative {
            up: 1,
            down: 65,
            steps: 127,
        };
        assert_eq!(r.ticks(1), Some(1));
        assert_eq!(r.ticks(65), Some(-1));
        assert_eq!(r.ticks(3), Some(3));
        assert_eq!(r.ticks(67), Some(-3));
        assert_eq!(r.ticks(64), None);
        assert_eq!(r.ticks(0), None);
        // Not sign-magnitude: only exact matches count.
        let odd = Relative {
            up: 10,
            down: 20,
            steps: 127,
        };
        assert_eq!(
            (odd.ticks(10), odd.ticks(20), odd.ticks(11)),
            (Some(1), Some(-1), None)
        );
    }

    #[test]
    fn fader_range_defaults() {
        assert_eq!(Fader::default().range(MidiKind::ControlChange), (0, 127));
        assert_eq!(Fader::default().range(MidiKind::PitchBend), (0, 16256));
    }

    #[test]
    fn ids_are_unique() {
        assert_ne!(new_id(), new_id());
    }
}
