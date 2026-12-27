//! MixerCraft's settings, stored with `craft-settings` (atomic saves, backup, migrations) as
//! `Settings\config.toml` beside the program.

use craft_settings::{DocumentMut, MigrateError, Settings};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Everything the user has chosen, saved in `Settings`.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Prefs {
    pub general: General,
    pub midi: MidiPrefs,
    pub mixer: MixerPrefs,
    pub plugins: PluginPrefs,
    pub appearance: Appearance,
    pub osd: Osd,
    pub store: StorePrefs,
    pub logging: LoggingPrefs,
    pub sound: SoundPrefs,
    pub updates: UpdatePrefs,
}

/// Automatic update checking.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct UpdatePrefs {
    /// Look for a new version at start and once a day.
    pub check: bool,
    /// A version the user chose to skip; empty for none.
    pub skipped: String,
    /// Plugin versions the user chose to skip, by plugin id.
    pub skipped_plugins: BTreeMap<String, String>,
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self {
            check: true,
            skipped: String::new(),
            skipped_plugins: BTreeMap::new(),
        }
    }
}

/// The virtual microphone: where the soundboard and the real microphone are sent for calls.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct SoundPrefs {
    /// The playback side of a virtual cable ("CABLE Input"); empty = off.
    pub cable: String,
    /// The microphone passed through to it; empty = the system default.
    pub mic: String,
    pub mic_on: bool,
    pub mic_gain: f32,
}

impl Default for SoundPrefs {
    fn default() -> Self {
        Self {
            cable: String::new(),
            mic: String::new(),
            mic_on: true,
            mic_gain: 1.0,
        }
    }
}

/// What is written to the Logs folder (see `logger`).
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct LoggingPrefs {
    /// Write `MixerCraft.log`.
    pub enabled: bool,
    /// "error", "warn", "info", "debug" or "trace".
    pub level: String,
    /// Write every MIDI message to `MixerCraft-MIDI.log`.
    pub midi: bool,
}

impl Default for LoggingPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            level: "info".into(),
            midi: false,
        }
    }
}

/// General behaviour: window, tray, timing and paths.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct General {
    /// The user chose to carry on without a MIDI device: don't warn that none is found.
    pub without_midi: bool,
    /// Overrides the Node.js executable. Empty = the bundled `Node\node.exe`, else `node` from PATH.
    pub node_path: String,
    /// Soft-takeover for non-motorised faders.
    pub pickup: bool,
    /// Name of the active device profile.
    pub profile: String,
    /// Closing the window hides MixerCraft in the system tray instead of quitting.
    pub tray_on_close: bool,
    /// Minimising the window hides MixerCraft in the system tray.
    pub tray_on_minimize: bool,
    /// Start with the window hidden (in the tray if either tray option is on, else minimised).
    pub start_minimized: bool,
    /// Wrap mixer channels onto several rows instead of scrolling sideways.
    pub wrap_mixer: bool,
    /// Size of the mixer's channel strips, in percent (0 = the usual 100).
    pub mixer_zoom: u32,
    /// Keep the strips-only window in front of other windows.
    pub strips_on_top: bool,
    /// Start MixerCraft when Windows starts.
    pub start_with_windows: bool,
    /// The size the window was last left at (0 = not yet; the built-in default is used).
    pub window_width: u32,
    pub window_height: u32,
    /// How long a button must be held (milliseconds) for a "hold" gesture.
    pub hold_ms: u32,
    /// Presses closer together than this (milliseconds) count as one gesture (press twice, three times...).
    pub press_gap_ms: u32,
}

/// Which MIDI ports to use.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct MidiPrefs {
    /// Empty = choose automatically from the profile's device name.
    pub input: String,
    pub output: String,
}

/// What channels and buttons do.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct MixerPrefs {
    /// Profile id -> one entry per group: "", "master", "focus", "session:<exe>", "device:<id>" or "plugin:<plugin>/<assignment>".
    pub targets: BTreeMap<String, Vec<String>>,
    /// "<profile id>|<control id>" -> an action, encoded as text (see `mixercraft_core::Action`).
    pub buttons: BTreeMap<String, String>,
    /// "<profile id>|<control id>" -> the user's own name for a button.
    pub button_names: BTreeMap<String, String>,
    /// Profile id -> the control ids of its buttons, in the order the user dragged them into on
    /// the Buttons page. None stored = the profile's own order.
    pub button_order: BTreeMap<String, Vec<String>>,
    /// "<profile id>|<control id>" -> the gestures added to that button (`2h` = press twice and hold). Each
    /// gesture's actions are in `buttons` under the key plus `@g2h`.
    pub gestures: BTreeMap<String, Vec<String>>,
    /// "<profile id>|<control id>" -> a button's settings (press mode, light), as JSON.
    pub button_config: BTreeMap<String, String>,
    /// "<profile id>|<control id>" -> a fader's settings (curve, range, outputs), as JSON.
    pub fader_config: BTreeMap<String, String>,
    /// "<profile id>|<group index>" -> a name typed by the user for that channel.
    pub labels: BTreeMap<String, String>,
    /// Channels that cannot be re-assigned ("<profile id>|<group index>").
    pub locked: Vec<String>,
    /// "<profile id>|<group index>" -> gain, 0..1: scales the fader's range (1 = full).
    pub gain: BTreeMap<String, f32>,
    /// What pressing Solo on a second thing does.
    pub solo_mode: SoloMode,
    /// The colours of the strip lights and outlines on the mixer (and on scribble strips).
    pub colours: StripColours,
    /// "<profile id>|<group index>" -> the last volume and mute of a channel's apps, so they can be
    /// changed while an app is closed and are put back when it starts.
    pub held: BTreeMap<String, Held>,
    /// "<profile id>|<group index>" -> the colour of that channel's scribble strip, as a Mackie colour
    /// number (1 to 7). None stored = follow the Active Channel colour.
    pub strip_colours: BTreeMap<String, u8>,
    /// Profile id -> how to drive the controller's scribble strips (none stored = guess from the name).
    pub scribble: BTreeMap<String, mixercraft_core::scribble::ScribbleConfig>,
}

/// What pressing Solo on a second thing does while one is already soloed.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub enum SoloMode {
    /// The solo moves to the new one.
    #[default]
    Move,
    /// The new one is heard as well.
    Add,
}

/// What a channel with apps on it was last set to.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Held {
    /// What the channel controlled at the time; settings are dropped if that changes.
    pub target: String,
    /// Where the fader was, 0..1 (before gain).
    pub position: f32,
    pub muted: bool,
}

/// Colours for the mixer's channel strips, as red, green, blue.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct StripColours {
    /// The light on a strip whose app or device is available and can be heard.
    pub assigned: [u8; 3],
    /// The light and outline of a muted strip.
    pub muted: [u8; 3],
    /// The outline and button of a locked channel.
    pub locked: [u8; 3],
    /// The light and Solo button of the channel that is soloed.
    pub solo: [u8; 3],
}

impl Default for StripColours {
    fn default() -> Self {
        Self {
            assigned: [255, 193, 77],
            muted: [255, 98, 89],
            locked: [255, 193, 77],
            solo: [0, 200, 255],
        }
    }
}

/// What has been installed from the profile store.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct StorePrefs {
    /// Profile name -> the checksum of the store version that was installed (to spot updates).
    pub installed: BTreeMap<String, String>,
}

/// The on-screen display shown when a channel changes.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Osd {
    pub enabled: bool,
    /// "top-left", "top-center", "top-right", "center", "bottom-left", "bottom-center", "bottom-right".
    pub position: String,
    /// Which monitor, counting from 0 (0 = the main one).
    pub monitor: u32,
    /// 0.2..=1.0
    pub opacity: f32,
    /// How long it stays, in milliseconds.
    pub duration_ms: u32,
    /// Distance from the screen edge, in pixels.
    pub margin: u32,
    /// "#rrggbb" colours.
    pub background: String,
    pub foreground: String,
    pub accent: String,
}

impl Default for Osd {
    fn default() -> Self {
        Self {
            enabled: false,
            position: "bottom-center".into(),
            monitor: 0,
            opacity: 0.92,
            duration_ms: 1600,
            margin: 48,
            background: "#202226".into(),
            foreground: "#f2f2f2".into(),
            accent: "#ff8800".into(),
        }
    }
}

/// Which plugins are on, and their settings.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct PluginPrefs {
    /// Plugin ids to start at launch (turned on with Activate).
    pub enabled: Vec<String>,
    /// Per-plugin setting values the user entered, as text. Converted to each setting's type on load.
    pub values: BTreeMap<String, BTreeMap<String, String>>,
    /// Per-plugin choices on its Log tab. A plugin not listed logs at the Information level.
    pub logs: BTreeMap<String, PluginLogPrefs>,
}

/// Whether one plugin's log is kept, and how much goes in it.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct PluginLogPrefs {
    pub enabled: bool,
    /// "error", "warn", "info", "debug" or "trace".
    pub level: String,
}

impl Default for PluginLogPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            level: "info".into(),
        }
    }
}

/// Colours: a theme from the ArtCraft theme library, in light or dark.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Appearance {
    /// "system", "light" or "dark".
    pub mode: String,
    /// A theme id, e.g. `craft.pro`, or the id of a custom theme in the Themes folder.
    pub theme: String,
    /// Use the theme chosen for the whole ArtCraft suite (the shared suite folder) instead of this choice.
    pub follow_suite: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            node_path: String::new(),
            pickup: true,
            profile: "Behringer X-TOUCH MINI".into(),
            tray_on_close: false,
            tray_on_minimize: false,
            start_minimized: false,
            wrap_mixer: false,
            mixer_zoom: 0,
            strips_on_top: false,
            start_with_windows: false,
            window_width: 0,
            window_height: 0,
            hold_ms: 450,
            press_gap_ms: 300,
            without_midi: false,
        }
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            mode: "dark".into(),
            theme: "craft.pro".into(),
            follow_suite: false,
        }
    }
}

impl Settings for Prefs {
    const APP_ID: &'static str = "mixercraft";
    const SCHEMA_VERSION: u32 = 1;

    fn migrate(_from: u32, _doc: &mut DocumentMut) -> Result<(), MigrateError> {
        Ok(())
    }
}

/// What the window needs to know before it exists: whether to start hidden.
pub struct Startup {
    /// The window's remembered size, if it has one.
    pub size: Option<[f32; 2]>,
    /// Start without showing the window.
    pub minimized: bool,
    /// A tray option is on, so "minimised" means "in the tray".
    pub tray: bool,
}

/// Read the start-up options straight from the settings file (the full store is opened later).
pub fn peek_startup(settings_dir: &std::path::Path) -> Startup {
    let flag = |doc: &DocumentMut, key: &str| {
        doc.get("general")
            .and_then(|g| g.get(key))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    };
    let doc = std::fs::read_to_string(settings_dir.join("config.toml"))
        .ok()
        .and_then(|t| t.parse::<DocumentMut>().ok());
    match doc {
        Some(d) => Startup {
            size: {
                let n = |k: &str| {
                    d.get("general")
                        .and_then(|g| g.get(k))
                        .and_then(|v| v.as_integer())
                        .unwrap_or(0)
                };
                let (w, h) = (n("window_width"), n("window_height"));
                (w >= 400 && h >= 300).then_some([w.min(10000) as f32, h.min(10000) as f32])
            },
            minimized: flag(&d, "start_minimized"),
            tray: flag(&d, "tray_on_close") || flag(&d, "tray_on_minimize"),
        },
        None => Startup {
            size: None,
            minimized: false,
            tray: false,
        },
    }
}
