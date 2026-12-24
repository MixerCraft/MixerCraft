//! Key combinations ("ctrl+shift+m", "win+d", "f13") and the Windows virtual-key codes they mean.
//!
//! The codes are fixed Win32 constants, so parsing and display are plain, testable Rust; sending the
//! keys is the app's job.

/// A key with optional modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
    /// Windows virtual-key code of the main key; 0 for a combination of modifiers alone.
    pub vk: u16,
}

/// Windows virtual-key code for Ctrl.
pub const VK_CONTROL: u16 = 0x11;
/// Windows virtual-key code for Shift.
pub const VK_SHIFT: u16 = 0x10;
/// Windows virtual-key code for Alt.
pub const VK_MENU: u16 = 0x12; // Alt
/// Windows virtual-key code for the Windows key.
pub const VK_LWIN: u16 = 0x5B;

/// Names for non-alphanumeric keys: (canonical name, virtual-key code). Aliases are handled in `vk_for`.
const NAMED: &[(&str, u16)] = &[
    ("enter", 0x0D),
    ("escape", 0x1B),
    ("tab", 0x09),
    ("space", 0x20),
    ("backspace", 0x08),
    ("delete", 0x2E),
    ("insert", 0x2D),
    ("home", 0x24),
    ("end", 0x23),
    ("pageup", 0x21),
    ("pagedown", 0x22),
    ("left", 0x25),
    ("up", 0x26),
    ("right", 0x27),
    ("down", 0x28),
    ("printscreen", 0x2C),
    ("capslock", 0x14),
    ("pause", 0x13),
    ("numlock", 0x90),
    ("scrolllock", 0x91),
    ("apps", 0x5D),
    ("nummultiply", 0x6A),
    ("numadd", 0x6B),
    ("numsubtract", 0x6D),
    ("numdecimal", 0x6E),
    ("numdivide", 0x6F),
    ("browserback", 0xA6),
    ("browserforward", 0xA7),
    ("browserrefresh", 0xA8),
    ("browserhome", 0xAC),
    ("launchmail", 0xB4),
    ("launchmediaselect", 0xB5),
    ("launchapp1", 0xB6),
    ("launchapp2", 0xB7),
    ("volumemute", 0xAD),
    ("volumedown", 0xAE),
    ("volumeup", 0xAF),
    ("medianext", 0xB0),
    ("mediaprevious", 0xB1),
    ("mediastop", 0xB2),
    ("mediaplaypause", 0xB3),
    (";", 0xBA),
    ("=", 0xBB),
    (",", 0xBC),
    ("-", 0xBD),
    (".", 0xBE),
    ("/", 0xBF),
    ("`", 0xC0),
    ("[", 0xDB),
    ("\\", 0xDC),
    ("]", 0xDD),
    ("'", 0xDE),
];

/// Keys that need the "extended" flag when sent (navigation block, arrows, media keys).
pub fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0xAD..=0xB3)
}

/// The key code for a key name.
fn vk_for(name: &str) -> Option<u16> {
    let n = name.trim().to_lowercase();
    let n = match n.as_str() {
        "esc" => "escape",
        "return" => "enter",
        "del" => "delete",
        "ins" => "insert",
        "pgup" | "prior" => "pageup",
        "pgdn" | "next" => "pagedown",
        "arrowleft" => "left",
        "arrowup" => "up",
        "arrowright" => "right",
        "arrowdown" => "down",
        "prtsc" | "print" => "printscreen",
        "minus" => "-",
        "equals" => "=",
        "comma" => ",",
        "period" => ".",
        "semicolon" => ";",
        "slash" => "/",
        "backslash" => "\\",
        "openbracket" => "[",
        "closebracket" => "]",
        "backtick" => "`",
        "quote" => "'",
        other => other,
    };
    if n.len() == 1 {
        let c = n.as_bytes()[0];
        if c.is_ascii_lowercase() {
            return Some(u16::from(c.to_ascii_uppercase()));
        }
        if c.is_ascii_digit() {
            return Some(u16::from(c));
        }
    }
    if let Some(f) = n
        .strip_prefix('f')
        .and_then(|d| d.parse::<u16>().ok())
        .filter(|f| (1..=24).contains(f))
    {
        return Some(0x70 + f - 1);
    }
    if let Some(d) = n
        .strip_prefix("num")
        .and_then(|d| d.parse::<u16>().ok())
        .filter(|d| *d <= 9)
    {
        return Some(0x60 + d);
    }
    NAMED.iter().find(|(name, _)| *name == n).map(|(_, vk)| *vk)
}

/// The name of a key code.
fn name_for(vk: u16) -> String {
    match vk {
        0x41..=0x5A | 0x30..=0x39 => char::from(vk as u8).to_ascii_lowercase().to_string(),
        0x70..=0x87 => format!("f{}", vk - 0x70 + 1),
        0x60..=0x69 => format!("num{}", vk - 0x60),
        _ => NAMED
            .iter()
            .find(|(_, v)| *v == vk)
            .map_or_else(|| format!("0x{vk:02x}"), |(n, _)| (*n).to_string()),
    }
}

impl KeyCombo {
    /// Parse "ctrl+shift+m", "Alt + F4", "win+d" ... Modifiers may come in any order; exactly one main key.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut combo = KeyCombo {
            ctrl: false,
            shift: false,
            alt: false,
            win: false,
            vk: 0,
        };
        let mut main: Option<u16> = None;
        // A literal "+" key is written "plus"; split on '+' otherwise.
        for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_lowercase().as_str() {
                "ctrl" | "control" => combo.ctrl = true,
                "shift" => combo.shift = true,
                "alt" | "menu" => combo.alt = true,
                "win" | "windows" | "super" | "meta" | "cmd" => combo.win = true,
                "plus" => main = Some(0xBB),
                other => {
                    let vk = vk_for(other).ok_or_else(|| format!("unknown key “{part}”"))?;
                    if main.replace(vk).is_some() {
                        return Err(
                            "only one key besides the modifiers (Ctrl, Shift, Alt, Win)".into()
                        );
                    }
                }
            }
        }
        combo.vk = match main {
            Some(vk) => vk,
            // Modifiers alone ("shift", "ctrl+alt") are a valid thing to press.
            None if combo.ctrl || combo.shift || combo.alt || combo.win => 0,
            None => return Err("no key given (for example ctrl+shift+m)".to_string()),
        };
        Ok(combo)
    }

    /// The canonical text form, which parses back to the same combo.
    pub fn to_text(self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl {
            parts.push("ctrl".into());
        }
        if self.shift {
            parts.push("shift".into());
        }
        if self.alt {
            parts.push("alt".into());
        }
        if self.win {
            parts.push("win".into());
        }
        if self.vk != 0 {
            parts.push(name_for(self.vk));
        }
        parts.join("+")
    }

    /// Key codes in the order they are pressed: modifiers first, then the key.
    pub fn press_order(self) -> Vec<u16> {
        let mut v = Vec::new();
        if self.ctrl {
            v.push(VK_CONTROL);
        }
        if self.shift {
            v.push(VK_SHIFT);
        }
        if self.alt {
            v.push(VK_MENU);
        }
        if self.win {
            v.push(VK_LWIN);
        }
        if self.vk != 0 {
            v.push(self.vk);
        }
        v
    }

    /// Build a combination from the keys held down, in the order they went down (Win32 virtual-key
    /// codes, left/right modifier variants included). The last non-modifier key is the main key;
    /// with only modifiers held, the result is a modifier-only combination. `None` if nothing usable.
    pub fn from_pressed(down: &[u16]) -> Option<Self> {
        let mut c = KeyCombo {
            ctrl: false,
            shift: false,
            alt: false,
            win: false,
            vk: 0,
        };
        for &k in down {
            match k {
                0x10 | 0xA0 | 0xA1 => c.shift = true,
                0x11 | 0xA2 | 0xA3 => c.ctrl = true,
                0x12 | 0xA4 | 0xA5 => c.alt = true,
                0x5B | 0x5C => c.win = true,
                other => c.vk = other,
            }
        }
        (c.ctrl || c.shift || c.alt || c.win || c.vk != 0).then_some(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modifiers_in_any_order_and_case() {
        let c = KeyCombo::parse("Shift + CTRL+m").unwrap();
        assert_eq!(
            (c.ctrl, c.shift, c.alt, c.win, c.vk),
            (true, true, false, false, 0x4D)
        );
        assert_eq!(c.to_text(), "ctrl+shift+m");
    }

    #[test]
    fn function_keys_digits_and_named_keys() {
        assert_eq!(KeyCombo::parse("f13").unwrap().vk, 0x7C);
        assert_eq!(KeyCombo::parse("F24").unwrap().vk, 0x87);
        assert_eq!(KeyCombo::parse("5").unwrap().vk, 0x35);
        assert_eq!(KeyCombo::parse("alt+F4").unwrap().vk, 0x73);
        assert!(KeyCombo::parse("win+d").unwrap().win);
        assert_eq!(KeyCombo::parse("esc").unwrap().vk, 0x1B);
        assert_eq!(KeyCombo::parse("ArrowUp").unwrap().vk, 0x26);
        assert_eq!(KeyCombo::parse("num7").unwrap().vk, 0x67);
        assert_eq!(KeyCombo::parse("ctrl+plus").unwrap().vk, 0xBB);
    }

    #[test]
    fn punctuation_names_from_the_ui_parse() {
        assert_eq!(KeyCombo::parse("ctrl+minus").unwrap().vk, 0xBD);
        assert_eq!(KeyCombo::parse("alt+period").unwrap().vk, 0xBE);
        assert_eq!(KeyCombo::parse("ctrl+openbracket").unwrap().vk, 0xDB);
        assert_eq!(KeyCombo::parse("backtick").unwrap().vk, 0xC0);
    }

    #[test]
    fn rejects_bad_input_with_a_useful_message() {
        assert!(KeyCombo::parse("").unwrap_err().contains("no key"));
        assert!(KeyCombo::parse("+").unwrap_err().contains("no key"));
        assert!(
            KeyCombo::parse("ctrl+banana")
                .unwrap_err()
                .contains("banana")
        );
        assert!(KeyCombo::parse("a+b").unwrap_err().contains("only one key"));
        assert!(KeyCombo::parse("f25").is_err());
    }

    #[test]
    fn text_form_roundtrips_for_every_named_key() {
        for (name, vk) in NAMED {
            let c = KeyCombo {
                ctrl: true,
                shift: false,
                alt: true,
                win: false,
                vk: *vk,
            };
            let back = KeyCombo::parse(&c.to_text()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(back, c, "{name}");
        }
    }

    #[test]
    fn press_order_is_modifiers_then_key() {
        let c = KeyCombo::parse("ctrl+alt+delete").unwrap();
        assert_eq!(c.press_order(), vec![VK_CONTROL, VK_MENU, 0x2E]);
    }

    #[test]
    fn modifier_only_combos_and_recorded_keys() {
        let c = KeyCombo::parse("ctrl+shift").unwrap();
        assert_eq!((c.ctrl, c.shift, c.vk), (true, true, 0));
        assert_eq!(c.to_text(), "ctrl+shift");
        assert_eq!(c.press_order(), vec![VK_CONTROL, VK_SHIFT]);
        // Tab, F-keys and every modifier can be recorded.
        assert_eq!(KeyCombo::from_pressed(&[0x09]).unwrap().to_text(), "tab");
        assert_eq!(KeyCombo::from_pressed(&[0x70]).unwrap().to_text(), "f1");
        assert_eq!(
            KeyCombo::from_pressed(&[0xA2, 0xA0, 0xA4, 0x5B, 0x44])
                .unwrap()
                .to_text(),
            "ctrl+shift+alt+win+d"
        );
        assert_eq!(KeyCombo::from_pressed(&[0xA1]).unwrap().to_text(), "shift");
        assert!(KeyCombo::from_pressed(&[]).is_none());
        for t in ["tab", "ctrl+f5", "numlock", "alt+tab", "shift"] {
            assert_eq!(KeyCombo::parse(t).unwrap().to_text(), t);
        }
    }

    #[test]
    fn extended_keys() {
        assert!(is_extended(0x26) && is_extended(0xB3) && is_extended(0x2E));
        assert!(!is_extended(0x41) && !is_extended(0x0D));
    }
}
