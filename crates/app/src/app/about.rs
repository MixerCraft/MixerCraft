//! The About panel, opened from the version number: which version this is, and where to go for help.

use super::*;

const SITE: &str = "https://mixercraft.github.io/";
const DISCORD: &str = "https://discord.gg/85Wh8XFH9J";
const NEW_ISSUE: &str =
    "https://github.com/MixerCraft/MixerCraft/issues/new?template=bug_report.yml";

/// The day this program was built.
const DATE: &str = env!("MIXERCRAFT_DATE");

/// The picture on a link card, drawn in code.
#[derive(Clone, Copy)]
enum Glyph {
    Flag,
    Globe,
    Chat,
}

/// Make text safe to put in a web address.
fn web_text(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b == b'.' {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

impl MixerCraft {
    /// Draw the panel while it is open.
    pub(super) fn about_window(&mut self, ui: &mut egui::Ui) {
        if !self.about_open {
            return;
        }
        let pal = self.style.palette.clone();
        let mut close = false;
        let modal = egui::Modal::new(ui.make_persistent_id("about")).show(ui.ctx(), |ui| {
            ui.set_width(420.0);
            // The cross sits in the top right corner of the banner.
            let top_right = ui.cursor().min + egui::vec2(ui.available_width(), 0.0);
            banner(ui, &pal);
            let cross =
                Rect::from_min_size(top_right + egui::vec2(-28.0, 6.0), egui::vec2(22.0, 22.0));
            // Drawn in its own little area, so it doesn't move what follows the banner.
            let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(cross));
            if crate::widgets::close_button(&mut corner, &pal, "Close") {
                close = true;
            }
            ui.add_space(10.0);
            egui::Grid::new("about_build")
                .num_columns(2)
                .spacing([18.0, 4.0])
                .show(ui, |ui| {
                    for (name, value) in [("Version", crate::update::CURRENT), ("Released", DATE)] {
                        ui.label(RichText::new(name).color(pal.muted));
                        ui.label(RichText::new(value).strong());
                        ui.end_row();
                    }
                });
            ui.add_space(12.0);
            let report = format!("{NEW_ISSUE}&version={}", web_text(crate::update::CURRENT));
            let links = [
                (
                    Glyph::Flag,
                    pal.warn,
                    "Report a problem",
                    "Opens the form on GitHub",
                    report.as_str(),
                ),
                (
                    Glyph::Globe,
                    pal.accent,
                    "Website",
                    "Guides, tutorials and downloads",
                    SITE,
                ),
                (
                    Glyph::Chat,
                    pal.good,
                    "Discord",
                    "Ask questions and share your setup",
                    DISCORD,
                ),
            ];
            for (glyph, colour, title, note, url) in links {
                if link_card(ui, &pal, glyph, colour, title, note).clicked() {
                    crate::online::open_url(url);
                }
                ui.add_space(6.0);
            }
        });
        if close || modal.should_close() {
            self.about_open = false;
        }
    }
}

/// The strip across the top: the name, with a row of little faders behind it.
fn banner(ui: &mut egui::Ui, pal: &Palette) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 96.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 14.0, pal.sunken);
    // Eight faders, each at its own height.
    for (i, level) in [0.55_f32, 0.8, 0.35, 0.65, 0.9, 0.45, 0.7, 0.25]
        .into_iter()
        .enumerate()
    {
        let x = rect.right() - 208.0 + i as f32 * 22.0;
        let (top, bottom) = (rect.top() + 18.0, rect.bottom() - 18.0);
        p.line_segment(
            [Pos2::new(x, top), Pos2::new(x, bottom)],
            Stroke::new(3.0, pal.divider),
        );
        let y = bottom - (bottom - top) * level;
        p.line_segment(
            [Pos2::new(x, y), Pos2::new(x, bottom)],
            Stroke::new(3.0, pal.accent.gamma_multiply(0.7)),
        );
        let cap = Rect::from_center_size(Pos2::new(x, y), egui::vec2(12.0, 7.0));
        p.rect_filled(cap, 2.0, pal.text);
    }
    p.text(
        rect.left_center() + egui::vec2(18.0, -10.0),
        egui::Align2::LEFT_CENTER,
        "MixerCraft",
        egui::FontId::proportional(28.0),
        pal.text,
    );
    p.text(
        rect.left_center() + egui::vec2(18.0, 18.0),
        egui::Align2::LEFT_CENTER,
        "Your controller, your mix",
        egui::FontId::proportional(13.0),
        pal.muted,
    );
}

/// A large button that leads somewhere: a round picture, a title and a line about it.
fn link_card(
    ui: &mut egui::Ui,
    pal: &Palette,
    glyph: Glyph,
    colour: Color32,
    title: &str,
    note: &str,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 58.0), egui::Sense::click());
    let lit = response.hovered() || response.has_focus();
    let p = ui.painter();
    p.rect(
        rect,
        12.0,
        if lit { pal.hover } else { pal.raised },
        Stroke::new(1.0, if lit { colour } else { pal.divider }),
        egui::StrokeKind::Inside,
    );
    let c = rect.left_center() + egui::vec2(32.0, 0.0);
    p.circle_filled(c, 18.0, colour.gamma_multiply(0.22));
    let line = Stroke::new(1.8, colour);
    let at = |x: f32, y: f32| c + egui::vec2(x, y);
    match glyph {
        Glyph::Flag => {
            p.line_segment([at(-6.0, -9.0), at(-6.0, 10.0)], line);
            p.add(egui::Shape::closed_line(
                vec![
                    at(-6.0, -9.0),
                    at(8.0, -6.0),
                    at(3.0, -2.0),
                    at(8.0, 2.0),
                    at(-6.0, 1.0),
                ],
                line,
            ));
        }
        Glyph::Globe => {
            p.circle_stroke(c, 9.5, line);
            p.line_segment([at(-9.5, 0.0), at(9.5, 0.0)], line);
            // The meridian, as a narrow ring of short lines.
            let ring = (0..=24)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / 24.0;
                    at(4.5 * a.cos(), 9.5 * a.sin())
                })
                .collect();
            p.add(egui::Shape::line(ring, line));
        }
        Glyph::Chat => {
            let bubble = Rect::from_min_max(at(-10.0, -8.0), at(10.0, 5.0));
            p.rect_stroke(bubble, 4.0, line, egui::StrokeKind::Middle);
            p.line_segment([at(-5.0, 5.0), at(-7.0, 10.0)], line);
            p.line_segment([at(-7.0, 10.0), at(0.0, 5.0)], line);
            for x in [-4.5, 0.0, 4.5] {
                p.circle_filled(at(x, -1.5), 1.4, colour);
            }
        }
    }
    p.text(
        rect.left_center() + egui::vec2(62.0, -9.0),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(15.0),
        pal.text,
    );
    p.text(
        rect.left_center() + egui::vec2(62.0, 10.0),
        egui::Align2::LEFT_CENTER,
        note,
        egui::FontId::proportional(12.0),
        pal.muted,
    );
    p.text(
        rect.right_center() - egui::vec2(18.0, 0.0),
        egui::Align2::CENTER_CENTER,
        "›",
        egui::FontId::proportional(22.0),
        if lit { colour } else { pal.faint },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
