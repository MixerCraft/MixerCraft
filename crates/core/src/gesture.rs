//! Telling presses apart: once, twice, three times, held, or any mix.
//!
//! A [`Gesture`] is a number of presses (1 to 4) and whether the last one is held down. People add
//! the gestures they want to a button (press once, press twice, hold, press twice and hold,
//! press three times...), and the tracker says when each one happens and, for held ones, when it ends.
//!
//! The tracker is fed every down and up of a button (with a clock in milliseconds). A press only waits
//! to see whether more presses follow when the button has a gesture that needs more of them, so a
//! button with just "press once" still reacts instantly.

use std::collections::HashMap;

/// The most presses a gesture can have.
pub const MAX_PRESSES: u8 = 4;

/// A way of pressing a button: a number of presses, the last one optionally held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Gesture {
    /// How many presses, 1 to [`MAX_PRESSES`].
    pub presses: u8,
    /// The last press is kept down (it acts after the hold time, and ends when let go).
    pub hold: bool,
}

impl Gesture {
    /// A gesture of `presses` presses.
    pub const fn new(presses: u8, hold: bool) -> Self {
        Self { presses, hold }
    }

    /// Stored text: `2h` = press twice and hold, `3t` = press three times.
    pub fn code(self) -> String {
        format!("{}{}", self.presses, if self.hold { 'h' } else { 't' })
    }

    /// Read a saved code such as "2h".
    pub fn from_code(s: &str) -> Option<Self> {
        let hold = match s.chars().last()? {
            'h' => true,
            't' => false,
            _ => return None,
        };
        let presses: u8 = s[..s.len() - 1].parse().ok()?;
        (1..=MAX_PRESSES)
            .contains(&presses)
            .then_some(Self { presses, hold })
    }

    /// The gesture in words.
    pub fn label(self) -> String {
        let count = match self.presses {
            1 => "once".to_string(),
            2 => "twice".to_string(),
            n => format!("{n} times"),
        };
        match (self.presses, self.hold) {
            (1, false) => "Press once".into(),
            (1, true) => "Hold".into(),
            (_, false) => format!("Press {count}"),
            (_, true) => format!("Press {count} and hold"),
        }
    }

    /// The suffix added to a button's settings key for this gesture's actions.
    pub fn suffix(self) -> String {
        format!("@g{}", self.code())
    }
}

/// Whether a gesture is starting or ending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Start,
    End,
}

/// A gesture that has just been recognised or released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GestureEvent {
    pub control: usize,
    pub gesture: Gesture,
    pub phase: Phase,
}

/// Where a button is in the middle of a gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Press number `n` is down since `at`.
    Down { n: u8, at: u64 },
    /// Press number `n` became a hold.
    Held { n: u8 },
    /// `n` presses done; another may follow until `until`.
    Wait { n: u8, until: u64 },
}

/// The progress of one button.
#[derive(Debug, Clone)]
struct Track {
    state: State,
    wanted: Vec<Gesture>,
}

/// Recognises gestures from button presses and the passing of time.
#[derive(Debug)]
pub struct Gestures {
    /// How long a press must last to count as a hold.
    pub hold_ms: u64,
    /// How long after letting go the next press still counts as part of the same gesture.
    pub gap_ms: u64,
    tracks: HashMap<usize, Track>,
}

impl Default for Gestures {
    fn default() -> Self {
        Self::new(450, 300)
    }
}

impl Gestures {
    /// A recogniser with the given timings in milliseconds.
    pub fn new(hold_ms: u64, gap_ms: u64) -> Self {
        Self {
            hold_ms,
            gap_ms,
            tracks: HashMap::new(),
        }
    }

    /// A button went down (`down`) or up. `wanted` is the gestures the button has right now.
    pub fn edge(
        &mut self,
        control: usize,
        down: bool,
        now: u64,
        wanted: &[Gesture],
    ) -> Vec<GestureEvent> {
        let mut out = Vec::new();
        let hold_ms = self.hold_ms;
        let gap_ms = self.gap_ms;
        if wanted.is_empty() {
            // Nothing to detect: forget it, but let any hold in progress end.
            if let Some(Track {
                state: State::Held { n },
                ..
            }) = self.tracks.remove(&control)
            {
                out.push(GestureEvent {
                    control,
                    gesture: Gesture::new(n, true),
                    phase: Phase::End,
                });
            }
            return out;
        }
        let ev = |gesture, phase| GestureEvent {
            control,
            gesture,
            phase,
        };
        let mut track = self.tracks.remove(&control);
        if let Some(t) = &mut track {
            t.wanted = wanted.to_vec();
        }
        let more_than = |n: u8| wanted.iter().any(|g| g.presses > n);
        let next = match (track.as_ref().map(|t| t.state), down) {
            (None, true) => Some(State::Down { n: 1, at: now }),
            (Some(State::Wait { n, until }), true) => {
                if now <= until && n < MAX_PRESSES {
                    Some(State::Down { n: n + 1, at: now })
                } else {
                    // Too late (or too many): what came before stands on its own.
                    out.push(ev(Gesture::new(n, false), Phase::Start));
                    out.push(ev(Gesture::new(n, false), Phase::End));
                    Some(State::Down { n: 1, at: now })
                }
            }
            (Some(State::Down { n, at }), false) => {
                let held_long = now.saturating_sub(at) >= hold_ms;
                if held_long && wanted.contains(&Gesture::new(n, true)) {
                    out.push(ev(Gesture::new(n, true), Phase::Start));
                    out.push(ev(Gesture::new(n, true), Phase::End));
                    None
                } else if more_than(n) && n < MAX_PRESSES {
                    Some(State::Wait {
                        n,
                        until: now + gap_ms,
                    })
                } else {
                    out.push(ev(Gesture::new(n, false), Phase::Start));
                    out.push(ev(Gesture::new(n, false), Phase::End));
                    None
                }
            }
            (Some(State::Held { n }), false) => {
                out.push(ev(Gesture::new(n, true), Phase::End));
                None
            }
            (s, _) => s,
        };
        if let Some(state) = next {
            self.tracks.insert(
                control,
                Track {
                    state,
                    wanted: wanted.to_vec(),
                },
            );
        }
        out
    }

    /// Call regularly (and at [`next_deadline`](Self::next_deadline)): starts holds and settles presses.
    pub fn tick(&mut self, now: u64) -> Vec<GestureEvent> {
        let mut out = Vec::new();
        let hold_ms = self.hold_ms;
        let mut done = Vec::new();
        for (&control, t) in &mut self.tracks {
            let ev = |gesture, phase| GestureEvent {
                control,
                gesture,
                phase,
            };
            match t.state {
                State::Down { n, at }
                    if now.saturating_sub(at) >= hold_ms
                        && t.wanted.contains(&Gesture::new(n, true)) =>
                {
                    out.push(ev(Gesture::new(n, true), Phase::Start));
                    t.state = State::Held { n };
                }
                State::Wait { n, until } if now > until => {
                    out.push(ev(Gesture::new(n, false), Phase::Start));
                    out.push(ev(Gesture::new(n, false), Phase::End));
                    done.push(control);
                }
                _ => {}
            }
        }
        for c in done {
            self.tracks.remove(&c);
        }
        out
    }

    /// When [`tick`](Self::tick) next has something to do, if anything is pending.
    pub fn next_deadline(&self) -> Option<u64> {
        self.tracks
            .values()
            .filter_map(|t| match t.state {
                State::Down { n, at } if t.wanted.contains(&Gesture::new(n, true)) => {
                    Some(at + self.hold_ms)
                }
                State::Wait { until, .. } => Some(until + 1),
                _ => None,
            })
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAP: Gesture = Gesture::new(1, false);
    const DOUBLE: Gesture = Gesture::new(2, false);
    const HOLD: Gesture = Gesture::new(1, true);
    const DOUBLE_HOLD: Gesture = Gesture::new(2, true);

    fn all() -> Vec<Gesture> {
        vec![TAP, DOUBLE, HOLD, DOUBLE_HOLD, Gesture::new(3, false)]
    }
    fn starts(v: &[GestureEvent]) -> Vec<Gesture> {
        v.iter()
            .filter(|e| e.phase == Phase::Start)
            .map(|e| e.gesture)
            .collect()
    }

    #[test]
    fn gestures_have_readable_names_and_stable_codes() {
        assert_eq!(TAP.label(), "Press once");
        assert_eq!(DOUBLE.label(), "Press twice");
        assert_eq!(HOLD.label(), "Hold");
        assert_eq!(DOUBLE_HOLD.label(), "Press twice and hold");
        assert_eq!(Gesture::new(3, false).label(), "Press 3 times");
        assert_eq!(Gesture::new(4, true).label(), "Press 4 times and hold");
        for g in all() {
            assert_eq!(Gesture::from_code(&g.code()), Some(g));
        }
        assert_eq!(DOUBLE_HOLD.code(), "2h");
        assert_eq!(Gesture::from_code("9t"), None);
        assert_eq!(Gesture::from_code("x"), None);
        assert_eq!(Gesture::from_code(""), None);
    }

    #[test]
    fn a_single_press_waits_only_if_a_longer_gesture_exists() {
        let mut g = Gestures::default();
        g.edge(0, true, 0, &[TAP]);
        assert_eq!(starts(&g.edge(0, false, 80, &[TAP])), vec![TAP]);

        g.edge(1, true, 0, &all());
        assert!(g.edge(1, false, 80, &all()).is_empty(), "waits for more");
        assert_eq!(g.next_deadline(), Some(80 + 300 + 1));
        assert!(g.tick(300).is_empty());
        assert_eq!(starts(&g.tick(381)), vec![TAP]);
        assert_eq!(g.next_deadline(), None);
    }

    #[test]
    fn two_and_three_quick_presses() {
        let mut g = Gestures::default();
        g.edge(0, true, 0, &all());
        g.edge(0, false, 60, &all());
        g.edge(0, true, 200, &all());
        assert!(
            g.edge(0, false, 260, &all()).is_empty(),
            "three is possible"
        );
        assert_eq!(starts(&g.tick(600)), vec![DOUBLE]);

        g.edge(0, true, 1000, &all());
        g.edge(0, false, 1050, &all());
        g.edge(0, true, 1100, &all());
        g.edge(0, false, 1150, &all());
        g.edge(0, true, 1200, &all());
        assert_eq!(
            starts(&g.edge(0, false, 1250, &all())),
            vec![Gesture::new(3, false)]
        );
    }

    #[test]
    fn holding_starts_after_the_hold_time_and_ends_on_release() {
        let mut g = Gestures::default();
        g.edge(0, true, 0, &all());
        assert!(g.tick(200).is_empty());
        assert_eq!(g.next_deadline(), Some(450));
        assert_eq!(starts(&g.tick(450)), vec![HOLD]);
        let up = g.edge(0, false, 900, &all());
        assert_eq!(
            up,
            vec![GestureEvent {
                control: 0,
                gesture: HOLD,
                phase: Phase::End
            }]
        );
    }

    #[test]
    fn press_twice_and_hold_records_until_release() {
        let mut g = Gestures::default();
        g.edge(0, true, 0, &all());
        g.edge(0, false, 60, &all());
        g.edge(0, true, 200, &all());
        assert_eq!(starts(&g.tick(660)), vec![DOUBLE_HOLD]);
        let up = g.edge(0, false, 3000, &all());
        assert_eq!(up.len(), 1);
        assert_eq!((up[0].gesture, up[0].phase), (DOUBLE_HOLD, Phase::End));
    }

    #[test]
    fn a_late_second_press_is_a_separate_press() {
        let mut g = Gestures::default();
        g.edge(0, true, 0, &all());
        g.edge(0, false, 60, &all());
        let late = g.edge(0, true, 1000, &all());
        assert_eq!(starts(&late), vec![TAP]);
    }

    #[test]
    fn controls_are_tracked_separately_and_timings_can_change() {
        let mut g = Gestures::new(100, 50);
        g.edge(0, true, 0, &[HOLD]);
        g.edge(1, true, 10, &[HOLD]);
        assert_eq!(g.tick(120).len(), 2, "a shorter hold time applies");
    }
}
