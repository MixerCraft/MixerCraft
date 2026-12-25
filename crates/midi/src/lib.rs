//! Live MIDI I/O. (`craft-midi` in craft-libs only reads and writes `.mid` files, so device
//! access comes from `midir`.)

use midir::{
    MidiInput as MidirIn, MidiInputConnection, MidiOutput as MidirOut, MidiOutputConnection,
};
use mixercraft_core::MidiMessage;
use std::sync::mpsc::{self, Receiver};

/// The name MixerCraft gives Windows when opening MIDI ports.
const CLIENT: &str = "MixerCraft";

/// Why a MIDI operation failed.
#[derive(Debug, thiserror::Error)]
pub enum MidiError {
    #[error("That MIDI port isn't there (details: {0})")]
    PortNotFound(String),
    #[error("MIDI reported a problem (details: {0})")]
    Backend(String),
}

/// Wrap an error from the MIDI library.
fn backend(e: impl std::fmt::Display) -> MidiError {
    MidiError::Backend(e.to_string())
}

/// Names of the MIDI inputs.
pub fn input_ports() -> Result<Vec<String>, MidiError> {
    let m = MidirIn::new(CLIENT).map_err(backend)?;
    Ok(m.ports()
        .iter()
        .filter_map(|p| m.port_name(p).ok())
        .collect())
}

/// Names of the MIDI outputs.
pub fn output_ports() -> Result<Vec<String>, MidiError> {
    let m = MidirOut::new(CLIENT).map_err(backend)?;
    Ok(m.ports()
        .iter()
        .filter_map(|p| m.port_name(p).ok())
        .collect())
}

/// An open input port. Messages arrive on [`MidiInputStream::messages`]; dropping closes the port.
pub struct MidiInputStream {
    _conn: MidiInputConnection<()>,
    pub messages: Receiver<MidiMessage>,
}

impl MidiInputStream {
    /// Open an input by name.
    pub fn open(port_name: &str) -> Result<Self, MidiError> {
        Self::open_with_wake(port_name, || {})
    }

    /// Like `open`, and calls `wake` after each message arrives (so a program that sleeps between
    /// frames can wake up for it).
    pub fn open_with_wake(
        port_name: &str,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self, MidiError> {
        let m = MidirIn::new(CLIENT).map_err(backend)?;
        let port = m
            .ports()
            .into_iter()
            .find(|p| m.port_name(p).is_ok_and(|n| n == port_name))
            .ok_or_else(|| MidiError::PortNotFound(port_name.into()))?;
        let (tx, messages) = mpsc::channel();
        let conn = m
            .connect(
                &port,
                "MixerCraft In",
                move |_stamp, bytes, _| {
                    if let Some(msg) = MidiMessage::parse(bytes) {
                        let _ = tx.send(msg);
                        wake();
                    }
                },
                (),
            )
            .map_err(backend)?;
        Ok(Self {
            _conn: conn,
            messages,
        })
    }
}

/// An open output port, for LEDs and motorised faders.
pub struct MidiOutputPort {
    conn: MidiOutputConnection,
}

impl MidiOutputPort {
    /// Open an output by name.
    pub fn open(port_name: &str) -> Result<Self, MidiError> {
        let m = MidirOut::new(CLIENT).map_err(backend)?;
        let port = m
            .ports()
            .into_iter()
            .find(|p| m.port_name(p).is_ok_and(|n| n == port_name))
            .ok_or_else(|| MidiError::PortNotFound(port_name.into()))?;
        Ok(Self {
            conn: m.connect(&port, "MixerCraft Out").map_err(backend)?,
        })
    }

    /// Send one message.
    pub fn send(&mut self, msg: MidiMessage) -> Result<(), MidiError> {
        self.conn.send(&msg.to_bytes()).map_err(backend)
    }

    /// Send raw bytes (a SysEx message, for instance).
    pub fn send_bytes(&mut self, bytes: &[u8]) -> Result<(), MidiError> {
        self.conn.send(bytes).map_err(backend)
    }
}
