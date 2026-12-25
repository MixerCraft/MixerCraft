//! MIDI Mixer profile files: import **and** export.
//!
//! Written against real exported profiles (12 devices, shipped in `assets/Profiles` and tested), not
//! guessed. Where a file omits a field, the default is what MIDI Mixer's own editor shows: faders and
//! indicators default to CC, buttons to NoteOn; channel 1 (stored 0-based); control number 1; a pitch-bend
//! range of 0..16256. Fields MixerCraft does not use (`isTrusted`, extra `delta` direction hints) are
//! ignored, and anything that cannot be carried over is listed in [`Import::warnings`].

use crate::config::LightDefaults;
use crate::midi::{MidiAddress, MidiKind};
use crate::profile::{
    Button, Control, ControlKind, Fader, Group, Indicator, KnobRole, Knobs, Profile, Relative,
};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// Why a profile could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("That file isn't a MIDI Mixer profile (details: {0})")]
    Json(#[from] serde_json::Error),
}

/// The imported profile plus anything that couldn't be carried over.
#[derive(Debug)]
pub struct Import {
    pub profile: Profile,
    pub warnings: Vec<String>,
}

/// A profile exactly as MIDI Mixer writes it.
#[derive(Deserialize)]
struct RawProfile {
    name: String,
    input: Option<String>,
    output: Option<String>,
    #[serde(default)]
    preset: bool,
    /// MixerCraft's own addition; MIDI Mixer ignores it.
    #[serde(rename = "mixercraftLights", default)]
    lights: LightDefaults,
    #[serde(default)]
    controls: IndexMap<String, RawControl>,
    #[serde(default)]
    groups: IndexMap<String, RawGroup>,
}

/// One control in the file.
#[derive(Deserialize)]
struct RawControl {
    #[serde(default)]
    name: String,
    #[serde(rename = "type")]
    kind: String,
    control: Option<u8>,
    channel: Option<u8>,
    command: Option<String>,
    delta: Option<RawDelta>,
    #[serde(rename = "minValue")]
    min_value: Option<u16>,
    #[serde(rename = "maxValue")]
    max_value: Option<u16>,
    #[serde(rename = "automaticIndicator", default)]
    automatic_indicator: bool,
    #[serde(rename = "pushValue")]
    push_value: Option<u8>,
    #[serde(rename = "velocitySensitive", default)]
    velocity_sensitive: bool,
}

/// The values a relative knob sends for each direction.
#[derive(Deserialize)]
struct RawDelta {
    // Some files carry an empty `"delta": {}` (on a button), so both halves are optional.
    up: Option<u8>,
    down: Option<u8>,
}

/// One channel in the file.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawGroup {
    name: String,
    faders: Vec<String>,
    indicators: Vec<String>,
    #[serde(alias = "meterIndicators")]
    meters: Vec<String>,
    mute: Vec<String>,
    #[serde(rename = "muteIndicators")]
    mute_indicators: Vec<String>,
    assign: Vec<String>,
    #[serde(rename = "assignIndicators")]
    assign_indicators: Vec<String>,
    run: Vec<String>,
    #[serde(rename = "runIndicators")]
    run_indicators: Vec<String>,
    /// MixerCraft's own addition; MIDI Mixer ignores it.
    #[serde(rename = "mixercraftKnobs")]
    knobs: Knobs,
}

/// Read a MIDI message type name.
fn parse_command(text: &str) -> Option<MidiKind> {
    match text.to_ascii_lowercase().replace(['_', '-'], " ").trim() {
        "cc" => Some(MidiKind::ControlChange),
        "noteon" | "noteoff" | "note" => Some(MidiKind::Note),
        "pitch" | "pitchbend" | "pitch bend" => Some(MidiKind::PitchBend),
        "channel aftertouch" | "aftertouch" | "channelaftertouch" => {
            Some(MidiKind::ChannelPressure)
        }
        _ => None,
    }
}

/// The name of a message type as profiles write it.
fn command_name(kind: MidiKind) -> &'static str {
    match kind {
        MidiKind::ControlChange => "cc",
        MidiKind::Note => "noteon",
        MidiKind::PitchBend => "pitch",
        MidiKind::ChannelPressure => "channel aftertouch",
    }
}

/// Read a MIDI Mixer profile, noting anything that had to be skipped.
pub fn import(json: &str) -> Result<Import, ImportError> {
    let raw: RawProfile = serde_json::from_str(json)?;
    let mut warnings = Vec::new();
    let mut controls = Vec::new();

    for (id, c) in &raw.controls {
        let default_command = if c.kind == "input-button" {
            "noteon"
        } else {
            "cc"
        };
        let command = c.command.as_deref().unwrap_or(default_command);
        let Some(kind) = parse_command(command) else {
            warnings.push(format!(
                "“{}”: unsupported MIDI command `{command}`; control skipped",
                c.name
            ));
            continue;
        };
        let has_number = matches!(kind, MidiKind::ControlChange | MidiKind::Note);
        let address = MidiAddress {
            kind,
            channel: c.channel.unwrap_or(0).min(15),
            number: if has_number {
                c.control.unwrap_or(1).min(127)
            } else {
                0
            },
        };

        let kind = match c.kind.as_str() {
            "input-fader" => ControlKind::Fader(Fader {
                min: c.min_value,
                max: c.max_value,
                relative: c.delta.as_ref().and_then(|d| {
                    Some(Relative {
                        up: d.up?,
                        down: d.down?,
                        steps: 127,
                    })
                }),
            }),
            "input-button" => ControlKind::Button(Button {
                auto_indicator: c.automatic_indicator,
                push_value: c.push_value.unwrap_or(127).min(127),
                velocity_sensitive: c.velocity_sensitive,
            }),
            "output" => {
                // Pitch-bend motor faders use the full 14-bit range; everything else is 7-bit.
                let (lo, hi) = if address.kind == MidiKind::PitchBend {
                    (0, 16256)
                } else {
                    (0, 127)
                };
                let ceiling = address.kind.max_raw();
                ControlKind::Indicator(Indicator {
                    min: c.min_value.unwrap_or(lo).min(ceiling),
                    max: c.max_value.unwrap_or(hi).min(ceiling),
                })
            }
            other => {
                warnings.push(format!(
                    "“{}”: unknown control type `{other}`; control skipped",
                    c.name
                ));
                continue;
            }
        };
        controls.push(Control {
            id: id.clone(),
            name: c.name.clone(),
            address,
            kind,
        });
    }

    let known: std::collections::HashSet<&str> = controls.iter().map(|c| c.id.as_str()).collect();
    let mut groups = Vec::new();
    for (id, g) in raw.groups {
        let name = g.name.clone();
        let mut keep = |list: Vec<String>, what: &str| -> Vec<String> {
            list.into_iter()
                .filter(|cid| {
                    let ok = known.contains(cid.as_str());
                    if !ok {
                        warnings.push(format!(
                            "group “{name}”: {what} refers to a missing or skipped control"
                        ));
                    }
                    ok
                })
                .collect()
        };
        let mut knobs = Knobs::default();
        for role in KnobRole::ALL {
            *knobs.get_mut(role) = keep(g.knobs.get(role).clone(), "knob");
        }
        groups.push(Group {
            knobs,
            id,
            name: g.name.clone(),
            volume: keep(g.faders, "volume"),
            volume_indicators: keep(g.indicators, "volume indicator"),
            meter_indicators: keep(g.meters, "peak meter indicator"),
            mute: keep(g.mute, "mute"),
            mute_indicators: keep(g.mute_indicators, "mute indicator"),
            assign: keep(g.assign, "assign"),
            assign_indicators: keep(g.assign_indicators, "assign indicator"),
            run: keep(g.run, "run"),
            run_indicators: keep(g.run_indicators, "run indicator"),
        });
    }

    let id = format!(
        "mm-{}",
        raw.name
            .to_ascii_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("-")
    );
    Ok(Import {
        profile: Profile {
            id,
            name: raw.name,
            input: raw.input,
            output: raw.output,
            preset: raw.preset,
            controls,
            groups,
            lights: raw.lights,
        },
        warnings,
    })
}

/// Write a profile in MIDI Mixer's own format, so it can be opened there (and shared) as well.
pub fn export(profile: &Profile) -> String {
    let mut controls = Map::new();
    for c in &profile.controls {
        let mut o = Map::new();
        o.insert("name".into(), json!(c.name));
        o.insert(
            "type".into(),
            json!(match c.kind {
                ControlKind::Fader(_) => "input-fader",
                ControlKind::Button(_) => "input-button",
                ControlKind::Indicator(_) => "output",
            }),
        );
        o.insert("command".into(), json!(command_name(c.address.kind)));
        o.insert("channel".into(), json!(c.address.channel));
        if matches!(c.address.kind, MidiKind::ControlChange | MidiKind::Note) {
            o.insert("control".into(), json!(c.address.number));
        }
        match &c.kind {
            ControlKind::Fader(f) => {
                if let Some(r) = f.relative {
                    o.insert("delta".into(), json!({ "down": r.down, "up": r.up }));
                }
                if let Some(v) = f.min {
                    o.insert("minValue".into(), json!(v));
                }
                if let Some(v) = f.max {
                    o.insert("maxValue".into(), json!(v));
                }
            }
            ControlKind::Button(b) => {
                if b.auto_indicator {
                    o.insert("automaticIndicator".into(), json!(true));
                }
                if b.push_value != 127 {
                    o.insert("pushValue".into(), json!(b.push_value));
                }
                if b.velocity_sensitive {
                    o.insert("velocitySensitive".into(), json!(true));
                }
            }
            ControlKind::Indicator(i) => {
                o.insert("minValue".into(), json!(i.min));
                o.insert("maxValue".into(), json!(i.max));
            }
        }
        controls.insert(c.id.clone(), Value::Object(o));
    }
    let mut groups = Map::new();
    for g in &profile.groups {
        let mut group = json!({
                "name": g.name, "faders": g.volume, "indicators": g.volume_indicators, "meters": g.meter_indicators,
                "mute": g.mute, "muteIndicators": g.mute_indicators,
                "assign": g.assign, "assignIndicators": g.assign_indicators,
                "run": g.run, "runIndicators": g.run_indicators,
        });
        if g.knobs != Knobs::default() {
            group["mixercraftKnobs"] = json!(g.knobs);
        }
        groups.insert(g.id.clone(), group);
    }
    let mut root = Map::new();
    root.insert("name".into(), json!(profile.name));
    root.insert("input".into(), json!(profile.input));
    root.insert("output".into(), json!(profile.output));
    root.insert("preset".into(), json!(profile.preset));
    root.insert("controls".into(), Value::Object(controls));
    root.insert("groups".into(), Value::Object(groups));
    if profile.lights != LightDefaults::default() {
        root.insert("mixercraftLights".into(), json!(profile.lights));
    }
    serde_json::to_string_pretty(&Value::Object(root)).expect("a JSON value always serialises")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Engine;
    use crate::midi::MidiMessage;
    use crate::profile::{ButtonRole, IndicatorRole};

    const SAMPLE: &str = include_str!("../tests/fixtures/x-touch-mini.json");

    /// Every profile shipped with the app (assets/Profiles), as (file name, contents).
    fn shipped() -> Vec<(String, String)> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/Profiles");
        let mut out: Vec<_> = std::fs::read_dir(dir)
            .expect("assets/Profiles exists")
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .map(|e| {
                (
                    e.file_name().to_string_lossy().into_owned(),
                    std::fs::read_to_string(e.path()).unwrap(),
                )
            })
            .collect();
        out.sort();
        out
    }

    fn sample() -> Import {
        import(SAMPLE).expect("real preset imports")
    }

    #[test]
    fn imports_the_real_x_touch_mini_preset_without_warnings() {
        let i = sample();
        assert!(i.warnings.is_empty(), "{:?}", i.warnings);
        let p = &i.profile;
        assert_eq!(
            (
                p.name.as_str(),
                p.input.as_deref(),
                p.output.as_deref(),
                p.preset
            ),
            (
                "Behringer X-Touch Mini",
                Some("X-TOUCH MINI"),
                Some("X-TOUCH MINI"),
                true
            )
        );
        assert_eq!(p.controls.len(), 43);
        assert_eq!(p.groups.len(), 9);
    }

    #[test]
    fn keeps_the_file_order_the_editor_shows() {
        let p = sample().profile;
        let names: Vec<&str> = p.controls.iter().take(4).map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            ["Knob 1", "Knob 1 LEDs", "Knob 1 Button", "Knob 1 Press"]
        );
        let groups: Vec<&str> = p.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(
            groups,
            [
                "Knob 1", "Knob 2", "Knob 3", "Knob 4", "Knob 5", "Knob 6", "Knob 7", "Knob 8",
                "Fader"
            ]
        );
    }

    #[test]
    fn applies_the_editors_defaults_for_omitted_fields() {
        let p = sample().profile;
        let knob = p.control("01EEQ9QP0Q4MQ8E5PY7Z3CQS48").unwrap();
        assert_eq!(
            knob.address,
            MidiAddress {
                kind: MidiKind::ControlChange,
                channel: 0,
                number: 16
            }
        );
        let ControlKind::Fader(f) = &knob.kind else {
            panic!()
        };
        assert_eq!(
            f.relative,
            Some(Relative {
                up: 1,
                down: 65,
                steps: 127
            })
        );
        let button = p.control("01EEQ9QP0R4YEEZKKVXV2Z12NQ").unwrap();
        assert_eq!(
            button.address,
            MidiAddress {
                kind: MidiKind::Note,
                channel: 0,
                number: 89
            }
        );
        assert!(matches!(&button.kind, ControlKind::Button(b) if b.auto_indicator));
        let led = p.control("01EEQ9QP0Q1AV6KWW8JJAQDWDN").unwrap();
        assert_eq!(
            led.address,
            MidiAddress {
                kind: MidiKind::ControlChange,
                channel: 0,
                number: 48
            }
        );
        assert!(matches!(&led.kind, ControlKind::Indicator(i) if (i.min, i.max) == (33, 43)));
    }

    #[test]
    fn pitch_fader_uses_its_stored_channel() {
        let p = sample().profile;
        let fader = p.control("01EEQ9QP0T5VB83VKHNG1K5XKH").unwrap();
        assert_eq!(
            fader.address,
            MidiAddress {
                kind: MidiKind::PitchBend,
                channel: 8,
                number: 0
            }
        );
        let ControlKind::Fader(f) = &fader.kind else {
            panic!()
        };
        assert_eq!(f.range(MidiKind::PitchBend), (0, 16256));
        assert!(f.relative.is_none());
    }

    #[test]
    fn groups_reference_controls_by_id_including_auto_indicators() {
        let p = sample().profile;
        let g = &p.groups[0];
        assert_eq!(g.volume, ["01EEQ9QP0Q4MQ8E5PY7Z3CQS48"]);
        assert_eq!(g.volume_indicators, ["01EEQ9QP0Q1AV6KWW8JJAQDWDN"]);
        assert_eq!(g.mute, g.mute_indicators);
        assert_eq!(p.control(&g.assign[0]).unwrap().name, "Knob 1 Press");
        let fader_group = &p.groups[8];
        assert_eq!(p.control(&fader_group.mute[0]).unwrap().name, "Layer B");
        assert_eq!(
            p.control(&fader_group.assign_indicators[0]).unwrap().name,
            "Layer A"
        );
        assert_eq!(fader_group.buttons(ButtonRole::Run).len(), 0);
        assert_eq!(fader_group.indicators(IndicatorRole::Volume).len(), 0);
    }

    #[test]
    fn unused_buttons_are_the_generic_buttons() {
        let p = sample().profile;
        let names: Vec<&str> = p
            .generic_buttons()
            .into_iter()
            .map(|i| p.controls[i].name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "Media Play",
                "Media Stop",
                "Media Record",
                "Media Rewind",
                "Media Fast-forward",
                "MC",
                "Blank",
                "Loop"
            ]
        );
    }

    #[test]
    fn reports_what_it_cannot_import() {
        let json = r#"{"name":"X","controls":{"a":{"name":"Odd","type":"input-button","control":1,"command":"sysex"},
            "b":{"name":"Ok","type":"input-button","control":2}},"groups":{"g":{"name":"G","mute":["a","b","zzz"]}}}"#;
        let i = import(json).unwrap();
        assert_eq!(i.profile.controls.len(), 1);
        assert_eq!(i.profile.groups[0].mute, ["b"]);
        assert_eq!(i.warnings.len(), 3, "{:?}", i.warnings);
        assert!(import("not json").is_err());
    }

    #[test]
    fn all_twelve_shipped_profiles_import_cleanly() {
        let files = shipped();
        assert_eq!(
            files.len(),
            12,
            "{:?}",
            files.iter().map(|f| &f.0).collect::<Vec<_>>()
        );
        for (file, json) in &files {
            let i = import(json).unwrap_or_else(|e| panic!("{file}: {e}"));
            assert!(i.warnings.is_empty(), "{file}: {:?}", i.warnings);
            assert!(!i.profile.groups.is_empty(), "{file}");
        }
    }

    #[test]
    fn every_fader_in_every_shipped_profile_is_reachable() {
        for (file, json) in shipped() {
            let p = import(&json).unwrap().profile;
            let engine = Engine::new(p.clone());
            for g in &p.groups {
                for id in &g.volume {
                    let c = p.control(id).unwrap();
                    let ControlKind::Fader(f) = &c.kind else {
                        panic!("{file}: {} is not a fader", c.name)
                    };
                    // The message this control would send (an "up" tick for endless encoders).
                    let raw = f.relative.map_or(64, |r| u16::from(r.up));
                    let msg = match c.address.kind {
                        MidiKind::ControlChange => MidiMessage::ControlChange {
                            channel: c.address.channel,
                            controller: c.address.number,
                            value: raw as u8,
                        },
                        MidiKind::Note => MidiMessage::NoteOn {
                            channel: c.address.channel,
                            note: c.address.number,
                            velocity: raw as u8,
                        },
                        MidiKind::PitchBend => MidiMessage::PitchBend {
                            channel: c.address.channel,
                            value: 8000,
                        },
                        MidiKind::ChannelPressure => MidiMessage::ChannelPressure {
                            channel: c.address.channel,
                            value: raw as u8,
                        },
                    };
                    assert!(
                        !engine.describe(msg).is_empty(),
                        "{file}: fader “{}” ({:?}) maps to nothing",
                        c.name,
                        c.address
                    );
                }
            }
        }
    }

    #[test]
    fn extra_knobs_survive_a_round_trip_and_are_left_out_when_unused() {
        let sample = include_str!("../tests/fixtures/x-touch-mini.json");
        let mut p = import(sample).unwrap().profile;
        assert!(!export(&p).contains("mixercraftKnobs"));
        p.groups[0].knobs.hue = p.groups[1].volume.clone();
        let back = import(&export(&p)).unwrap();
        assert!(back.warnings.is_empty(), "{:?}", back.warnings);
        assert_eq!(back.profile.groups[0].knobs, p.groups[0].knobs);
    }

    #[test]
    fn motor_faders_and_meters_use_their_real_ranges() {
        let p = import(
            &std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/Profiles/Behringer X32 Producer.json"
            ))
            .unwrap(),
        )
        .unwrap()
        .profile;
        let motor = p
            .controls
            .iter()
            .find(|c| c.name == "Fader motor 2")
            .unwrap();
        assert_eq!(
            motor.address,
            MidiAddress {
                kind: MidiKind::PitchBend,
                channel: 1,
                number: 0
            }
        );
        assert!(
            matches!(&motor.kind, ControlKind::Indicator(i) if (i.min, i.max) == (0, 16256)),
            "pitch motors default to the 14-bit range"
        );
        let meter = p.controls.iter().find(|c| c.name == "Meter 2").unwrap();
        assert_eq!(meter.address.kind, MidiKind::ChannelPressure);
        assert!(matches!(&meter.kind, ControlKind::Indicator(i) if (i.min, i.max) == (17, 30)));
        assert_eq!(
            p.groups[0].meter_indicators.len(),
            1,
            "the `meters` list is the peak-meter indicators"
        );
    }

    #[test]
    fn export_then_import_gives_the_same_profile_for_every_shipped_file() {
        for (file, json) in shipped() {
            let first = import(&json).unwrap().profile;
            let again = import(&export(&first)).unwrap_or_else(|e| panic!("{file}: {e}"));
            assert!(again.warnings.is_empty(), "{file}: {:?}", again.warnings);
            assert_eq!(again.profile, first, "{file} changed on a round trip");
        }
    }

    #[test]
    fn export_is_valid_midi_mixer_json_with_the_expected_keys() {
        let v: Value = serde_json::from_str(&export(&sample().profile)).unwrap();
        assert_eq!(v["name"], "Behringer X-Touch Mini");
        let knob = &v["controls"]["01EEQ9QP0Q4MQ8E5PY7Z3CQS48"];
        assert_eq!(
            (
                knob["type"].as_str(),
                knob["control"].as_u64(),
                knob["delta"]["up"].as_u64()
            ),
            (Some("input-fader"), Some(16), Some(1))
        );
        assert!(v["groups"]["01EEQ9QP0QQ6BCTAEKFQR0MWZ2"]["meters"].is_array());
        assert!(v["groups"]["01EEQ9QP0QQ6BCTAEKFQR0MWZ2"]["faders"].is_array());
    }
}
