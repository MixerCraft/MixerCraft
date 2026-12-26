//! Scribble strips: the small displays above the faders of some controllers, driven over MIDI.
//!
//! Many controllers with displays (Behringer X-Touch and X-Touch Extender, iCON QCon and Platform, Mackie
//! Control units, ...) speak the **Mackie Control** protocol: a SysEx message writes the two seven-character
//! lines of a strip, and on the X-Touch family another sets the strips' colours. A profile does not say
//! whether its device has such displays, so this is chosen per profile in Settings (and guessed from the
//! profile's name the first time), which means a profile added later works as soon as it is switched on.
//!
//! Nothing here touches MIDI ports: [`ScribbleState::messages`] returns the bytes to send, and only
//! what changed since the last call.

use serde::{Deserialize, Serialize};

/// Settings for the small screens above the faders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScribbleConfig {
    pub enabled: bool,
    /// The Mackie Control device id: `0x14` for a main unit, `0x15` for an extender.
    pub device: u8,
    /// How many strips the controller has (groups beyond this are not shown).
    pub strips: u8,
    /// Also set the strip colours (X-Touch family; other devices ignore the message).
    pub colours: bool,
    /// Show the volume on the second line (otherwise it stays empty, or says MUTED).
    pub show_volume: bool,
}

impl Default for ScribbleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            device: 0x14,
            strips: 8,
            colours: true,
            show_volume: true,
        }
    }
}

impl ScribbleConfig {
    /// A first guess from a profile's name: on for devices known to have Mackie Control displays.
    pub fn guess(profile_name: &str) -> Self {
        let n = profile_name.to_lowercase();
        let mut c = Self::default();
        if n.contains("extender") {
            c.enabled = true;
            c.device = 0x15;
        } else if (n.contains("x-touch") && !n.contains("mini")) || n.contains("x32 producer") {
            c.enabled = true;
        } else if n.contains("qcon") || n.contains("icon platform") || n.contains("mackie") {
            c.enabled = true;
            c.colours = false;
        }
        c
    }
}

/// What one strip should show.
#[derive(Debug, Clone, PartialEq)]
pub struct StripView {
    pub name: String,
    pub assigned: bool,
    pub muted: bool,
    pub volume: f32,
    /// The colour the strip is lit in (its light on the mixer screen).
    pub colour: [u8; 3],
}

/// The colours a strip can be lit in, by name, in the order of their Mackie colour numbers (from 1).
pub const COLOURS: [(&str, [u8; 3]); 7] = [
    ("Red", [255, 0, 0]),
    ("Green", [0, 255, 0]),
    ("Yellow", [255, 255, 0]),
    ("Blue", [0, 0, 255]),
    ("Magenta", [255, 0, 255]),
    ("Cyan", [0, 255, 255]),
    ("White", [255, 255, 255]),
];

/// The colour with a Mackie colour number, 1 to 7.
pub fn colour(number: u8) -> Option<[u8; 3]> {
    let index = usize::from(number).checked_sub(1)?;
    COLOURS.get(index).map(|c| c.1)
}

/// The Mackie colour numbers: 0 off, 1 red, 2 green, 3 yellow, 4 blue, 5 magenta, 6 cyan, 7 white.
pub fn nearest_colour(rgb: [u8; 3]) -> u8 {
    const PALETTE: [[i32; 3]; 8] = [
        [0, 0, 0],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
        [0, 0, 255],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    // Compare hues at full brightness, so a dim gold still counts as yellow.
    let max = i32::from(rgb.into_iter().max().unwrap_or(0)).max(1);
    let c = rgb.map(|v| i32::from(v) * 255 / max);
    (1..8)
        .min_by_key(|&i| {
            let p = PALETTE[i];
            (0..3).map(|k| (p[k] - c[k]).pow(2)).sum::<i32>()
        })
        .unwrap_or(7) as u8
}

/// Cut or pad text to the seven characters a screen line holds.
fn seven(text: &str) -> [u8; 7] {
    let mut out = [b' '; 7];
    for (slot, ch) in out.iter_mut().zip(text.chars()) {
        *slot = if ch.is_ascii() && !ch.is_ascii_control() {
            ch as u8
        } else {
            b'?'
        };
    }
    out
}

/// What the screens currently show, so only changes are sent.
#[derive(Default)]
pub struct ScribbleState {
    top: Vec<Option<[u8; 7]>>,
    bottom: Vec<Option<[u8; 7]>>,
    colours: Option<Vec<u8>>,
}

impl ScribbleState {
    /// Forget what was sent (a device was connected, the profile or settings changed): everything is sent again.
    pub fn invalidate(&mut self) {
        *self = Self::default();
    }

    /// The SysEx messages that bring the displays up to date.
    pub fn messages(&mut self, cfg: &ScribbleConfig, strips: &[StripView]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        if !cfg.enabled {
            return out;
        }
        let n = usize::from(cfg.strips.clamp(1, 8));
        self.top.resize(n, None);
        self.bottom.resize(n, None);
        let head = |code: u8| vec![0xF0, 0x00, 0x00, 0x66, cfg.device, code];
        for i in 0..n {
            let (top, bottom) = match strips.get(i) {
                Some(s) if s.assigned => (
                    seven(&s.name),
                    seven(&if s.muted {
                        "MUTED".to_string()
                    } else if cfg.show_volume {
                        format!("{:>3.0}%", s.volume * 100.0)
                    } else {
                        String::new()
                    }),
                ),
                _ => ([b' '; 7], [b' '; 7]),
            };
            for (row, text, offset) in [
                (&mut self.top[i], top, i * 7),
                (&mut self.bottom[i], bottom, 56 + i * 7),
            ] {
                if *row != Some(text) {
                    *row = Some(text);
                    let mut m = head(0x12);
                    m.push(offset as u8);
                    m.extend_from_slice(&text);
                    m.push(0xF7);
                    out.push(m);
                }
            }
        }
        if cfg.colours {
            let colours: Vec<u8> = (0..8)
                .map(|i| match strips.get(i) {
                    Some(s) if s.assigned && i < n => nearest_colour(s.colour),
                    _ => 0,
                })
                .collect();
            if self.colours.as_ref() != Some(&colours) {
                let mut m = head(0x72);
                m.extend_from_slice(&colours);
                m.push(0xF7);
                out.push(m);
                self.colours = Some(colours);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(name: &str, muted: bool, volume: f32, colour: [u8; 3]) -> StripView {
        StripView {
            name: name.into(),
            assigned: true,
            muted,
            volume,
            colour,
        }
    }

    #[test]
    fn colours_map_to_the_nearest_mackie_colour() {
        assert_eq!(nearest_colour([255, 98, 89]), 1, "red");
        assert_eq!(nearest_colour([255, 193, 77]), 3, "gold is yellow");
        assert_eq!(nearest_colour([60, 120, 240]), 4, "blue");
        assert_eq!(nearest_colour([40, 255, 40]), 2, "green");
    }

    #[test]
    fn names_and_volume_are_written_once_and_again_only_when_they_change() {
        let cfg = ScribbleConfig {
            enabled: true,
            ..Default::default()
        };
        let mut st = ScribbleState::default();
        let strips = [strip("Spotify Premium", false, 0.5, [255, 193, 77])];
        let first = st.messages(&cfg, &strips);
        // Top line, bottom line, colours; the other seven strips are blanked (two lines each).
        assert!(first.len() >= 3);
        let top = &first[0];
        assert_eq!(&top[..6], &[0xF0, 0, 0, 0x66, 0x14, 0x12]);
        assert_eq!(top[6], 0, "first strip, top line");
        assert_eq!(&top[7..14], b"Spotify");
        assert_eq!(*top.last().unwrap(), 0xF7);
        assert_eq!(&first[1][7..14], b" 50%   ");
        assert!(st.messages(&cfg, &strips).is_empty(), "nothing changed");
        let muted = [strip("Spotify Premium", true, 0.5, [255, 98, 89])];
        let next = st.messages(&cfg, &muted);
        assert_eq!(next.len(), 2, "second line and colours");
        assert_eq!(&next[0][7..14], b"MUTED  ");
        assert_eq!(next[1][5], 0x72);
        assert_eq!(next[1][6], 1, "muted strips are red");
    }

    #[test]
    fn disabled_sends_nothing_and_the_guess_follows_the_name() {
        let mut st = ScribbleState::default();
        assert!(
            st.messages(
                &ScribbleConfig::default(),
                &[strip("a", false, 1.0, [0; 3])]
            )
            .is_empty()
        );
        assert!(ScribbleConfig::guess("Behringer X-Touch Extender").enabled);
        assert_eq!(
            ScribbleConfig::guess("Behringer X-Touch Extender").device,
            0x15
        );
        assert!(!ScribbleConfig::guess("Behringer X-TOUCH MINI").enabled);
        assert!(!ScribbleConfig::guess("iCON QCon Pro G2").colours);
        assert!(!ScribbleConfig::guess("Akai LPD8").enabled);
    }
}
