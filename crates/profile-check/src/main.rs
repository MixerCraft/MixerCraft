//! `profile-check <profiles dir> [--img <images dir>]`
//!
//! Deep checks for every `.json` profile in a folder, using the same importer and engine as the app:
//! if this passes, the profile loads and behaves in MixerCraft. Exit code 1 if any profile has an error.
//!
//! Errors (must fix): cannot be imported, import warnings, the name does not match the file name, no groups,
//! a volume fader that no message can reach, or an export/import round trip that changes the profile.
//! Warnings (should fix): no input/output port name, not marked as a preset, two controls on the same MIDI
//! address, no image, an unusually large image.

use mixercraft_core::midi::MidiKind;
use mixercraft_core::{ControlKind, Engine, MidiMessage, mmprofile};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Problems found in one profile.
#[derive(Default)]
struct Report {
    errors: Vec<String>,
    warnings: Vec<String>,
}

/// Picture types accepted beside a profile.
const IMAGE_EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
/// Pictures larger than this get a warning.
const BIG_IMAGE: u64 = 2 * 1024 * 1024;

/// The picture belonging to a profile.
fn find_image(dir: &Path, stem: &str) -> Option<PathBuf> {
    IMAGE_EXTENSIONS
        .iter()
        .map(|e| dir.join(format!("{stem}.{e}")))
        .find(|p| p.is_file())
}

/// A message that a control would send, to prove the engine reacts to it.
fn probe_message(c: &mixercraft_core::Control, up: u16) -> MidiMessage {
    let a = c.address;
    match a.kind {
        MidiKind::ControlChange => MidiMessage::ControlChange {
            channel: a.channel,
            controller: a.number,
            value: up as u8,
        },
        MidiKind::Note => MidiMessage::NoteOn {
            channel: a.channel,
            note: a.number,
            velocity: up as u8,
        },
        MidiKind::PitchBend => MidiMessage::PitchBend {
            channel: a.channel,
            value: 8000,
        },
        MidiKind::ChannelPressure => MidiMessage::ChannelPressure {
            channel: a.channel,
            value: up as u8,
        },
    }
}

/// Check one profile file.
fn check_file(path: &Path, img_dir: Option<&Path>) -> Report {
    let mut r = Report::default();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            r.errors.push(format!("cannot read the file: {e}"));
            return r;
        }
    };
    let import = match mmprofile::import(&text) {
        Ok(i) => i,
        Err(e) => {
            r.errors.push(e.to_string());
            return r;
        }
    };
    for w in &import.warnings {
        r.errors.push(format!("import warning: {w}"));
    }
    let p = import.profile;
    if p.name != stem {
        r.errors.push(format!(
            "the profile is named “{}” but the file is “{stem}.json”; they must match",
            p.name
        ));
    }
    if p.groups.is_empty() {
        r.errors.push("the profile has no groups".into());
    }
    if !p.preset {
        r.warnings
            .push("`preset` is false; library profiles should be presets".into());
    }
    if p.input.as_deref().is_none_or(str::is_empty) {
        r.warnings.push(
            "no `input` port name, so MixerCraft cannot connect to the device automatically".into(),
        );
    }
    if p.output.as_deref().is_none_or(str::is_empty) {
        r.warnings.push(
            "no `output` port name, so LEDs and motor faders cannot be driven automatically".into(),
        );
    }

    // Every volume fader must be reachable by a message the device can send.
    let engine = Engine::new(p.clone());
    for g in &p.groups {
        for id in &g.volume {
            let Some(c) = p.control(id) else { continue };
            let up = if let ControlKind::Fader(f) = &c.kind {
                f.relative.map_or(64, |r| u16::from(r.up))
            } else {
                64
            };
            if engine.describe(probe_message(c, up)).is_empty() {
                r.errors.push(format!(
                    "group “{}”: the fader “{}” maps to nothing",
                    g.name, c.name
                ));
            }
        }
    }

    // Two controls on the same address are ambiguous (unless they are an input and its own LED).
    let mut by_address: HashMap<_, Vec<&str>> = HashMap::new();
    for c in &p.controls {
        let input = !matches!(c.kind, ControlKind::Indicator(_));
        if input {
            by_address.entry(c.address).or_default().push(&c.name);
        }
    }
    for (addr, names) in by_address.iter().filter(|(_, n)| n.len() > 1) {
        r.warnings.push(format!(
            "controls share a MIDI address ({:?} ch {} #{}): {}",
            addr.kind,
            addr.channel + 1,
            addr.number,
            names.join(", ")
        ));
    }

    // Export then import must give the same profile back.
    match mmprofile::import(&mmprofile::export(&p)) {
        Ok(again) if again.profile == p => {}
        Ok(_) => r
            .errors
            .push("export then import changes the profile".into()),
        Err(e) => r.errors.push(format!(
            "the exported profile cannot be imported again: {e}"
        )),
    }

    if let Some(dir) = img_dir {
        match find_image(dir, &stem) {
            None => r.warnings.push(format!("no image: add img/{stem}.png")),
            Some(img) => {
                if std::fs::metadata(&img).is_ok_and(|m| m.len() > BIG_IMAGE) {
                    r.warnings.push(format!(
                        "{} is larger than 2 MB",
                        img.file_name().unwrap_or_default().to_string_lossy()
                    ));
                }
            }
        }
    }
    r
}

/// Check every profile in a folder.
fn main() {
    let mut args = std::env::args().skip(1);
    let mut dir: Option<PathBuf> = None;
    let mut img: Option<PathBuf> = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--img" => img = args.next().map(PathBuf::from),
            "-h" | "--help" => {
                println!("usage: profile-check <profiles dir> [--img <images dir>]");
                return;
            }
            _ => dir = Some(PathBuf::from(a)),
        }
    }
    let Some(dir) = dir else {
        eprintln!("usage: profile-check <profiles dir> [--img <images dir>]");
        std::process::exit(2);
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    if files.is_empty() {
        eprintln!("no .json profiles found in {}", dir.display());
        std::process::exit(2);
    }

    let (mut bad, mut warned) = (0, 0);
    for f in &files {
        let name = f.file_name().unwrap_or_default().to_string_lossy();
        let r = check_file(f, img.as_deref());
        let status = if !r.errors.is_empty() {
            "FAIL"
        } else if !r.warnings.is_empty() {
            "warn"
        } else {
            "ok  "
        };
        println!("{status}  {name}");
        for e in &r.errors {
            println!("        error:   {e}");
        }
        for w in &r.warnings {
            println!("        warning: {w}");
        }
        bad += usize::from(!r.errors.is_empty());
        warned += usize::from(r.errors.is_empty() && !r.warnings.is_empty());
    }
    println!(
        "\n{} profiles: {} failed, {} with warnings, {} clean",
        files.len(),
        bad,
        warned,
        files.len() - bad - warned
    );
    if bad > 0 {
        std::process::exit(1);
    }
}
