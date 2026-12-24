//! Profile helpers for the UI (the store itself lives in `mixercraft-core::store`).

use mixercraft_core::midi::{MidiAddress, MidiKind};
use mixercraft_core::{Control, ControlKind, Fader, Profile};

/// An empty profile for the "+" button.
pub fn blank() -> Profile {
    let mut p = Profile::default();
    p.id = Profile::id_from_name(&p.name);
    p
}

/// A new control of the given kind, with a typical MIDI message.
pub fn new_control(kind: &str) -> Control {
    let (name, kind, midi) = match kind {
        "fader" => (
            "New fader",
            ControlKind::Fader(Fader::default()),
            MidiKind::ControlChange,
        ),
        "button" => (
            "New button",
            ControlKind::Button(Default::default()),
            MidiKind::Note,
        ),
        _ => (
            "New indicator",
            ControlKind::Indicator(Default::default()),
            MidiKind::ControlChange,
        ),
    };
    Control {
        id: mixercraft_core::profile::new_id(),
        name: name.into(),
        address: MidiAddress {
            kind: midi,
            channel: 0,
            number: 1,
        },
        kind,
    }
}
