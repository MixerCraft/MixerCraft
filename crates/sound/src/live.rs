//! Audio arriving live (a microphone or an app), made ready for an output: converted to stereo at
//! the output's rate, and padded with silence where a source sends nothing while it is quiet.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Turns interleaved samples of any channel count and rate into stereo frames at another rate.
pub struct Resampler {
    /// Input frames to move on for each output frame.
    step: f64,
    /// Position of the next output frame, measured from `prev`.
    pos: f64,
    prev: Option<[f32; 2]>,
}

impl Resampler {
    /// Convert from one sample rate to another.
    pub fn new(from_rate: u32, to_rate: u32) -> Self {
        Self {
            step: f64::from(from_rate.max(1)) / f64::from(to_rate.max(1)),
            pos: 0.0,
            prev: None,
        }
    }

    /// Convert more samples and add them to `out`.
    pub fn push(&mut self, input: &[f32], channels: u16, out: &mut VecDeque<[f32; 2]>) {
        let ch = usize::from(channels.max(1));
        for f in input.chunks_exact(ch) {
            let next = [f[0], f[if ch > 1 { 1 } else { 0 }]];
            let Some(prev) = self.prev else {
                self.prev = Some(next);
                continue;
            };
            while self.pos < 1.0 {
                let t = self.pos as f32;
                out.push_back([
                    prev[0] + (next[0] - prev[0]) * t,
                    prev[1] + (next[1] - prev[1]) * t,
                ]);
                self.pos += self.step;
            }
            self.pos -= 1.0;
            self.prev = Some(next);
        }
    }
}

/// The microphone on its way to the virtual cable. Shared between the capture and playback streams.
pub struct LiveFeed {
    frames: VecDeque<[f32; 2]>,
    /// Frames kept at most: anything older is dropped, so the delay can't creep up.
    cap: usize,
    pub gain: f32,
}

/// A live feed shared between the capture and playback threads.
pub type SharedFeed = Arc<Mutex<LiveFeed>>;

impl LiveFeed {
    /// An empty feed.
    pub fn new(out_rate: u32, gain: f32) -> Self {
        Self {
            frames: VecDeque::new(),
            cap: (out_rate / 10) as usize,
            gain,
        }
    }

    /// Add captured samples.
    pub fn push(&mut self, resampler: &mut Resampler, input: &[f32], channels: u16) {
        resampler.push(input, channels, &mut self.frames);
        while self.frames.len() > self.cap {
            self.frames.pop_front();
        }
    }

    /// Adds as much as there is to `out` (interleaved, `out_ch` channels).
    pub fn mix_into(&mut self, out: &mut [f32], out_ch: usize) {
        for frame in out.chunks_exact_mut(out_ch.max(1)) {
            let Some([l, r]) = self.frames.pop_front() else {
                return;
            };
            if frame.len() == 1 {
                frame[0] += (l + r) * 0.5 * self.gain;
            } else {
                frame[0] += l * self.gain;
                frame[1] += r * self.gain;
            }
        }
    }
}

/// Counts what has arrived against the clock. Windows sends nothing while a speaker or app is
/// silent; without filling those gaps a recording would squeeze the pauses out.
pub struct Timeline {
    rate: u32,
    frames: u64,
}

impl Timeline {
    /// A timeline that has seen nothing yet.
    pub fn new(rate: u32) -> Self {
        Self { rate, frames: 0 }
    }

    /// `elapsed` seconds in, `arriving` frames have just come. Returns the silent frames that
    /// belong before them.
    pub fn gap(&mut self, elapsed: f64, arriving: u64) -> u64 {
        let expected = (elapsed * f64::from(self.rate)) as u64;
        let missing = expected.saturating_sub(self.frames + arriving);
        // Small shortfalls are just buffering.
        let silent = if missing > u64::from(self.rate / 5) {
            missing
        } else {
            0
        };
        self.frames += silent + arriving;
        silent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_is_doubled_and_the_rate_converted() {
        let mut r = Resampler::new(100, 200);
        let mut out = VecDeque::new();
        r.push(&[0.0, 0.5, 1.0], 1, &mut out);
        let v: Vec<_> = out.iter().map(|f| f[0]).collect();
        assert_eq!(v, vec![0.0, 0.25, 0.5, 0.75]);
        assert!(out.iter().all(|f| f[0] == f[1]));
        // Down to half the rate, over several pieces.
        let mut r = Resampler::new(200, 100);
        let mut out = VecDeque::new();
        for _ in 0..10 {
            r.push(&[0.1; 40], 2, &mut out);
        }
        assert!((95..=100).contains(&out.len()), "{}", out.len());
    }

    #[test]
    fn the_live_feed_never_falls_far_behind_and_mixes_with_gain() {
        let mut feed = LiveFeed::new(1000, 0.5);
        let mut r = Resampler::new(1000, 1000);
        feed.push(&mut r, &[0.8; 1000], 1);
        let mut out = vec![0.0; 2 * 300];
        feed.mix_into(&mut out, 2);
        assert!((out[0] - 0.4).abs() < 1e-6);
        assert_eq!(out[2 * 100], 0.0, "only a tenth of a second is kept");
    }

    #[test]
    fn quiet_stretches_are_filled() {
        let mut t = Timeline::new(1000);
        assert_eq!(t.gap(0.1, 100), 0);
        assert_eq!(t.gap(0.2, 100), 0);
        // Nothing for two seconds, then more.
        assert_eq!(t.gap(2.3, 100), 2000);
        assert_eq!(t.gap(2.4, 100), 0);
    }
}
