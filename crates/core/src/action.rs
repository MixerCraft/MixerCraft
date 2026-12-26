//! What a spare button does when pressed. Stored as a short string in the settings file
//! (`media:play_pause`, `device:<id>`, `run:<path>|<args>`, `keys:ctrl+alt+m`, `plugin:<id>/<button>`,
//! `mute:toggle|<target>`, `level:30|<target>`, `solo:<target>`, `window:<exe>`, `profile:<name>`,
//! `wait:500`),
//! which keeps old settings readable and the file easy to edit by hand.

use crate::keys::KeyCombo;
use serde::{Deserialize, Serialize};

/// How a soundboard button treats its sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundMode {
    /// Plays to the end; pressing again starts it over.
    #[default]
    Play,
    /// Pressing again while it plays stops it.
    PlayStop,
    /// Plays while the button is held, and stops when it is let go.
    WhileHeld,
}

impl SoundMode {
    pub const ALL: [Self; 3] = [Self::Play, Self::PlayStop, Self::WhileHeld];

    /// The name shown in the sound editor.
    pub fn label(self) -> &'static str {
        match self {
            Self::Play => "Play (press again to restart)",
            Self::PlayStop => "Play / stop (press again to stop)",
            Self::WhileHeld => "Play while held",
        }
    }
}

/// One soundboard sound: the file, which part of it, and how it is played.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundSettings {
    pub path: String,
    pub mode: SoundMode,
    /// The part of the file to play, as fractions of its length (0.0 to 1.0).
    pub start: f32,
    pub end: f32,
    /// 1.0 = normal speed (and pitch).
    pub speed: f32,
    /// 1.0 = as recorded.
    pub volume: f32,
    /// The playback device by name; empty = the system default. (Older settings; see `outputs`.)
    pub device: String,
    /// The playback devices to play on at once (an empty name is the system default). `None` = `device`.
    pub outputs: Option<Vec<String>>,
    /// Also send the sound to the virtual microphone, so people in a call hear it.
    pub to_mic: bool,
    pub looping: bool,
}

impl SoundSettings {
    /// The speakers or headphones this sound plays on (the virtual microphone is separate).
    pub fn targets(&self) -> Vec<String> {
        self.outputs
            .clone()
            .unwrap_or_else(|| vec![self.device.clone()])
    }
}

impl Default for SoundSettings {
    fn default() -> Self {
        Self {
            path: String::new(),
            mode: SoundMode::Play,
            start: 0.0,
            end: 1.0,
            speed: 1.0,
            volume: 1.0,
            device: String::new(),
            outputs: None,
            to_mic: true,
            looping: false,
        }
    }
}

/// What a record button listens to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordFrom {
    #[default]
    Mic,
    /// Everything played on a speaker or headphone device.
    Output,
    /// One application's sound only (Discord, a game...).
    App,
}

impl RecordFrom {
    pub const ALL: [Self; 3] = [Self::Mic, Self::Output, Self::App];

    /// The name shown on the Buttons page.
    pub fn label(self) -> &'static str {
        match self {
            Self::Mic => "A microphone",
            Self::Output => "What a speaker plays",
            Self::App => "One app",
        }
    }
}

/// How it starts and stops follows the button gesture: a hold records until let go, anything else
/// starts on one go and stops on the next.
///
/// Live recording into the Sounds folder (as `Recordings\<name>.wav`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordSettings {
    /// The file name, without folder or extension.
    pub name: String,
    pub source: RecordFrom,
    /// The microphone or speaker device by name; empty = the system default.
    pub device: String,
    /// The application's executable name (`discord.exe`) when recording one app.
    pub app: String,
}

impl Default for RecordSettings {
    fn default() -> Self {
        Self {
            name: "Recording".into(),
            source: RecordFrom::Mic,
            device: String::new(),
            app: String::new(),
        }
    }
}

/// The media keys a button can press.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKey {
    PlayPause,
    Stop,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    Mute,
}

impl MediaKey {
    pub const ALL: [MediaKey; 7] = [
        Self::PlayPause,
        Self::Stop,
        Self::Next,
        Self::Previous,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::Mute,
    ];

    /// The Windows virtual-key code.
    pub fn vk(self) -> u16 {
        match self {
            Self::PlayPause => 0xB3,
            Self::Stop => 0xB2,
            Self::Next => 0xB0,
            Self::Previous => 0xB1,
            Self::VolumeUp => 0xAF,
            Self::VolumeDown => 0xAE,
            Self::Mute => 0xAD,
        }
    }

    /// The name used in saved settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::PlayPause => "play_pause",
            Self::Stop => "stop",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::VolumeUp => "volume_up",
            Self::VolumeDown => "volume_down",
            Self::Mute => "mute",
        }
    }

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::PlayPause => "Media: Play / Pause",
            Self::Stop => "Media: Stop",
            Self::Next => "Media: Next track",
            Self::Previous => "Media: Previous track",
            Self::VolumeUp => "System volume up",
            Self::VolumeDown => "System volume down",
            Self::Mute => "System mute",
        }
    }

    /// Read a saved name.
    fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == s)
    }
}

/// What a mute step does to its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MuteHow {
    /// Mute it if it can be heard, unmute it if it is muted.
    #[default]
    Toggle,
    Mute,
    Unmute,
}

impl MuteHow {
    pub const ALL: [Self; 3] = [Self::Toggle, Self::Mute, Self::Unmute];

    /// The name used in saved settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Mute => "mute",
            Self::Unmute => "unmute",
        }
    }

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Toggle => "Mute / unmute",
            Self::Mute => "Mute",
            Self::Unmute => "Unmute",
        }
    }
}

/// The longest pause one "wait" step can make, in milliseconds.
pub const MAX_WAIT_MS: u32 = 60_000;

/// Something a button can do.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    None,
    Media(MediaKey),
    /// Make this device the default (output or input, whichever it is).
    SetDefaultDevice(String),
    /// Switch the default output (or input) to the next device in the chosen list; an empty list
    /// means every active device.
    CycleOutput(Vec<String>),
    CycleInput(Vec<String>),
    /// Open a file or start a program; `args` may be empty. An empty `path` is "not filled in yet".
    RunFile {
        path: String,
        args: String,
    },
    /// Send a key combination (stored as text; see [`KeyCombo`]). Empty = not filled in yet.
    Keys(String),
    /// Play a sound file (a soundboard button).
    Sound(SoundSettings),
    /// Record from a microphone into a sound file.
    Record(RecordSettings),
    /// Stop every sound that is playing.
    StopSounds,
    /// Mute or unmute an app, a device or a plugin's channel. `target` is written the same way as a
    /// mixer channel's target (`master`, `focus`, `session:<exe>`, `device:<id>`, `plugin:<id>/<x>`);
    /// empty means "not chosen yet".
    Mute {
        target: String,
        how: MuteHow,
    },
    /// Put the volume of a target (written as for [`Action::Mute`]) at a set level.
    SetLevel {
        target: String,
        percent: u8,
    },
    /// Mute everything of the same kind as `target` (written as for [`Action::Mute`]), so that it
    /// is the only one heard. Doing it again puts the others back.
    Solo {
        target: String,
    },
    /// Bring a running program's window to the front. The text is the program's file name.
    ShowWindow(String),
    /// Load another controller profile, by name. Empty means "not chosen yet".
    SwitchProfile(String),
    /// Pause before the button's next step.
    Wait(u32),
    /// A button offered by a plugin.
    Plugin {
        plugin_id: String,
        button_id: String,
        /// The number typed on the button, for plugin buttons that take one.
        amount: Option<u16>,
    },
}

/// Read `<plugin id>/<button id>`.
fn plugin(rest: &str, amount: Option<u16>) -> Action {
    rest.split_once('/')
        .map_or(Action::None, |(p, b)| Action::Plugin {
            plugin_id: p.into(),
            button_id: b.into(),
            amount,
        })
}

impl Action {
    /// Read an action from its saved text.
    pub fn parse(s: &str) -> Action {
        if s.is_empty() {
            return Action::None;
        }
        let Some((kind, rest)) = s.split_once(':') else {
            return Action::None;
        };
        match kind {
            "media" => MediaKey::from_id(rest).map_or(Action::None, Action::Media),
            "device" => Action::SetDefaultDevice(rest.to_string()),
            "cycle" => {
                // `output` / `input` (every device, the combined form) or
                // `output=<id>|<id>` for a chosen list.
                let (what, list) = rest.split_once('=').unwrap_or((rest, ""));
                let ids: Vec<String> = list
                    .split('|')
                    .filter(|i| !i.is_empty())
                    .map(String::from)
                    .collect();
                match what {
                    "output" => Action::CycleOutput(ids),
                    "input" => Action::CycleInput(ids),
                    _ => Action::None,
                }
            }
            // A path can't contain '|' on Windows, so the first one separates the arguments.
            "run" => {
                let (path, args) = rest.split_once('|').unwrap_or((rest, ""));
                Action::RunFile {
                    path: path.to_string(),
                    args: args.to_string(),
                }
            }
            "keys" => Action::Keys(rest.to_string()),
            "sound" => Action::Sound(serde_json::from_str(rest).unwrap_or_default()),
            "record" => Action::Record(serde_json::from_str(rest).unwrap_or_default()),
            "stopsounds" => Action::StopSounds,
            // The setting comes first, so that a target may contain any character.
            "mute" => rest
                .split_once('|')
                .and_then(|(how, target)| {
                    let how = MuteHow::ALL.into_iter().find(|h| h.id() == how)?;
                    Some(Action::Mute {
                        target: target.to_string(),
                        how,
                    })
                })
                .unwrap_or(Action::None),
            "level" => rest
                .split_once('|')
                .and_then(|(percent, target)| {
                    Some(Action::SetLevel {
                        target: target.to_string(),
                        percent: percent.parse::<u8>().ok()?.min(100),
                    })
                })
                .unwrap_or(Action::None),
            "solo" => Action::Solo {
                target: rest.to_string(),
            },
            "window" => Action::ShowWindow(rest.to_string()),
            "profile" => Action::SwitchProfile(rest.to_string()),
            "wait" => rest
                .parse::<u32>()
                .map_or(Action::None, |ms| Action::Wait(ms.min(MAX_WAIT_MS))),
            "plugin" => plugin(rest, None),
            // `plugin@25:...`: the number typed on the button.
            k if k.starts_with("plugin@") => plugin(rest, k["plugin@".len()..].parse().ok()),
            _ => Action::None,
        }
    }

    /// The text an action is saved as.
    pub fn encode(&self) -> String {
        match self {
            Action::None => String::new(),
            Action::Media(k) => format!("media:{}", k.id()),
            Action::SetDefaultDevice(id) => format!("device:{id}"),
            Action::CycleOutput(ids) if ids.is_empty() => "cycle:output".into(),
            Action::CycleOutput(ids) => format!("cycle:output={}", ids.join("|")),
            Action::CycleInput(ids) if ids.is_empty() => "cycle:input".into(),
            Action::CycleInput(ids) => format!("cycle:input={}", ids.join("|")),
            Action::RunFile { path, args } if args.is_empty() => format!("run:{path}"),
            Action::RunFile { path, args } => format!("run:{path}|{args}"),
            Action::Keys(k) => format!("keys:{k}"),
            Action::Sound(s) => format!("sound:{}", serde_json::to_string(s).unwrap_or_default()),
            Action::Record(r) => {
                format!("record:{}", serde_json::to_string(r).unwrap_or_default())
            }
            Action::StopSounds => "stopsounds:all".into(),
            Action::Mute { target, how } => format!("mute:{}|{target}", how.id()),
            Action::SetLevel { target, percent } => format!("level:{percent}|{target}"),
            Action::SwitchProfile(name) => format!("profile:{name}"),
            Action::Solo { target } => format!("solo:{target}"),
            Action::ShowWindow(exe) => format!("window:{exe}"),
            Action::Wait(ms) => format!("wait:{ms}"),
            Action::Plugin {
                plugin_id,
                button_id,
                amount: None,
            } => format!("plugin:{plugin_id}/{button_id}"),
            Action::Plugin {
                plugin_id,
                button_id,
                amount: Some(n),
            } => format!("plugin@{n}:{plugin_id}/{button_id}"),
        }
    }

    /// Whether the action is fully set up (a "Run file" with no path, say, is not).
    pub fn is_ready(&self) -> bool {
        match self {
            Action::None => false,
            Action::RunFile { path, .. } => !path.trim().is_empty(),
            Action::Keys(k) => KeyCombo::parse(k).is_ok(),
            Action::Mute { target, .. } | Action::SetLevel { target, .. } => !target.is_empty(),
            Action::SwitchProfile(name) => !name.is_empty(),
            Action::Solo { target } => !target.is_empty(),
            Action::ShowWindow(exe) => !exe.is_empty(),
            Action::Wait(ms) => *ms > 0,
            Action::Sound(s) => !s.path.trim().is_empty(),
            Action::Record(r) => {
                !r.name.trim().is_empty() && (r.source != RecordFrom::App || !r.app.is_empty())
            }
            _ => true,
        }
    }
}

/// What a button does when pressed: one or several actions, run in order. A single action is stored
/// exactly as before (`media:play_pause`), so settings from older versions load unchanged; several are
/// stored as `multi:` followed by a JSON list of those same texts.
pub fn parse_list(s: &str) -> Vec<Action> {
    if let Some(json) = s.strip_prefix("multi:") {
        let texts: Vec<String> = serde_json::from_str(json).unwrap_or_default();
        // A list inside a list is not a thing; it reads as "no action".
        return texts
            .iter()
            .take(MAX_ACTIONS)
            .map(|t| Action::parse(t))
            .collect();
    }
    match Action::parse(s) {
        Action::None => Vec::new(),
        one => vec![one],
    }
}

/// The text to store for a button's actions (empty = nothing; see [`parse_list`]).
pub fn encode_list(list: &[Action]) -> String {
    match list {
        [] => String::new(),
        [one] => one.encode(),
        many => format!(
            "multi:{}",
            serde_json::to_string(&many.iter().map(Action::encode).collect::<Vec<_>>())
                .unwrap_or_default()
        ),
    }
}

/// A button can hold at most this many actions.
pub const MAX_ACTIONS: usize = 24;

/// The id to switch to for a "cycle" action: the device after the current default, wrapping around.
/// `devices` is every active device of one direction, in order, with whether it is the default.
pub fn next_in_cycle(devices: &[(String, bool)]) -> Option<&str> {
    if devices.len() < 2 {
        return None;
    }
    let current = devices
        .iter()
        .position(|(_, is_default)| *is_default)
        .unwrap_or(devices.len() - 1);
    Some(devices[(current + 1) % devices.len()].0.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_can_hold_several_actions_and_old_settings_still_load() {
        // Old style: one action, stored as it always was.
        assert_eq!(
            parse_list("media:play_pause"),
            vec![Action::Media(MediaKey::PlayPause)]
        );
        assert_eq!(parse_list(""), Vec::<Action>::new());
        assert_eq!(
            encode_list(&[Action::Media(MediaKey::PlayPause)]),
            "media:play_pause"
        );
        // Several: output device, input device, a media key and a program.
        let many = vec![
            Action::SetDefaultDevice("out".into()),
            Action::CycleInput(vec!["a".into(), "b".into()]),
            Action::Media(MediaKey::Next),
            Action::RunFile {
                path: r"C:\Program Files\App|odd.exe".replace('|', ""),
                args: "--x \"quoted | pipe\"".into(),
            },
            Action::Keys("ctrl+alt+m".into()),
        ];
        let text = encode_list(&many);
        assert!(text.starts_with("multi:["));
        assert_eq!(parse_list(&text), many);
        // Rows still being filled in survive a save and load.
        let rows = vec![Action::Media(MediaKey::Next), Action::None];
        assert_eq!(parse_list(&encode_list(&rows)), rows);
        // Garbage and nesting are harmless; the size is capped.
        assert!(parse_list("multi:not json").is_empty());
        assert_eq!(
            parse_list(r#"multi:["multi:[\"media:next\"]"]"#),
            vec![Action::None]
        );
        let huge = encode_list(&vec![Action::Media(MediaKey::Next); 50]);
        assert_eq!(parse_list(&huge).len(), MAX_ACTIONS);
    }

    #[test]
    fn every_action_roundtrips() {
        let all = [
            Action::Media(MediaKey::PlayPause),
            Action::Media(MediaKey::VolumeDown),
            Action::SetDefaultDevice("{0.0.0.00000000}.{abc-123}".into()),
            Action::CycleOutput(vec![]),
            Action::CycleInput(vec![]),
            Action::CycleOutput(vec!["{0.0.0.0}.{a}".into(), "{0.0.0.0}.{b}".into()]),
            Action::CycleInput(vec!["{0.0.1.0}.{c}".into()]),
            Action::RunFile {
                path: r"C:\Program Files\App\app.exe".into(),
                args: String::new(),
            },
            Action::RunFile {
                path: r"C:\a b\x.bat".into(),
                args: "--flag \"quoted value\"".into(),
            },
            Action::Keys("ctrl+shift+m".into()),
            Action::Plugin {
                plugin_id: "com.midi-mixer.obs".into(),
                button_id: "record".into(),
                amount: None,
            },
            Action::Plugin {
                plugin_id: "com.mixercraft.keylight".into(),
                button_id: "KEY1:d0u".into(),
                amount: Some(25),
            },
        ];
        for a in all {
            assert_eq!(Action::parse(&a.encode()), a, "{a:?}");
        }
        for k in MediaKey::ALL {
            assert_eq!(Action::parse(&Action::Media(k).encode()), Action::Media(k));
        }
    }

    #[test]
    fn old_and_unknown_settings_still_parse() {
        // Settings written before actions existed held only plugin bindings.
        assert_eq!(
            Action::parse("plugin:com.x/btn"),
            Action::Plugin {
                plugin_id: "com.x".into(),
                button_id: "btn".into(),
                amount: None
            }
        );
        let typed = Action::parse("plugin@25:com.x/btn");
        assert_eq!(typed.encode(), "plugin@25:com.x/btn");
        assert_eq!(Action::parse(""), Action::None);
        assert_eq!(Action::parse("media:nonsense"), Action::None);
        assert_eq!(Action::parse("something:else"), Action::None);
        assert_eq!(Action::parse("garbage"), Action::None);
    }

    #[test]
    fn mute_level_profile_and_wait_steps_round_trip() {
        let steps = [
            Action::Mute {
                target: "session:discord.exe".into(),
                how: MuteHow::Toggle,
            },
            // A plugin's channel names may hold separators; the target comes last so they survive.
            Action::Mute {
                target: "plugin:com.x/a|b".into(),
                how: MuteHow::Unmute,
            },
            Action::SetLevel {
                target: "master".into(),
                percent: 30,
            },
            Action::SwitchProfile("My layout: games".into()),
            Action::Solo {
                target: "session:spotify.exe".into(),
            },
            Action::ShowWindow("obs64.exe".into()),
            Action::Wait(1500),
        ];
        for a in &steps {
            assert_eq!(&Action::parse(&a.encode()), a);
            assert!(a.is_ready());
        }
        assert_eq!(parse_list(&encode_list(&steps)), steps);
        // Out-of-range and damaged settings are made safe.
        assert_eq!(
            Action::parse("level:250|master"),
            Action::SetLevel {
                target: "master".into(),
                percent: 100
            }
        );
        assert_eq!(Action::parse("wait:999999999"), Action::Wait(MAX_WAIT_MS));
        assert_eq!(Action::parse("mute:sideways|master"), Action::None);
        assert!(!Action::parse("mute:toggle|").is_ready());
        assert!(!Action::parse("profile:").is_ready());
    }

    #[test]
    fn readiness() {
        assert!(Action::Media(MediaKey::Next).is_ready());
        assert!(
            !Action::RunFile {
                path: "  ".into(),
                args: String::new()
            }
            .is_ready()
        );
        assert!(!Action::Keys("ctrl+banana".into()).is_ready());
        assert!(Action::Keys("ctrl+alt+m".into()).is_ready());
        assert!(!Action::None.is_ready());
    }

    #[test]
    fn media_keys_use_the_windows_codes() {
        assert_eq!(MediaKey::PlayPause.vk(), 0xB3);
        assert_eq!(MediaKey::Mute.vk(), 0xAD);
    }

    #[test]
    fn cycling_wraps_and_needs_two_devices() {
        let d = |v: &[(&str, bool)]| {
            v.iter()
                .map(|(i, b)| (i.to_string(), *b))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            next_in_cycle(&d(&[("a", true), ("b", false), ("c", false)])),
            Some("b")
        );
        assert_eq!(
            next_in_cycle(&d(&[("a", false), ("b", false), ("c", true)])),
            Some("a")
        );
        assert_eq!(next_in_cycle(&d(&[("a", true)])), None);
        assert_eq!(next_in_cycle(&[]), None);
        // No default known: start from the first.
        assert_eq!(next_in_cycle(&d(&[("a", false), ("b", false)])), Some("a"));
    }

    #[test]
    fn soundboard_actions_round_trip() {
        let sound = Action::Sound(SoundSettings {
            path: "C:\\Sounds\\air horn.wav".into(),
            mode: SoundMode::WhileHeld,
            start: 0.1,
            end: 0.8,
            speed: 1.5,
            volume: 0.5,
            device: "Speakers (Realtek)".into(),
            outputs: Some(vec![String::new(), "Headset".into()]),
            to_mic: false,
            looping: true,
        });
        assert_eq!(Action::parse(&sound.encode()), sound);
        assert!(sound.is_ready());
        assert!(!Action::Sound(SoundSettings::default()).is_ready());
        let rec = Action::Record(RecordSettings {
            name: "Take 1".into(),
            source: RecordFrom::App,
            device: String::new(),
            app: "discord.exe".into(),
        });
        assert_eq!(Action::parse(&rec.encode()), rec);
        assert_eq!(Action::parse("stopsounds:all"), Action::StopSounds);
        // Damaged settings read as defaults rather than failing.
        assert_eq!(
            Action::parse("sound:not json"),
            Action::Sound(SoundSettings::default())
        );
        // A sound and a recording can share a button's list.
        let both = [sound, rec];
        assert_eq!(parse_list(&encode_list(&both)), both);
    }
}
