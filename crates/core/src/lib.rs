//! MixerCraft core: no UI, no OS calls. Everything here is unit-testable on any platform.
//!
//! The vocabulary follows MIDI Mixer's, so existing users and profiles feel at home:
//! a [`Profile`] holds a pool of [`Control`]s (faders, buttons, indicators) and [`Group`]s
//! (mixer channels) that reference controls by id for each role.

pub mod action;
pub mod config;
pub mod defaults;
pub mod engine;
pub mod feedback;
pub mod gesture;
pub mod keys;
pub mod midi;
pub mod mmprofile;
pub mod paths;
pub mod profile;
pub mod scribble;
pub mod store;

pub use action::{Action, MediaKey, next_in_cycle};
pub use config::{
    ButtonConfig, ButtonMode, Curve, FaderConfig, FaderOutput, Feed, FeedConfig, LightDefaults,
    LightMode, OutputMode, Pickup,
};
pub use engine::{Command, Engine, Feedback, Target};
pub use feedback::FeedbackSync;
pub use keys::KeyCombo;
pub use midi::{MidiAddress, MidiKind, MidiMessage};
pub use profile::{
    Button, ButtonRole, Control, ControlKind, Fader, Group, Indicator, IndicatorRole, Profile,
    Relative,
};
pub use store::{ProfileStore, safe_file_name};
