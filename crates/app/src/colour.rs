//! A colour field that can be set three ways: the picker, a hex code (`#FFC14D`), or red / green / blue numbers.

use eframe::egui::{self, Color32};

/// A colour as "#RRGGBB".
fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// `#RRGGBB`, `RRGGBB` or the short `#RGB`.
pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    if !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = |s: &str| u8::from_str_radix(s, 16).ok();
    match t.len() {
        6 => Some([v(&t[0..2])?, v(&t[2..4])?, v(&t[4..6])?]),
        3 => {
            let d = |i: usize| v(&t[i..=i]).map(|x| x * 17);
            Some([d(0)?, d(1)?, d(2)?])
        }
        _ => None,
    }
}

/// Picker swatch, hex box and R/G/B numbers in one row. Returns true when the colour changed.
pub fn rgb_edit(ui: &mut egui::Ui, id_salt: &str, c: &mut [u8; 3]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        changed |= ui.color_edit_button_srgb(c).changed();
        // The hex box keeps what is being typed until it is a whole colour, and follows the colour otherwise.
        let id = ui.make_persistent_id(("colour_hex", id_salt));
        let editing = ui.memory(|m| m.has_focus(id));
        let mut text = if editing {
            ui.data(|d| d.get_temp::<String>(id))
                .unwrap_or_else(|| hex(*c))
        } else {
            hex(*c)
        };
        let r = ui
            .add(
                egui::TextEdit::singleline(&mut text)
                    .id(id)
                    .desired_width(84.0)
                    .char_limit(7)
                    .hint_text("#RRGGBB"),
            )
            .on_hover_text("A hex colour code, like #FFC14D");
        if r.changed()
            && let Some(v) = parse_hex(&text)
        {
            *c = v;
            changed = true;
        }
        ui.data_mut(|d| d.insert_temp(id, text));
        for (i, label) in ["R", "G", "B"].into_iter().enumerate() {
            ui.label(label);
            changed |= ui
                .add(egui::DragValue::new(&mut c[i]).range(0..=255).speed(1))
                .changed();
        }
    });
    changed
}

/// The same for an egui colour (alpha is left alone).
pub fn color32_edit(ui: &mut egui::Ui, id_salt: &str, c: &mut Color32) -> bool {
    let mut rgb = [c.r(), c.g(), c.b()];
    let changed = rgb_edit(ui, id_salt, &mut rgb);
    if changed {
        *c = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], c.a());
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_codes_parse_in_the_usual_forms() {
        assert_eq!(parse_hex("#FFC14D"), Some([255, 193, 77]));
        assert_eq!(parse_hex("ffc14d"), Some([255, 193, 77]));
        assert_eq!(parse_hex(" #f80 "), Some([255, 136, 0]));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("#GG0000"), None);
        assert_eq!(parse_hex(""), None);
    }
}
