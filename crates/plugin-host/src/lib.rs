//! Compatibility layer for MIDI Mixer plugins.
//!
//! * [`manifest`]: `plugin.json`, validated the same way `midi-mixer-cli` does.
//! * [`discover`]: finds installed plugins (including MIDI Mixer's own plugin folder).
//! * [`package`]: installs `.mc` (zip) and `.midiMixerPlugin` (renamed `npm pack` tarball) packages.
//! * [`protocol`]: the plugin <-> host message set, taken from `midi-mixer-plugin`'s `$MM` API.
//! * [`process`]: runs a Node plugin and turns its messages into [`PluginEvent`]s.

pub mod discover;
pub mod manifest;
pub mod package;
pub mod process;
pub mod protocol;

pub use discover::{InstalledPlugin, discover, legacy_plugin_dir};
pub use manifest::{Manifest, PluginKind, SettingDef, SettingKind};
pub use process::{PluginProcess, SpawnError};
pub use protocol::{AmountSpec, ButtonKind, IndicatorKind, PluginEvent, ToPlugin};
