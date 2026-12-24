//! Delivery of LED / motor-fader feedback to a device.
//!
//! The engine says what the device *should* show; this decides what actually needs sending.
//! Two rules, both needed for real controllers:
//!
//! * Nothing counts as delivered while the output port is closed. When the port (re)connects,
//!   everything is resent: a device that was unplugged, or that another app reset, has forgotten it.
//! * A full refresh every few seconds, because devices power-cycle, change mode or get written to by
//!   other software without telling us.

use crate::engine::Feedback;
use crate::midi::{MidiAddress, MidiMessage};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Sends the controller only what has changed, and everything again now and then.
pub struct FeedbackSync {
    delivered: HashMap<MidiAddress, MidiMessage>,
    last_full: Option<Instant>,
    /// How often everything is resent regardless of changes.
    pub refresh: Duration,
}

impl Default for FeedbackSync {
    fn default() -> Self {
        Self {
            delivered: HashMap::new(),
            last_full: None,
            refresh: Duration::from_secs(3),
        }
    }
}

impl FeedbackSync {
    /// Forget what was delivered: call when the output connects or a send fails.
    pub fn invalidate(&mut self) {
        self.delivered.clear();
        self.last_full = None;
    }

    /// The messages to send now. Returns nothing (and records nothing) while `connected` is false.
    pub fn due(&mut self, desired: &[Feedback], connected: bool, now: Instant) -> Vec<MidiMessage> {
        if !connected {
            return Vec::new();
        }
        if self
            .last_full
            .is_none_or(|t| now.duration_since(t) >= self.refresh)
        {
            self.delivered.clear();
            self.last_full = Some(now);
        }
        let mut out = Vec::new();
        for f in desired {
            let key = f.0.address();
            if self.delivered.get(&key) != Some(&f.0) {
                self.delivered.insert(key, f.0);
                out.push(f.0);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn led(note: u8, velocity: u8) -> Feedback {
        Feedback(MidiMessage::NoteOn {
            channel: 0,
            note,
            velocity,
        })
    }

    #[test]
    fn nothing_is_sent_or_recorded_while_disconnected() {
        let mut s = FeedbackSync::default();
        let t = Instant::now();
        assert!(s.due(&[led(1, 127)], false, t).is_empty());
        // The bug this guards against: once the port opens, the earlier state must still go out.
        assert_eq!(s.due(&[led(1, 127)], true, t).len(), 1);
    }

    #[test]
    fn only_changes_are_sent_between_refreshes() {
        let mut s = FeedbackSync::default();
        let t = Instant::now();
        let both = [led(1, 127), led(2, 0)];
        assert_eq!(s.due(&both, true, t).len(), 2);
        assert!(
            s.due(&both, true, t + Duration::from_millis(100))
                .is_empty()
        );
        let changed = [led(1, 0), led(2, 0)];
        assert_eq!(
            s.due(&changed, true, t + Duration::from_millis(200)),
            vec![changed[0].0]
        );
    }

    #[test]
    fn reconnecting_resends_everything() {
        let mut s = FeedbackSync::default();
        let t = Instant::now();
        let fb = [led(1, 127), led(2, 0)];
        s.due(&fb, true, t);
        s.invalidate();
        assert_eq!(s.due(&fb, true, t + Duration::from_millis(50)).len(), 2);
    }

    #[test]
    fn a_periodic_refresh_resends_everything() {
        let mut s = FeedbackSync {
            refresh: Duration::from_secs(3),
            ..FeedbackSync::default()
        };
        let t = Instant::now();
        let fb = [led(1, 127)];
        s.due(&fb, true, t);
        assert!(s.due(&fb, true, t + Duration::from_secs(2)).is_empty());
        assert_eq!(s.due(&fb, true, t + Duration::from_secs(4)).len(), 1);
    }
}
