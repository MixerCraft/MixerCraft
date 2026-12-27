//! The plugin <-> host message set.
//!
//! Taken from `midi-mixer-plugin`'s `nodePolyfill.ts`. A plugin sends `[channel, id, args]`
//! (`id` is non-null only for request/response calls). The host sends `[event, args]`; a reply
//! to a request uses the request's id as the event name.

use serde_json::{Value, json};

/// The button roles a plugin can be asked to act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ButtonKind {
    Mute,
    Assign,
    Run,
    Generic,
}

impl ButtonKind {
    /// Read a button role.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "mute" => Self::Mute,
            "assign" => Self::Assign,
            "run" => Self::Run,
            "generic" => Self::Generic,
            _ => return None,
        })
    }
    /// The role's name in messages.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mute => "mute",
            Self::Assign => "assign",
            Self::Run => "run",
            Self::Generic => "generic",
        }
    }
}

/// How many sub-menus deep a plugin can put something.
pub const MAX_GROUP_DEPTH: usize = 3;

/// The number a plugin's button asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmountSpec {
    pub label: String,
    pub suffix: String,
    pub min: u16,
    pub max: u16,
    pub default: u16,
}

/// The lights a plugin can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndicatorKind {
    Volume,
    Meter,
}

/// What a channel's on/off button does, which decides how it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StripButton {
    /// Sound: a speaker that lights while muted.
    #[default]
    Mute,
    /// Something that is switched on and off: a bulb, lit while on.
    Power,
    /// A screen that is dimmed and restored.
    Screen,
}

/// The parts a mixer strip has for one of a plugin's channels (MixerCraft extension).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripStyle {
    pub meter: bool,
    pub solo: bool,
    pub button: StripButton,
}

impl Default for StripStyle {
    /// A sound channel: level meter, Solo and mute.
    fn default() -> Self {
        Self {
            meter: true,
            solo: true,
            button: StripButton::Mute,
        }
    }
}

impl StripStyle {
    /// Change what `options` names (`meter`, `solo`, `button`), leaving the rest. Choosing a button
    /// other than mute drops the meter and Solo unless they are asked for.
    pub fn with(mut self, options: &Value) -> Self {
        if let Some(button) = options.get("button").and_then(Value::as_str) {
            self.button = match button {
                "power" => StripButton::Power,
                "screen" => StripButton::Screen,
                _ => StripButton::Mute,
            };
            if self.button != StripButton::Mute {
                (self.meter, self.solo) = (false, false);
            }
        }
        let flag = |key: &str| options.get(key).and_then(Value::as_bool);
        self.meter = flag("meter").unwrap_or(self.meter);
        self.solo = flag("solo").unwrap_or(self.solo);
        self
    }
}

/// Something a plugin did, in terms the app understands.
#[derive(Debug, Clone, PartialEq)]
pub enum PluginEvent {
    Log {
        level: String,
        message: String,
    },
    Notification(String),
    Ready,
    /// Create or update an assignment entry (`new Assignment(id, { name })` sends this).
    AssignmentUpdated {
        id: String,
        name: Option<String>,
    },
    /// Remove an assignment or button type.
    Removed {
        id: String,
    },
    /// Create or update a generic button type.
    ButtonTypeUpdated {
        id: String,
        name: Option<String>,
    },
    /// MixerCraft extension: the sub-menu an assignment or button type is listed under, and the
    /// shorter name it has there.
    Group {
        id: String,
        path: Vec<String>,
        label: Option<String>,
    },
    /// MixerCraft extension: what the mixer strip of an assignment shows.
    StripStyle {
        id: String,
        style: StripStyle,
    },
    /// MixerCraft extension: this button takes a number, typed where the button is set up.
    ButtonAmount {
        id: String,
        spec: AmountSpec,
    },
    ButtonIndicator {
        id: String,
        button: ButtonKind,
        on: bool,
    },
    Indicator {
        id: String,
        indicator: IndicatorKind,
        level: f32,
    },
    /// Minimum ms between volume updates the plugin wants (50..=1000).
    Throttle {
        id: String,
        ms: u32,
    },
    /// MixerCraft extension: give the mixer strip of an assignment a small lamp, and light it or not.
    StripLamp {
        id: String,
        on: bool,
    },
    SettingsStatus {
        key: String,
        text: String,
    },
    /// MixerCraft extension: create or replace a screen (a sub-menu page of the plugin). `tree` is the
    /// declarative description of its contents; see `docs/PLUGIN_SCREENS.md`.
    Screen {
        id: String,
        title: String,
        tree: Value,
    },
    ScreenRemoved {
        id: String,
    },
    Stats {
        ram_kb: f64,
        cpu_percent: f64,
        run_time_ms: f64,
    },
    /// The plugin process ended.
    Exited {
        code: Option<i32>,
    },
}

/// A request that needs a reply from the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    GetManifest,
    GetSettings,
}

/// A message from a plugin.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Event(PluginEvent),
    Request {
        id: String,
        request: Request,
    },
    /// The plugin finished its `$MM.onClose` handler (or had none). The host now ends the process.
    CloseAck,
    /// Valid envelope we don't know (a newer plugin API). Ignored, but logged by the caller.
    Unknown(String),
}

/// A message that could not be understood.
#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("not JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("message is not a [channel, id, args] array")]
    Shape,
}

/// Parse one line from a plugin.
pub fn parse_line(line: &str) -> Result<Incoming, ProtocolError> {
    let v: Value = serde_json::from_str(line)?;
    let arr = v.as_array().ok_or(ProtocolError::Shape)?;
    let channel = arr
        .first()
        .and_then(Value::as_str)
        .ok_or(ProtocolError::Shape)?;
    let id = arr.get(1).and_then(Value::as_str).map(str::to_owned);
    let empty = Vec::new();
    let args = arr.get(2).and_then(Value::as_array).unwrap_or(&empty);

    let s = |i: usize| args.get(i).and_then(Value::as_str).map(str::to_owned);
    let f = |i: usize| args.get(i).and_then(Value::as_f64);
    let name_of = |i: usize| {
        args.get(i)
            .and_then(|d| d.get("name"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };

    let event = match channel {
        "plugin-getManifest" | "plugin-getSettings" => {
            let id = id.ok_or(ProtocolError::Shape)?;
            let request = if channel == "plugin-getManifest" {
                Request::GetManifest
            } else {
                Request::GetSettings
            };
            return Ok(Incoming::Request { id, request });
        }
        "plugin-log" => PluginEvent::Log {
            level: s(0).unwrap_or_else(|| "log".into()),
            // console.log-style: remaining args joined; non-strings rendered as JSON.
            message: args
                .iter()
                .skip(1)
                .map(|a| a.as_str().map_or_else(|| a.to_string(), str::to_owned))
                .collect::<Vec<_>>()
                .join(" "),
        },
        "plugin-showNotification" => PluginEvent::Notification(s(0).unwrap_or_default()),
        "plugin-ready" => PluginEvent::Ready,
        "plugin-updateAssignment" => PluginEvent::AssignmentUpdated {
            id: s(0).ok_or(ProtocolError::Shape)?,
            name: name_of(1),
        },
        "plugin-removeAssignment" => PluginEvent::Removed {
            id: s(0).ok_or(ProtocolError::Shape)?,
        },
        "plugin-updateButtonType" => PluginEvent::ButtonTypeUpdated {
            id: s(0).ok_or(ProtocolError::Shape)?,
            name: name_of(1),
        },
        "plugin-setThrottle" => PluginEvent::Throttle {
            id: s(0).ok_or(ProtocolError::Shape)?,
            ms: f(1).unwrap_or(50.0).clamp(50.0, 1000.0) as u32,
        },
        "plugin-setGroup" => {
            let o = args.get(1);
            let short = |v: &Value| {
                v.as_str()
                    .map(|t| t.trim().chars().take(60).collect::<String>())
                    .filter(|t| !t.is_empty())
            };
            PluginEvent::Group {
                id: s(0).ok_or(ProtocolError::Shape)?,
                path: match o.and_then(|o| o.get("path")) {
                    Some(Value::Array(a)) => {
                        a.iter().filter_map(short).take(MAX_GROUP_DEPTH).collect()
                    }
                    Some(one) => short(one).into_iter().collect(),
                    None => Vec::new(),
                },
                label: o.and_then(|o| o.get("label")).and_then(short),
            }
        }
        "plugin-setStripStyle" => PluginEvent::StripStyle {
            id: s(0).ok_or(ProtocolError::Shape)?,
            style: args
                .get(1)
                .map_or_else(StripStyle::default, |o| StripStyle::default().with(o)),
        },
        "plugin-setStripLamp" => PluginEvent::StripLamp {
            id: s(0).ok_or(ProtocolError::Shape)?,
            on: args.get(1).and_then(Value::as_bool).unwrap_or(false),
        },
        "plugin-setButtonAmount" => {
            let id = s(0).ok_or(ProtocolError::Shape)?;
            let o = args.get(1);
            let text = |k: &str, or: &str| {
                o.and_then(|o| o.get(k))
                    .and_then(Value::as_str)
                    .unwrap_or(or)
                    .chars()
                    .take(40)
                    .collect::<String>()
            };
            let number = |k: &str, or: u16| {
                o.and_then(|o| o.get(k))
                    .and_then(Value::as_f64)
                    .map_or(or, |n| n.clamp(0.0, 10_000.0) as u16)
            };
            let min = number("min", 1);
            let max = number("max", 100).max(min);
            PluginEvent::ButtonAmount {
                id,
                spec: AmountSpec {
                    label: text("label", "Amount"),
                    suffix: text("suffix", ""),
                    min,
                    max,
                    default: number("default", min).clamp(min, max),
                },
            }
        }
        "plugin-setScreen" => {
            let id = s(0).ok_or(ProtocolError::Shape)?;
            let o = args.get(1);
            PluginEvent::Screen {
                title: o
                    .and_then(|o| o.get("title"))
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                    .map_or_else(|| id.clone(), str::to_owned),
                tree: o
                    .and_then(|o| o.get("tree"))
                    .cloned()
                    .unwrap_or(Value::Null),
                id,
            }
        }
        "plugin-removeScreen" => PluginEvent::ScreenRemoved {
            id: s(0).ok_or(ProtocolError::Shape)?,
        },
        "plugin-setSettingsStatus" => PluginEvent::SettingsStatus {
            key: s(0).ok_or(ProtocolError::Shape)?,
            text: s(1).unwrap_or_default(),
        },
        "plugin-stats" => {
            let o = args.first();
            let g = |k: &str| {
                o.and_then(|o| o.get(k))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
            };
            PluginEvent::Stats {
                ram_kb: g("ram"),
                cpu_percent: g("cpu"),
                run_time_ms: g("runTime"),
            }
        }
        other => {
            if let Some(kind) = other
                .strip_prefix("plugin-setButtonIndicator-")
                .and_then(ButtonKind::parse)
            {
                PluginEvent::ButtonIndicator {
                    id: s(0).ok_or(ProtocolError::Shape)?,
                    button: kind,
                    on: args.get(1).and_then(Value::as_bool).unwrap_or(false),
                }
            } else if let Some(ind) =
                other
                    .strip_prefix("plugin-setIndicator-")
                    .and_then(|k| match k {
                        "volume" => Some(IndicatorKind::Volume),
                        "meter" => Some(IndicatorKind::Meter),
                        _ => None,
                    })
            {
                PluginEvent::Indicator {
                    id: s(0).ok_or(ProtocolError::Shape)?,
                    indicator: ind,
                    level: f(1).unwrap_or(0.0).clamp(0.0, 1.0) as f32,
                }
            } else if other == "plugin-close" {
                return Ok(Incoming::CloseAck);
            } else {
                return Ok(Incoming::Unknown(other.to_owned()));
            }
        }
    };
    Ok(Incoming::Event(event))
}

/// A message from the host to a plugin.
#[derive(Debug, Clone, PartialEq)]
pub enum ToPlugin {
    /// A fader moved (0.0..=1.0). Honour the plugin's requested throttle before sending.
    Volume {
        id: String,
        value: f32,
    },
    Press {
        id: String,
        button: ButtonKind,
    },
    SettingsButton {
        key: String,
    },
    /// A button that takes a number was pressed.
    ButtonAmount {
        id: String,
        amount: u16,
    },
    /// The user used a control on a plugin screen. `value` is `true`/`false` for a toggle, a number
    /// for a slider, text for a select or text box, and `null` for a button.
    ScreenEvent {
        screen: String,
        element: String,
        value: Value,
    },
    /// Ask the plugin to shut down (it may take up to 10 s to clean up).
    Close,
    /// The reply to a [`Request`].
    Reply {
        id: String,
        value: Value,
    },
}

impl ToPlugin {
    /// The message as one line of JSON.
    pub fn to_line(&self) -> String {
        let v = match self {
            Self::Volume { id, value } => json!([format!("plugin-onVolume-{id}"), [value]]),
            Self::Press { id, button } => {
                json!([format!("plugin-onPress-{}-{id}", button.as_str()), []])
            }
            Self::ButtonAmount { id, amount } => {
                json!([format!("plugin-onButtonAmount-{id}"), [amount]])
            }
            Self::SettingsButton { key } => {
                json!([format!("plugin-onSettingsButtonPress-{key}"), []])
            }
            Self::ScreenEvent {
                screen,
                element,
                value,
            } => json!([format!("plugin-onScreenEvent-{screen}"), [element, value]]),
            Self::Close => json!(["plugin-close", []]),
            Self::Reply { id, value } => json!([id, [value]]),
        };
        v.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_can_choose_what_a_strip_has() {
        let style = |options: &str| match parse_line(&format!(
            r#"["plugin-setStripStyle",null,["mic",{options}]]"#
        ))
        .unwrap()
        {
            Incoming::Event(PluginEvent::StripStyle { style, .. }) => style,
            other => panic!("{other:?}"),
        };
        assert_eq!(style("{}"), StripStyle::default());
        let quiet = style(r#"{"solo":false}"#);
        assert!(quiet.meter && !quiet.solo && quiet.button == StripButton::Mute);
        let power = style(r#"{"button":"power"}"#);
        assert!(!power.meter && !power.solo && power.button == StripButton::Power);
        assert!(style(r#"{"button":"screen","meter":true}"#).meter);
    }

    #[test]
    fn parses_assignment_creation_and_indicators() {
        assert_eq!(
            parse_line(r#"["plugin-updateAssignment",null,["foo",{"name":"Foo"}]]"#).unwrap(),
            Incoming::Event(PluginEvent::AssignmentUpdated {
                id: "foo".into(),
                name: Some("Foo".into())
            })
        );
        assert_eq!(
            parse_line(r#"["plugin-setButtonIndicator-mute",null,["foo",true]]"#).unwrap(),
            Incoming::Event(PluginEvent::ButtonIndicator {
                id: "foo".into(),
                button: ButtonKind::Mute,
                on: true
            })
        );
        assert_eq!(
            parse_line(r#"["plugin-setIndicator-meter",null,["foo",1.7]]"#).unwrap(),
            Incoming::Event(PluginEvent::Indicator {
                id: "foo".into(),
                indicator: IndicatorKind::Meter,
                level: 1.0
            })
        );
    }

    #[test]
    fn plugins_can_put_things_in_sub_menus() {
        let group = |line: &str| match parse_line(line).unwrap() {
            Incoming::Event(PluginEvent::Group { id, path, label }) => (id, path, label),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            group(
                r#"["plugin-setGroup",null,["a",{"path":["Scenes"," ","Live","x","y"],"label":"Main"}]]"#
            ),
            (
                "a".into(),
                vec!["Scenes".into(), "Live".into(), "x".into()],
                Some("Main".into())
            )
        );
        assert_eq!(
            group(r#"["plugin-setGroup",null,["a",{"path":"In / out"}]]"#),
            ("a".into(), vec!["In / out".into()], None)
        );
        assert_eq!(
            group(r#"["plugin-setGroup",null,["a"]]"#),
            ("a".into(), Vec::new(), None)
        );
    }

    #[test]
    fn buttons_can_ask_for_a_number() {
        let Incoming::Event(PluginEvent::ButtonAmount { id, spec }) = parse_line(
            r#"["plugin-setButtonAmount",null,["up",{"label":"By","suffix":"%","min":1,"max":100,"default":500}]]"#,
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(
            (id.as_str(), spec.default, spec.suffix.as_str()),
            ("up", 100, "%")
        );
        assert_eq!(
            ToPlugin::ButtonAmount {
                id: "up".into(),
                amount: 25
            }
            .to_line(),
            r#"["plugin-onButtonAmount-up",[25]]"#
        );
    }

    #[test]
    fn screens_come_and_go_and_events_return() {
        let Incoming::Event(PluginEvent::Screen { id, title, tree }) = parse_line(
            r#"["plugin-setScreen",null,["voice",{"title":"Voice","tree":{"type":"text","text":"hi"}}]]"#,
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!((id.as_str(), title.as_str()), ("voice", "Voice"));
        assert_eq!(tree["text"], "hi");
        // No title: the id stands in.
        let Incoming::Event(PluginEvent::Screen { title, .. }) =
            parse_line(r#"["plugin-setScreen",null,["a",{}]]"#).unwrap()
        else {
            panic!()
        };
        assert_eq!(title, "a");
        assert_eq!(
            parse_line(r#"["plugin-removeScreen",null,["voice"]]"#).unwrap(),
            Incoming::Event(PluginEvent::ScreenRemoved { id: "voice".into() })
        );
        assert_eq!(
            ToPlugin::ScreenEvent {
                screen: "voice".into(),
                element: "mute".into(),
                value: json!(true)
            }
            .to_line(),
            r#"["plugin-onScreenEvent-voice",["mute",true]]"#
        );
    }

    #[test]
    fn requests_carry_an_id() {
        assert_eq!(
            parse_line(r#"["plugin-getSettings","01H",[]]"#).unwrap(),
            Incoming::Request {
                id: "01H".into(),
                request: Request::GetSettings
            }
        );
        assert!(parse_line(r#"["plugin-getSettings",null,[]]"#).is_err());
    }

    #[test]
    fn log_joins_arguments() {
        let Incoming::Event(PluginEvent::Log { level, message }) =
            parse_line(r#"["plugin-log",null,["info","hello",42,{"a":1}]]"#).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            (level.as_str(), message.as_str()),
            ("info", r#"hello 42 {"a":1}"#)
        );
    }

    #[test]
    fn close_ack_is_recognised() {
        assert_eq!(
            parse_line(r#"["plugin-close",null,[]]"#).unwrap(),
            Incoming::CloseAck
        );
    }

    #[test]
    fn unknown_channels_are_tolerated_and_garbage_is_not() {
        assert!(matches!(
            parse_line(r#"["plugin-somethingNew",null,[]]"#).unwrap(),
            Incoming::Unknown(_)
        ));
        assert!(parse_line("nope").is_err());
        assert!(parse_line(r#"{"a":1}"#).is_err());
    }

    #[test]
    fn host_messages_match_the_names_the_plugin_library_listens_for() {
        assert_eq!(
            ToPlugin::Volume {
                id: "foo".into(),
                value: 0.5
            }
            .to_line(),
            r#"["plugin-onVolume-foo",[0.5]]"#
        );
        assert_eq!(
            ToPlugin::Press {
                id: "foo".into(),
                button: ButtonKind::Run
            }
            .to_line(),
            r#"["plugin-onPress-run-foo",[]]"#
        );
        assert_eq!(
            ToPlugin::SettingsButton { key: "baz".into() }.to_line(),
            r#"["plugin-onSettingsButtonPress-baz",[]]"#
        );
        assert_eq!(
            ToPlugin::Reply {
                id: "01H".into(),
                value: json!({"a":1})
            }
            .to_line(),
            r#"["01H",[{"a":1}]]"#
        );
    }
}
