//! Audio control behind a trait, so the rest of MixerCraft never touches the OS directly.
//!
//! * [`MockBackend`]: in-memory, for tests and for developing the UI on any platform.
//! * [`wasapi::Wasapi`] (Windows only): the real thing.
//!
//! COM objects are bound to the thread that created them, so backends are deliberately **not**
//! `Send`. Use [`ThreadedBackend`] to run one on a dedicated audio thread.

mod mock;
mod threaded;
#[cfg(windows)]
pub mod wasapi;

pub use mock::MockBackend;
pub use threaded::ThreadedBackend;

/// Why an audio operation failed.
#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("That app or device is no longer there (details: {0})")]
    NotFound(String),
    #[error("Windows audio can't do that here (details: {0})")]
    Unsupported(&'static str),
    #[error("Windows audio reported a problem (details: {0})")]
    Os(String),
}

/// The result of an audio operation.
pub type Result<T> = std::result::Result<T, AudioError>;

/// One application's audio, merged across every playback device it plays on. `id` is the executable
/// name (lower-cased), which is stable across restarts, unlike a process id.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionInfo {
    pub id: String,
    pub name: String,
    pub pid: u32,
    /// Full path of the executable, for its icon.
    pub exe_path: Option<String>,
    pub volume: f32,
    pub muted: bool,
    /// Current peak, 0.0..=1.0 (the louder channel).
    pub peak: f32,
    /// The same, as the level meters show it.
    pub peaks: Peaks,
}

/// Playback or recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Output,
    Input,
}

/// A sound device.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub flow: Flow,
    pub is_default: bool,
    pub volume: f32,
    pub muted: bool,
}

/// Current peaks, 0.0..=1.0, for drawing level meters.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Peaks {
    /// Left and right. A mono source has its one level in both.
    pub sides: [f32; 2],
    /// There is only one channel, so one bar says it all.
    pub mono: bool,
}

impl Peaks {
    pub fn mono(level: f32) -> Self {
        Self {
            sides: [level; 2],
            mono: true,
        }
    }

    pub fn stereo(left: f32, right: f32) -> Self {
        Self {
            sides: [left, right],
            mono: false,
        }
    }

    /// The louder of the two sides.
    pub fn loudest(self) -> f32 {
        self.sides[0].max(self.sides[1])
    }

    /// Two sources heard as one: the louder of each side. Mono only if both are.
    pub fn with(self, other: Self) -> Self {
        Self {
            sides: [
                self.sides[0].max(other.sides[0]),
                self.sides[1].max(other.sides[1]),
            ],
            mono: self.mono && other.mono,
        }
    }
}

/// What is going through each device right now.
pub type DevicePeaks = Vec<(String, Peaks)>;

/// What the app needs from an audio system.
pub trait AudioBackend {
    /// Every app that has sound, merged across playback devices.
    fn sessions(&mut self) -> Result<Vec<SessionInfo>>;
    /// Every playback and recording device.
    fn devices(&mut self) -> Result<Vec<DeviceInfo>>;
    /// Level meters of every playback and recording device, keyed by device id. Cheap enough to
    /// call many times a second. Backends without meters report none.
    fn device_peaks(&mut self) -> Result<DevicePeaks> {
        Ok(Vec::new())
    }
    /// Keep these recording devices (microphones) awake so their level meters work. Windows only
    /// measures a microphone while something is recording from it, so without this the meter
    /// reads nothing unless another program (Discord, a game) happens to have the mic open. Devices
    /// not in the list are released. Backends without meters do nothing.
    fn watch_inputs(&mut self, _ids: &[String]) -> Result<()> {
        Ok(())
    }
    /// Applies to every session of the app with this id.
    fn set_session_volume(&mut self, id: &str, volume: f32) -> Result<()>;
    /// Mute or unmute an app.
    fn set_session_mute(&mut self, id: &str, muted: bool) -> Result<()>;
    /// Set a device's volume (0 to 1).
    fn set_device_volume(&mut self, id: &str, volume: f32) -> Result<()>;
    /// Mute or unmute a device.
    fn set_device_mute(&mut self, id: &str, muted: bool) -> Result<()>;
    /// Make a device the default for all roles. Uses an undocumented Windows interface, so
    /// backends may report [`AudioError::Unsupported`].
    fn set_default_device(&mut self, id: &str) -> Result<()>;
    /// The id (executable name) of the application that has the focused window, if it is not us.
    fn foreground_app(&mut self) -> Result<Option<String>>;
}
