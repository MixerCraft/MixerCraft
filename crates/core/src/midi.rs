//! Raw MIDI bytes <-> a small typed message, plus the address a profile binds a control to.

use serde::{Deserialize, Serialize};

/// A channel-voice message MixerCraft cares about. Everything else parses to `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiMessage {
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    ControlChange {
        channel: u8,
        controller: u8,
        value: u8,
    },
    /// 14-bit value, 0..=16383, centre 8192.
    PitchBend {
        channel: u8,
        value: u16,
    },
    /// Channel aftertouch: mixers use it for level meters.
    ChannelPressure {
        channel: u8,
        value: u8,
    },
}

impl MidiMessage {
    /// Parse one complete message. Channels are 0-based here (the wire's channel nibble).
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let (&status, data) = bytes.split_first()?;
        let channel = status & 0x0F;
        let d = |i: usize| data.get(i).copied().filter(|b| *b < 0x80);
        match status & 0xF0 {
            0x80 => Some(Self::NoteOff {
                channel,
                note: d(0)?,
                velocity: d(1)?,
            }),
            // Note-on with velocity 0 is a note-off by convention.
            0x90 => {
                let (note, velocity) = (d(0)?, d(1)?);
                Some(if velocity == 0 {
                    Self::NoteOff {
                        channel,
                        note,
                        velocity,
                    }
                } else {
                    Self::NoteOn {
                        channel,
                        note,
                        velocity,
                    }
                })
            }
            0xB0 => Some(Self::ControlChange {
                channel,
                controller: d(0)?,
                value: d(1)?,
            }),
            0xD0 => Some(Self::ChannelPressure {
                channel,
                value: d(0)?,
            }),
            0xE0 => Some(Self::PitchBend {
                channel,
                value: u16::from(d(0)?) | (u16::from(d(1)?) << 7),
            }),
            _ => None,
        }
    }

    /// Encode for sending back to a device (LEDs, motor faders).
    pub fn to_bytes(self) -> Vec<u8> {
        match self {
            Self::NoteOn {
                channel,
                note,
                velocity,
            } => vec![0x90 | (channel & 0x0F), note & 0x7F, velocity & 0x7F],
            Self::NoteOff {
                channel,
                note,
                velocity,
            } => vec![0x80 | (channel & 0x0F), note & 0x7F, velocity & 0x7F],
            Self::ControlChange {
                channel,
                controller,
                value,
            } => vec![0xB0 | (channel & 0x0F), controller & 0x7F, value & 0x7F],
            Self::ChannelPressure { channel, value } => vec![0xD0 | (channel & 0x0F), value & 0x7F],
            Self::PitchBend { channel, value } => vec![
                0xE0 | (channel & 0x0F),
                (value & 0x7F) as u8,
                ((value >> 7) & 0x7F) as u8,
            ],
        }
    }

    /// The address a profile control would use to match this message.
    pub fn address(self) -> MidiAddress {
        match self {
            Self::NoteOn { channel, note, .. } | Self::NoteOff { channel, note, .. } => {
                MidiAddress {
                    kind: MidiKind::Note,
                    channel,
                    number: note,
                }
            }
            Self::ControlChange {
                channel,
                controller,
                ..
            } => MidiAddress {
                kind: MidiKind::ControlChange,
                channel,
                number: controller,
            },
            Self::ChannelPressure { channel, .. } => MidiAddress {
                kind: MidiKind::ChannelPressure,
                channel,
                number: 0,
            },
            Self::PitchBend { channel, .. } => MidiAddress {
                kind: MidiKind::PitchBend,
                channel,
                number: 0,
            },
        }
    }

    /// The message's value: velocity, CC value, or the 14-bit pitch-bend value.
    pub fn raw(self) -> u16 {
        match self {
            Self::NoteOn { velocity, .. } | Self::NoteOff { velocity, .. } => u16::from(velocity),
            Self::ControlChange { value, .. } => u16::from(value),
            Self::ChannelPressure { value, .. } => u16::from(value),
            Self::PitchBend { value, .. } => value,
        }
    }

    /// A button press: anything but a note-off, with a non-zero value.
    pub fn is_press(self) -> bool {
        !matches!(self, Self::NoteOff { .. }) && self.raw() > 0
    }
}

/// The types of MIDI message that can be mapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MidiKind {
    Note,
    ControlChange,
    PitchBend,
    ChannelPressure,
}

impl MidiKind {
    /// The largest value a control of this kind sends (pitch bend is 14-bit).
    pub fn max_raw(self) -> u16 {
        if self == Self::PitchBend { 16383 } else { 127 }
    }
}

/// Where a control lives on the wire. `number` is the note or controller number (unused for
/// pitch bend, which is one per channel). `channel` is 0-based, as on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MidiAddress {
    pub kind: MidiKind,
    pub channel: u8,
    pub number: u8,
}

/// Build the message that sets `address` to `value`: a CC value or note velocity (0..=127), a 14-bit
/// pitch-bend value (0..=16383), or a channel-aftertouch value. Out-of-range values are clamped.
pub fn encode(address: MidiAddress, value: u16) -> MidiMessage {
    let v7 = value.min(127) as u8;
    match address.kind {
        MidiKind::ControlChange => MidiMessage::ControlChange {
            channel: address.channel,
            controller: address.number,
            value: v7,
        },
        MidiKind::Note => MidiMessage::NoteOn {
            channel: address.channel,
            note: address.number,
            velocity: v7,
        },
        MidiKind::PitchBend => MidiMessage::PitchBend {
            channel: address.channel,
            value: value.min(16383),
        },
        MidiKind::ChannelPressure => MidiMessage::ChannelPressure {
            channel: address.channel,
            value: v7,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cc_and_roundtrips() {
        let m = MidiMessage::parse(&[0xB2, 7, 100]).unwrap();
        assert_eq!(
            m,
            MidiMessage::ControlChange {
                channel: 2,
                controller: 7,
                value: 100
            }
        );
        assert_eq!(m.to_bytes(), vec![0xB2, 7, 100]);
        assert_eq!(
            m.address(),
            MidiAddress {
                kind: MidiKind::ControlChange,
                channel: 2,
                number: 7
            }
        );
        assert_eq!(m.raw(), 100);
    }

    #[test]
    fn note_on_velocity_zero_is_note_off() {
        let m = MidiMessage::parse(&[0x90, 60, 0]).unwrap();
        assert!(matches!(m, MidiMessage::NoteOff { .. }));
        assert!(!m.is_press());
    }

    #[test]
    fn pitch_bend_is_14_bit() {
        let m = MidiMessage::parse(&[0xE0, 0x7F, 0x7F]).unwrap();
        assert_eq!(
            m,
            MidiMessage::PitchBend {
                channel: 0,
                value: 16383
            }
        );
        assert_eq!(m.to_bytes(), vec![0xE0, 0x7F, 0x7F]);
        assert_eq!(MidiMessage::parse(&[0xE8, 0, 0x7F]).unwrap().raw(), 16256);
    }

    #[test]
    fn channel_pressure_and_encode_clamping() {
        let m = MidiMessage::parse(&[0xD0, 0x1E]).unwrap();
        assert_eq!(
            m,
            MidiMessage::ChannelPressure {
                channel: 0,
                value: 30
            }
        );
        assert_eq!(m.to_bytes(), vec![0xD0, 30]);
        assert_eq!(m.address().kind, MidiKind::ChannelPressure);
        let pitch = MidiAddress {
            kind: MidiKind::PitchBend,
            channel: 2,
            number: 0,
        };
        assert_eq!(
            encode(pitch, 16256),
            MidiMessage::PitchBend {
                channel: 2,
                value: 16256
            }
        );
        assert_eq!(
            encode(pitch, 60000),
            MidiMessage::PitchBend {
                channel: 2,
                value: 16383
            }
        );
        let cc = MidiAddress {
            kind: MidiKind::ControlChange,
            channel: 0,
            number: 7,
        };
        assert_eq!(
            encode(cc, 500),
            MidiMessage::ControlChange {
                channel: 0,
                controller: 7,
                value: 127
            }
        );
    }

    #[test]
    fn rejects_garbage() {
        assert!(MidiMessage::parse(&[]).is_none());
        assert!(MidiMessage::parse(&[0xB0, 200, 1]).is_none());
        assert!(MidiMessage::parse(&[0xF8]).is_none());
    }
}
