//! Per-control settings that sit on top of a profile without changing its (MIDI Mixer compatible)
//! file: how a button reacts and when its light is on, and how a fader's travel maps to volume.
//!
//! They are stored by the app next to the profile (see `Prefs`), one JSON text per control, and given to
//! the [`Engine`](crate::Engine), which applies them.

use crate::midi::MidiAddress;
use serde::{Deserialize, Serialize};

// ---------- buttons ----------

/// Which part of a press makes the button act.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonMode {
    /// When the button goes down (the usual).
    #[default]
    Press,
    /// When the button comes back up.
    Release,
    /// On every change between on and off: for latching switches, which send one message when switched
    /// on and another when switched off.
    Latching,
}

impl ButtonMode {
    pub const ALL: [Self; 3] = [Self::Press, Self::Release, Self::Latching];

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Press => "Press",
            Self::Release => "Release",
            Self::Latching => "Every change",
        }
    }

    /// A sentence explaining the choice.
    pub fn help(self) -> &'static str {
        match self {
            Self::Press => "Acts when the button goes down. Right for ordinary push buttons.",
            Self::Release => "Acts when the button comes back up.",
            Self::Latching => {
                "Acts on every change between on and off. Right for a latching switch, or a button that sends a message both ways."
            }
        }
    }
}

/// When a button's light is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightMode {
    /// What the profile does: a mute button's light shows mute, an assign button's shows assigned, a spare
    /// button's is lit while it has an action.
    #[default]
    Default,
    /// Never lit.
    Disabled,
    /// Lit while the button has something to do: its channel is assigned, or a spare button has an action.
    WhenMapped,
    /// Lit while the thing it controls is on: muted, assigned or running. A spare button has no such
    /// state, so it follows the button itself.
    WhenOn,
    /// The opposite of "when on".
    WhenOff,
    /// Flips on every press, like a switch, whatever the audio is doing.
    Toggle,
    /// Like Toggle, but lit when it is "off".
    InvertedToggle,
    /// Lit only while the button is held down.
    WhilePressed,
    /// Always lit.
    AlwaysOn,
}

impl LightMode {
    pub const ALL: [Self; 9] = [
        Self::Default,
        Self::Disabled,
        Self::WhenMapped,
        Self::WhenOn,
        Self::WhenOff,
        Self::Toggle,
        Self::InvertedToggle,
        Self::WhilePressed,
        Self::AlwaysOn,
    ];

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Profile default",
            Self::Disabled => "Disabled",
            Self::WhenMapped => "When assigned",
            Self::WhenOn => "When on",
            Self::WhenOff => "When off",
            Self::Toggle => "Toggle",
            Self::InvertedToggle => "Inverted toggle",
            Self::WhilePressed => "While pressed",
            Self::AlwaysOn => "Always on",
        }
    }

    /// A sentence explaining the choice.
    pub fn help(self) -> &'static str {
        match self {
            Self::Default => {
                "As set on the profile’s Lights tab. As standard, mute shows mute, assign shows assigned, and a spare button shows that it has an action."
            }
            Self::Disabled => "The light is never on.",
            Self::WhenMapped => {
                "Lit while the button can do something: its channel has something assigned, or it has an action."
            }
            Self::WhenOn => {
                "Lit while what it controls is on (muted, assigned, running). A spare button follows its own press."
            }
            Self::WhenOff => "Lit while what it controls is off. The opposite of When on.",
            Self::Toggle => "Flips on every press, like a switch, whatever the audio is doing.",
            Self::InvertedToggle => "Like Toggle, but lit while it is off.",
            Self::WhilePressed => "Lit only while you hold the button.",
            Self::AlwaysOn => "Always lit.",
        }
    }
}

/// Per-button settings chosen with the cog.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ButtonConfig {
    pub mode: ButtonMode,
    pub light: LightMode,
    /// Send the light to this address instead of the profile's. `None` = the profile's own.
    pub indicator: Option<MidiAddress>,
}

impl ButtonConfig {
    /// True when nothing differs from the profile's behaviour (so nothing needs storing).
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Serialise for saving.
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Read saved settings, using the defaults if they are unreadable.
    pub fn from_text(s: &str) -> Self {
        serde_json::from_str(s).unwrap_or_default()
    }
}

// ---------- faders ----------

/// How the travel of a fader maps to the volume.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", content = "points", rename_all = "snake_case")]
pub enum Curve {
    #[default]
    Linear,
    /// Finer control at low volumes: the output rises slowly at first (output = travel²).
    Exponential,
    /// Finer control at high volumes: the output rises quickly at first.
    Logarithmic,
    /// Gentle at both ends, steeper in the middle.
    SCurve,
    /// Through your own points `[travel, volume]`, both 0..1, with a point at each end.
    Custom(Vec<[f32; 2]>),
}

impl Curve {
    pub const PRESETS: [Curve; 4] = [
        Curve::Linear,
        Curve::Exponential,
        Curve::Logarithmic,
        Curve::SCurve,
    ];

    /// The name shown to the user.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Linear => "Even",
            Self::Exponential => "Fine when quiet",
            Self::Logarithmic => "Fine when loud",
            Self::SCurve => "Gentle ends",
            Self::Custom(_) => "Your own",
        }
    }

    /// A sentence explaining the curve.
    pub fn help(&self) -> &'static str {
        match self {
            Self::Linear => "Equal movements make equal changes.",
            Self::Exponential => {
                "Finer control at low volumes: the output rises slowly near the bottom."
            }
            Self::Logarithmic => {
                "Finer control at high volumes: the output rises quickly near the bottom."
            }
            Self::SCurve => "Gentle at both ends, steeper in the middle.",
            Self::Custom(_) => {
                "Drag the dots. Double-click the line to add one, right-click a dot to remove it."
            }
        }
    }

    /// The starting points of a custom curve: a straight line.
    pub fn straight() -> Vec<[f32; 2]> {
        vec![[0.0, 0.0], [1.0, 1.0]]
    }

    /// Volume (0..1) for a travel position (0..1).
    pub fn apply(&self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Self::Linear => x,
            Self::Exponential => x * x,
            Self::Logarithmic => 1.0 - (1.0 - x) * (1.0 - x),
            Self::SCurve => x * x * (3.0 - 2.0 * x),
            Self::Custom(points) => {
                let pts = clean_points(points);
                for w in pts.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    if x <= b[0] {
                        let span = (b[0] - a[0]).max(1e-6);
                        return (a[1] + (b[1] - a[1]) * ((x - a[0]) / span)).clamp(0.0, 1.0);
                    }
                }
                pts.last().map_or(x, |p| p[1])
            }
        }
    }

    /// The travel position that gives volume `y`: the inverse of [`apply`](Self::apply), found by search
    /// (all the curves rise; a custom one is kept rising by the editor).
    pub fn invert(&self, y: f32) -> f32 {
        let y = y.clamp(0.0, 1.0);
        if *self == Self::Linear {
            return y;
        }
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..28 {
            let mid = (lo + hi) / 2.0;
            if self.apply(mid) < y {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        (lo + hi) / 2.0
    }
}

/// Points sorted by travel, with both ends present and every value in range.
pub fn clean_points(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut pts: Vec<[f32; 2]> = points
        .iter()
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .map(|p| [p[0].clamp(0.0, 1.0), p[1].clamp(0.0, 1.0)])
        .collect();
    if pts.is_empty() {
        return Curve::straight();
    }
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
    if pts.first().is_none_or(|p| p[0] > 0.0) {
        pts.insert(0, [0.0, pts.first().map_or(0.0, |p| p[1])]);
    }
    if pts.last().is_none_or(|p| p[0] < 1.0) {
        pts.push([1.0, pts.last().map_or(1.0, |p| p[1])]);
    }
    pts
}

/// Soft takeover for one fader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pickup {
    /// Whatever Settings says.
    #[default]
    Default,
    /// The fader has no effect until it reaches the current volume.
    On,
    /// The volume jumps to the fader straight away.
    Off,
}

/// What an extra output of a fader sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    /// The channel's volume.
    #[default]
    Value,
    /// The channel's audio level (a meter or an audio-reactive light).
    Audio,
    /// Fully on, always.
    AlwaysOn,
}

impl OutputMode {
    pub const ALL: [Self; 3] = [Self::Value, Self::Audio, Self::AlwaysOn];

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Value => "Shows the volume",
            Self::Audio => "Moves with the sound",
            Self::AlwaysOn => "Always on",
        }
    }
}

/// What one of the profile's own lights for a channel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feed {
    /// What the profile says: a ring or motor fader shows the volume, a meter shows the level.
    #[default]
    Default,
    /// The volume set on the fader, 0 to 100.
    Value,
    /// The live audio level, like a VU meter.
    Audio,
    AlwaysOn,
    Off,
}

impl Feed {
    pub const ALL: [Self; 5] = [
        Self::Default,
        Self::Value,
        Self::Audio,
        Self::AlwaysOn,
        Self::Off,
    ];

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Profile default",
            Self::Value => "Volume (the level set on the fader)",
            Self::Audio => "Audio level (live, like a VU meter)",
            Self::AlwaysOn => "Always on",
            Self::Off => "Off",
        }
    }
}

/// How a light follows its channel.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedConfig {
    pub feed: Feed,
    /// Full when the level is low, dark when it is high.
    pub invert: bool,
}

impl FeedConfig {
    /// What a light shows: its own choice, else the profile's. "Invert" on a light that follows the
    /// profile turns the profile's choice the other way round.
    pub fn over(self, profile: Self) -> Self {
        if self.feed == Feed::Default {
            Self {
                feed: profile.feed,
                invert: profile.invert ^ self.invert,
            }
        } else {
            self
        }
    }
}

/// What a profile's lights do where a channel or button says "Profile default". Each one can
/// itself be left at `Default`, which is the standard behaviour for that kind of light.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LightDefaults {
    /// Rings, LED bars and motor faders.
    pub volume: FeedConfig,
    /// Level meters.
    pub meter: FeedConfig,
    pub mute: LightMode,
    pub assign: LightMode,
    pub run: LightMode,
    /// Buttons that are not part of a channel.
    pub other: LightMode,
}

/// A light, ring or meter on the device driven by the fader's channel, besides the profile's own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FaderOutput {
    pub enabled: bool,
    pub address: MidiAddress,
    pub mode: OutputMode,
    /// Full when the level is low, dark when it is high.
    pub invert: bool,
    /// The values sent for "dark" and "full" (a ring's first and last LED, say). `None` = the whole range
    /// of the address (0..=127, or the full travel of a pitch-bend fader).
    pub low: Option<u16>,
    pub high: Option<u16>,
}

impl Default for FaderOutput {
    fn default() -> Self {
        Self {
            enabled: true,
            address: MidiAddress {
                kind: crate::midi::MidiKind::ControlChange,
                channel: 0,
                number: 0,
            },
            mode: OutputMode::Value,
            invert: false,
            low: None,
            high: None,
        }
    }
}

/// Per-fader settings chosen with the cog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FaderConfig {
    pub curve: Curve,
    /// Pushing the fader up lowers the volume.
    pub invert: bool,
    /// The volume at the bottom and the top of the travel, 0..1. A ceiling of 0.8 means the fader can
    /// never go louder than 80%.
    pub floor: f32,
    pub ceiling: f32,
    pub pickup: Pickup,
    /// Send the fader's position (a motor fader or ring) to this address instead of the profile's.
    pub feedback: Option<MidiAddress>,
    /// What the profile's own volume lights (rings, motor faders) show.
    pub ring: FeedConfig,
    /// What the profile's own meter lights show.
    pub meter: FeedConfig,
    /// More lights, rings or meters for this channel.
    pub outputs: Vec<FaderOutput>,
}

impl Default for FaderConfig {
    fn default() -> Self {
        Self {
            curve: Curve::Linear,
            invert: false,
            floor: 0.0,
            ceiling: 1.0,
            pickup: Pickup::Default,
            feedback: None,
            ring: FeedConfig::default(),
            meter: FeedConfig::default(),
            outputs: Vec::new(),
        }
    }
}

impl FaderConfig {
    /// Whether nothing has been changed.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The floor and ceiling, made sensible.
    fn range(&self) -> (f32, f32) {
        let lo = self.floor.clamp(0.0, 0.99);
        let hi = self.ceiling.clamp(lo + 0.01, 1.0);
        (lo, hi)
    }

    /// The volume for a fader position (0..1 along its travel).
    pub fn volume_of(&self, position: f32) -> f32 {
        let (lo, hi) = self.range();
        let p = if self.invert {
            1.0 - position
        } else {
            position
        };
        lo + (hi - lo) * self.curve.apply(p.clamp(0.0, 1.0))
    }

    /// Where the fader should be for a volume: what a motor fader or ring is sent.
    pub fn position_of(&self, volume: f32) -> f32 {
        let (lo, hi) = self.range();
        let c = ((volume - lo) / (hi - lo)).clamp(0.0, 1.0);
        let p = self.curve.invert(c);
        if self.invert { 1.0 - p } else { p }
    }

    /// Serialise for saving.
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Read saved settings, using the defaults if they are unreadable.
    pub fn from_text(s: &str) -> Self {
        serde_json::from_str(s).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_curve_runs_from_zero_to_one_and_rises() {
        let custom = Curve::Custom(vec![[0.0, 0.0], [0.5, 0.2], [1.0, 1.0]]);
        for c in Curve::PRESETS.iter().chain([&custom]) {
            assert!(c.apply(0.0).abs() < 1e-6, "{c:?}");
            assert!((c.apply(1.0) - 1.0).abs() < 1e-6, "{c:?}");
            let mut last = 0.0;
            for i in 0..=100 {
                let y = c.apply(i as f32 / 100.0);
                assert!(y + 1e-6 >= last, "{c:?} falls at {i}");
                last = y;
            }
        }
        // Their characters: exponential is below the line, logarithmic above, S crosses at the middle.
        assert!(Curve::Exponential.apply(0.5) < 0.5);
        assert!(Curve::Logarithmic.apply(0.5) > 0.5);
        assert!((Curve::SCurve.apply(0.5) - 0.5).abs() < 1e-6);
        assert!((custom.apply(0.5) - 0.2).abs() < 1e-6);
        assert!((custom.apply(0.25) - 0.1).abs() < 1e-6);
    }

    #[test]
    fn invert_undoes_apply() {
        let custom = Curve::Custom(vec![[0.0, 0.0], [0.3, 0.6], [1.0, 1.0]]);
        for c in Curve::PRESETS.iter().chain([&custom]) {
            for i in 0..=20 {
                let x = i as f32 / 20.0;
                let back = c.invert(c.apply(x));
                assert!((back - x).abs() < 1e-3, "{c:?}: {x} -> {back}");
            }
        }
    }

    #[test]
    fn bad_custom_points_are_repaired() {
        let c = Curve::Custom(vec![[0.5, 0.5], [f32::NAN, 1.0], [2.0, -3.0]]);
        let y = c.apply(0.0);
        assert!((0.0..=1.0).contains(&y));
        assert_eq!(
            Curve::Custom(vec![]).apply(0.3),
            0.3,
            "no points: a straight line"
        );
        let pts = clean_points(&[[0.7, 0.2]]);
        assert_eq!(pts.first().unwrap()[0], 0.0);
        assert_eq!(pts.last().unwrap()[0], 1.0);
    }

    #[test]
    fn fader_config_maps_both_ways() {
        let cfg = FaderConfig {
            curve: Curve::Exponential,
            invert: true,
            floor: 0.1,
            ceiling: 0.8,
            ..FaderConfig::default()
        };
        for i in 0..=10 {
            let pos = i as f32 / 10.0;
            let v = cfg.volume_of(pos);
            assert!((0.1 - 1e-6..=0.8 + 1e-6).contains(&v));
            assert!((cfg.position_of(v) - pos).abs() < 1e-3, "{pos}");
        }
        // Inverted: the top of the travel is the quiet end.
        assert!((cfg.volume_of(1.0) - 0.1).abs() < 1e-6);
        assert!((cfg.volume_of(0.0) - 0.8).abs() < 1e-6);
        // A silly range cannot divide by zero.
        let bad = FaderConfig {
            floor: 0.9,
            ceiling: 0.2,
            ..FaderConfig::default()
        };
        assert!(bad.volume_of(0.5).is_finite() && bad.position_of(0.5).is_finite());
    }

    #[test]
    fn configs_roundtrip_through_text_and_garbage_is_default() {
        let b = ButtonConfig {
            mode: ButtonMode::Latching,
            light: LightMode::InvertedToggle,
            indicator: Some(MidiAddress {
                kind: crate::midi::MidiKind::Note,
                channel: 10,
                number: 8,
            }),
        };
        assert_eq!(ButtonConfig::from_text(&b.to_text()), b);
        let f = FaderConfig {
            curve: Curve::Custom(vec![[0.0, 0.0], [0.4, 0.7], [1.0, 1.0]]),
            pickup: Pickup::Off,
            outputs: vec![FaderOutput::default()],
            ..FaderConfig::default()
        };
        assert_eq!(FaderConfig::from_text(&f.to_text()), f);
        assert!(ButtonConfig::from_text("nonsense").is_default());
        assert!(FaderConfig::from_text("").is_default());
        // A config saved by a newer version with fields we don't know still loads.
        assert_eq!(
            ButtonConfig::from_text(r#"{"mode":"release","future":1}"#).mode,
            ButtonMode::Release
        );
    }
}
