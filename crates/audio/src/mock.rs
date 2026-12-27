//! A stand-in audio system with a few pretend apps and devices, for tests and other platforms.

use crate::{AudioBackend, AudioError, DeviceInfo, Flow, Peaks, Result, SessionInfo};

/// A fake mixer with a few apps and devices. Peaks wobble a little on each `sessions()` call.
pub struct MockBackend {
    sessions: Vec<SessionInfo>,
    devices: Vec<DeviceInfo>,
    tick: u32,
}

impl Default for MockBackend {
    fn default() -> Self {
        let s = |id: &str, name: &str, pid, volume| SessionInfo {
            id: id.into(),
            name: name.into(),
            pid,
            exe_path: None,
            volume,
            muted: false,
            peak: 0.0,
            peaks: Peaks::default(),
        };
        let d = |id: &str, name: &str, flow, is_default| DeviceInfo {
            id: id.into(),
            name: name.into(),
            flow,
            is_default,
            volume: 0.8,
            muted: false,
        };
        Self {
            sessions: vec![
                s("spotify.exe", "Spotify", 100, 0.6),
                s("discord.exe", "Discord", 101, 1.0),
                s("chrome.exe", "Google Chrome", 102, 0.4),
            ],
            devices: vec![
                d("speakers", "Speakers", Flow::Output, true),
                d("headset", "Headset", Flow::Output, false),
                d("mic", "Microphone", Flow::Input, true),
            ],
            tick: 0,
        }
    }
}

impl MockBackend {
    /// The usual pretend system with one app not running.
    pub fn without(app: &str) -> Self {
        let mut mock = Self::default();
        mock.sessions.retain(|s| s.id != app);
        mock
    }
}

impl AudioBackend for MockBackend {
    fn sessions(&mut self) -> Result<Vec<SessionInfo>> {
        self.tick = self.tick.wrapping_add(1);
        let t = self.tick as f32;
        for (i, s) in self.sessions.iter_mut().enumerate() {
            let wobble = |phase: f32| {
                if s.muted {
                    0.0
                } else {
                    (((t * 0.2) + i as f32 * 2.0 + phase).sin() * 0.5 + 0.5) * s.volume
                }
            };
            s.peaks = Peaks::stereo(wobble(0.0), wobble(0.7));
            s.peak = s.peaks.loudest();
        }
        Ok(self.sessions.clone())
    }

    fn devices(&mut self) -> Result<Vec<DeviceInfo>> {
        Ok(self.devices.clone())
    }

    fn device_peaks(&mut self) -> Result<crate::DevicePeaks> {
        let t = self.tick as f32;
        Ok(self
            .devices
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let w = |phase: f32| {
                    if d.muted {
                        0.0
                    } else {
                        (((t * 0.15) + i as f32 * 1.3 + phase).sin() * 0.5 + 0.5) * d.volume
                    }
                };
                (d.id.clone(), Peaks::stereo(w(0.0), w(0.5)))
            })
            .collect())
    }

    fn set_session_volume(&mut self, id: &str, volume: f32) -> Result<()> {
        let s = self
            .sessions
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or_else(|| AudioError::NotFound(id.into()))?;
        s.volume = volume.clamp(0.0, 1.0);
        Ok(())
    }

    fn set_session_mute(&mut self, id: &str, muted: bool) -> Result<()> {
        self.sessions
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or_else(|| AudioError::NotFound(id.into()))?
            .muted = muted;
        Ok(())
    }

    fn set_device_volume(&mut self, id: &str, volume: f32) -> Result<()> {
        self.devices
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or_else(|| AudioError::NotFound(id.into()))?
            .volume = volume.clamp(0.0, 1.0);
        Ok(())
    }

    fn set_device_mute(&mut self, id: &str, muted: bool) -> Result<()> {
        self.devices
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or_else(|| AudioError::NotFound(id.into()))?
            .muted = muted;
        Ok(())
    }

    fn foreground_app(&mut self) -> Result<Option<String>> {
        Ok(Some("chrome.exe".into()))
    }

    fn set_default_device(&mut self, id: &str) -> Result<()> {
        let flow = self
            .devices
            .iter()
            .find(|d| d.id == id)
            .ok_or_else(|| AudioError::NotFound(id.into()))?
            .flow;
        for d in self.devices.iter_mut().filter(|d| d.flow == flow) {
            d.is_default = d.id == id;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_is_clamped_and_unknown_ids_error() {
        let mut b = MockBackend::default();
        b.set_session_volume("spotify.exe", 7.0).unwrap();
        assert_eq!(b.sessions().unwrap()[0].volume, 1.0);
        assert!(matches!(
            b.set_session_volume("nope.exe", 0.5),
            Err(AudioError::NotFound(_))
        ));
    }

    #[test]
    fn default_device_is_per_flow() {
        let mut b = MockBackend::default();
        b.set_default_device("headset").unwrap();
        let devs = b.devices().unwrap();
        assert!(devs.iter().find(|d| d.id == "headset").unwrap().is_default);
        assert!(!devs.iter().find(|d| d.id == "speakers").unwrap().is_default);
        assert!(
            devs.iter().find(|d| d.id == "mic").unwrap().is_default,
            "input default untouched"
        );
    }
}
