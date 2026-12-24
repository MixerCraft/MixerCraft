//! Turning sounds into the samples a sound card wants: trimming, speed, volume and mixing.

use crate::decode::Sound;
use mixercraft_core::action::SoundSettings;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// One sound being played.
pub struct Voice {
    pub key: String,
    sound: Arc<Sound>,
    /// Position and region, in source frames.
    pos: f64,
    start: f64,
    end: f64,
    /// Source frames to move on for each output frame.
    step: f64,
    gain: f32,
    looping: bool,
    done: bool,
}

impl Voice {
    /// A sound ready to play with its trim, speed and volume.
    pub fn new(key: &str, sound: Arc<Sound>, s: &SoundSettings, out_rate: u32) -> Self {
        let frames = sound.frames() as f64;
        let start = (f64::from(s.start.clamp(0.0, 1.0)) * frames).floor();
        let end = (f64::from(s.end.clamp(0.0, 1.0)) * frames)
            .ceil()
            .min(frames);
        let speed = f64::from(s.speed.clamp(0.1, 4.0));
        Self {
            key: key.to_string(),
            step: speed * f64::from(sound.rate.max(1)) / f64::from(out_rate.max(1)),
            pos: start,
            start,
            end,
            gain: s.volume.clamp(0.0, 2.0),
            looping: s.looping,
            done: end - start < 1.0,
            sound,
        }
    }

    /// How far through the chosen part it is, 0.0 to 1.0.
    pub fn progress(&self) -> f32 {
        let len = (self.end - self.start).max(1.0);
        (((self.pos - self.start) / len) as f32).clamp(0.0, 1.0)
    }

    /// Whether it has finished.
    #[cfg(test)]
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Adds the next stretch of this sound to `out` (interleaved, `out_ch` channels).
    pub fn render(&mut self, out: &mut [f32], out_ch: usize) {
        let src_ch = self.sound.channels.max(1);
        let frames = self.sound.frames();
        for frame in out.chunks_exact_mut(out_ch) {
            if self.done {
                return;
            }
            if self.pos >= self.end {
                if self.looping {
                    self.pos = self.start + (self.pos - self.end);
                    if self.pos >= self.end {
                        self.pos = self.start;
                    }
                } else {
                    self.done = true;
                    return;
                }
            }
            let i = self.pos as usize;
            let frac = (self.pos - i as f64) as f32;
            let j = (i + 1).min(frames.saturating_sub(1));
            let sample = |f: usize, c: usize| self.sound.data[f * src_ch + c.min(src_ch - 1)];
            let at = |c: usize| sample(i, c) + (sample(j, c) - sample(i, c)) * frac;
            for (c, o) in frame.iter_mut().enumerate() {
                let v = match (src_ch, out_ch) {
                    (_, 1) if src_ch >= 2 => (at(0) + at(1)) * 0.5,
                    (1, _) => at(0),
                    (_, _) if c < 2 => at(c),
                    _ => 0.0,
                };
                *o += v * self.gain;
            }
            self.pos += self.step;
        }
    }
}

/// How far each playing sound has got, by key, for the screen.
pub type Progress = Arc<Mutex<HashMap<String, f32>>>;

/// Everything playing on one output device.
#[derive(Default)]
pub struct Mixer {
    voices: Vec<Voice>,
    progress: Option<Progress>,
    /// The microphone, on the virtual cable's mixer.
    pub live: Option<crate::live::SharedFeed>,
}

impl Mixer {
    /// A mixer that reports playback positions.
    pub fn with_progress(progress: Progress) -> Self {
        Self {
            voices: Vec::new(),
            progress: Some(progress),
            live: None,
        }
    }

    /// Start playing a voice.
    pub fn add(&mut self, voice: Voice) {
        self.voices.push(voice);
    }

    /// Stop the voices started by `key`.
    pub fn stop(&mut self, key: &str) -> bool {
        let before = self.voices.len();
        self.voices.retain(|v| v.key != key);
        if let Some(p) = &self.progress {
            let _ = p.lock().map(|mut m| m.remove(key));
        }
        self.voices.len() != before
    }

    /// Silence everything.
    pub fn stop_all(&mut self) {
        self.voices.clear();
        if let Some(p) = &self.progress {
            let _ = p.lock().map(|mut m| m.clear());
        }
    }

    /// Whether `key` has a voice.
    pub fn is_playing(&self, key: &str) -> bool {
        self.voices.iter().any(|v| v.key == key)
    }

    /// Whether nothing is playing.
    pub fn is_empty(&self) -> bool {
        self.voices.is_empty()
    }

    /// Fills `out` with the mix of every voice (silence if none).
    pub fn render(&mut self, out: &mut [f32], out_ch: usize) {
        out.fill(0.0);
        if let Some(feed) = &self.live
            && let Ok(mut f) = feed.lock()
        {
            f.mix_into(out, out_ch);
        }
        for v in &mut self.voices {
            v.render(out, out_ch);
        }
        for s in out.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
        if let Some(p) = &self.progress
            && let Ok(mut m) = p.lock()
        {
            for v in &self.voices {
                if v.done {
                    m.remove(&v.key);
                } else {
                    m.insert(v.key.clone(), v.progress());
                }
            }
        }
        self.voices.retain(|v| !v.done);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(frames: usize) -> Arc<Sound> {
        Arc::new(Sound {
            rate: 100,
            channels: 1,
            data: (0..frames).map(|i| i as f32 / frames as f32).collect(),
        })
    }

    #[test]
    fn plays_to_the_end_then_is_done() {
        let mut m = Mixer::default();
        m.add(Voice::new("a", ramp(10), &SoundSettings::default(), 100));
        let mut out = vec![0.0; 6 * 2];
        m.render(&mut out, 2);
        assert!(m.is_playing("a"));
        assert!(
            (out[2] - 0.1).abs() < 1e-5 && (out[3] - 0.1).abs() < 1e-5,
            "mono fills both channels"
        );
        m.render(&mut out, 2);
        assert!(m.is_empty(), "finished voices are dropped");
    }

    #[test]
    fn trim_speed_and_volume_apply() {
        let s = SoundSettings {
            start: 0.5,
            end: 1.0,
            speed: 2.0,
            volume: 0.5,
            ..Default::default()
        };
        let mut v = Voice::new("a", ramp(100), &s, 100);
        let mut out = vec![0.0; 2];
        v.render(&mut out, 1);
        // Starts half way (0.5), at half volume, and moves two source frames per output frame.
        assert!((out[0] - 0.25).abs() < 1e-5);
        assert!((out[1] - 0.26).abs() < 1e-5, "{out:?}");
        let mut all = vec![0.0; 100];
        let mut v = Voice::new("b", ramp(100), &s, 100);
        v.render(&mut all, 1);
        assert!(
            v.is_done(),
            "25 output frames cover the half at double speed"
        );
    }

    #[test]
    fn sample_rate_conversion_keeps_the_duration() {
        // 100 Hz source on a 200 Hz output takes twice as many frames.
        let mut v = Voice::new("a", ramp(100), &SoundSettings::default(), 200);
        let mut out = vec![0.0; 400];
        v.render(&mut out, 1);
        assert!(v.is_done());
        assert!(out[198] > 0.0 && out[205] == 0.0);
    }

    #[test]
    fn looping_keeps_going_until_stopped() {
        let s = SoundSettings {
            looping: true,
            ..Default::default()
        };
        let mut m = Mixer::default();
        m.add(Voice::new("a", ramp(10), &s, 100));
        let mut out = vec![0.0; 100];
        m.render(&mut out, 1);
        assert!(m.is_playing("a"));
        assert!(m.stop("a"));
        assert!(m.is_empty());
    }

    #[test]
    fn progress_is_reported_and_output_is_clamped() {
        let progress: Progress = Default::default();
        let mut m = Mixer::with_progress(progress.clone());
        let loud = SoundSettings {
            volume: 2.0,
            looping: true,
            ..Default::default()
        };
        let s = Arc::new(Sound {
            rate: 100,
            channels: 1,
            data: vec![0.9; 100],
        });
        m.add(Voice::new("a", s.clone(), &loud, 100));
        m.add(Voice::new("b", s, &loud, 100));
        let mut out = vec![0.0; 10];
        m.render(&mut out, 1);
        assert!(out.iter().all(|v| *v <= 1.0));
        let p = progress.lock().unwrap();
        assert!(p["a"] > 0.0 && p["a"] < 1.0);
    }

    #[test]
    fn stereo_down_to_mono_averages() {
        let s = Arc::new(Sound {
            rate: 100,
            channels: 2,
            data: vec![0.2, 0.6, 0.2, 0.6],
        });
        let mut v = Voice::new("a", s, &SoundSettings::default(), 100);
        let mut out = vec![0.0; 1];
        v.render(&mut out, 1);
        assert!((out[0] - 0.4).abs() < 1e-5);
    }
}
