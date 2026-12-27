//! MixerCraft's own look for the controls egui draws plainly: sliders, switches, drop-down arrows,
//! dialog headers and buttons. Colours come from the current style, so every theme works.

use crate::style::Palette;
use eframe::egui::{
    self, Color32, CornerRadius, Rect, Response, RichText, Sense, Shape, Stroke, Ui, Vec2,
};

/// A rounded track, filled up to a round handle. Click or drag; arrow keys nudge it.
pub fn slider(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
) -> Response {
    let (lo, hi) = (*range.start(), *range.end());
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::click_and_drag());
    let radius = 8.0;
    let (left, right) = (rect.left() + radius, rect.right() - radius);
    let span = (hi - lo).max(f32::EPSILON);
    let before = *value;
    if (resp.dragged() || resp.clicked())
        && let Some(p) = resp.interact_pointer_pos()
    {
        *value = lo + ((p.x - left) / (right - left).max(1.0)).clamp(0.0, 1.0) * span;
    }
    if resp.clicked() {
        resp.request_focus();
    }
    if resp.has_focus() {
        let step = ui.input(|i| {
            f32::from(i8::from(i.key_pressed(egui::Key::ArrowRight)))
                - f32::from(i8::from(i.key_pressed(egui::Key::ArrowLeft)))
        });
        *value += step * span / 100.0;
    }
    *value = value.clamp(lo, hi);
    if *value != before {
        resp.mark_changed();
    }
    let v = ui.visuals();
    let accent = v.selection.stroke.color;
    let track = Rect::from_min_max(
        egui::pos2(left, rect.center().y - 3.0),
        egui::pos2(right, rect.center().y + 3.0),
    );
    let x = left + (*value - lo) / span * (right - left);
    let p = ui.painter();
    p.rect_filled(track, 3.0, v.widgets.hovered.bg_fill);
    p.rect_filled(
        Rect::from_min_max(track.min, egui::pos2(x, track.bottom())),
        3.0,
        accent,
    );
    let hot = resp.hovered() || resp.dragged() || resp.has_focus();
    let centre = egui::pos2(x, rect.center().y);
    if hot {
        p.circle_filled(centre, radius + 4.0, accent.gamma_multiply(0.25));
    }
    p.circle_filled(centre, radius, accent);
    p.circle_filled(centre, 3.0, Color32::WHITE);
    resp
}

/// An on/off switch with its label; use it like a checkbox.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: impl Into<egui::WidgetText>) -> Response {
    let label: egui::WidgetText = label.into();
    let text = label.text().to_string();
    let switch = Vec2::new(34.0, 20.0);
    let gap = if text.is_empty() { 0.0 } else { 8.0 };
    let galley = label.into_galley(
        ui,
        Some(egui::TextWrapMode::Wrap),
        (ui.available_width() - switch.x - gap).max(60.0),
        egui::TextStyle::Body,
    );
    let size = Vec2::new(
        switch.x + gap + galley.size().x,
        galley.size().y.max(ui.spacing().interact_size.y),
    );
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *on, &text));
    let t = ui.ctx().animate_bool(resp.id, *on);
    let v = ui.visuals();
    let accent = v.selection.stroke.color;
    let pill = Rect::from_min_size(
        egui::pos2(rect.left(), rect.center().y - switch.y / 2.0),
        switch,
    );
    let off = v.widgets.hovered.bg_fill;
    let p = ui.painter();
    p.rect_filled(pill, 10.0, off.lerp_to_gamma(accent, t));
    if resp.hovered() || resp.has_focus() {
        p.rect_stroke(
            pill,
            10.0,
            Stroke::new(1.0, accent),
            egui::StrokeKind::Outside,
        );
    }
    let knob = egui::pos2(
        egui::lerp((pill.left() + 10.0)..=(pill.right() - 10.0), t),
        pill.center().y,
    );
    p.circle_filled(knob, 7.0, Color32::WHITE);
    p.galley(
        egui::pos2(pill.right() + gap, rect.center().y - galley.size().y / 2.0),
        galley,
        v.text_color(),
    );
    resp
}

/// The drop-down arrow: a small chevron.
pub fn chevron(ui: &Ui, rect: Rect, visuals: &egui::style::WidgetVisuals, open: bool) {
    let c = rect.center();
    let (w, h) = (4.5, if open { -2.5 } else { 2.5 });
    ui.painter().add(Shape::line(
        vec![
            egui::pos2(c.x - w, c.y - h),
            egui::pos2(c.x, c.y + h),
            egui::pos2(c.x + w, c.y - h),
        ],
        Stroke::new(1.6, visuals.fg_stroke.color),
    ));
}

/// A dialog's title with a close button at the right. Returns true when close was clicked.
pub fn dialog_header(ui: &mut Ui, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(18.0).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close"));
            let v = ui.visuals();
            if resp.hovered() {
                ui.painter()
                    .rect_filled(rect, 8.0, v.widgets.hovered.bg_fill);
            }
            let stroke = Stroke::new(1.6, v.text_color());
            let r = rect.shrink(9.0);
            ui.painter()
                .line_segment([r.left_top(), r.right_bottom()], stroke);
            ui.painter()
                .line_segment([r.right_top(), r.left_bottom()], stroke);
            close = resp.clicked();
        });
    });
    ui.add_space(2.0);
    ui.separator();
    ui.add_space(4.0);
    close
}

/// The main action of a dialog: filled with the accent colour.
pub fn primary(text: &str, fill: Color32, ink: Color32) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_string()).color(ink).strong())
        .fill(fill)
        .stroke(Stroke::new(1.0, fill))
        .corner_radius(CornerRadius::same(10))
        .min_size(Vec2::new(140.0, 36.0))
}

/// The other button of a dialog.
pub fn secondary(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_string()).strong())
        .corner_radius(CornerRadius::same(10))
        .min_size(Vec2::new(140.0, 36.0))
}

/// Round play / stop button. Returns its response.
pub fn play_button(ui: &mut Ui, playing: bool, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(44.0), sense);
    let label = if playing { "Stop" } else { "Play" };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let v = ui.visuals();
    let accent = v.selection.stroke.color;
    let c = rect.center();
    let col = if enabled {
        accent
    } else {
        v.widgets.hovered.bg_fill
    };
    let p = ui.painter();
    p.circle_filled(
        c,
        21.0,
        col.gamma_multiply(if resp.hovered() { 0.4 } else { 0.2 }),
    );
    p.circle_stroke(c, 21.0, Stroke::new(1.5, col));
    let ink = if enabled {
        v.text_color()
    } else {
        v.weak_text_color()
    };
    if playing {
        p.rect_filled(Rect::from_center_size(c, Vec2::splat(13.0)), 2.0, ink);
    } else {
        p.add(Shape::convex_polygon(
            vec![
                c + Vec2::new(-5.0, -8.0),
                c + Vec2::new(8.0, 0.0),
                c + Vec2::new(-5.0, 8.0),
            ],
            ink,
            Stroke::NONE,
        ));
    }
    resp
}

/// A row of joined choices, one of them picked.
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, choices: &[(T, &str)]) {
    let v = ui.visuals();
    let (bg, edge) = (v.extreme_bg_color, v.widgets.noninteractive.bg_stroke);
    egui::Frame::new()
        .fill(bg)
        .stroke(edge)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(3)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(choice, text) in choices {
                    if pill(ui, *value == choice, text).clicked() {
                        *value = choice;
                    }
                }
            });
        });
}

/// A rounded choice chip.
pub fn pill(ui: &mut Ui, picked: bool, text: &str) -> Response {
    let v = ui.visuals();
    let (fill, ink) = if picked {
        (v.selection.bg_fill, v.selection.stroke.color)
    } else {
        (Color32::TRANSPARENT, v.text_color())
    };
    let stroke = if picked {
        Stroke::new(1.0, v.selection.stroke.color.gamma_multiply(0.6))
    } else {
        Stroke::NONE
    };
    ui.add(
        egui::Button::new(RichText::new(text).color(ink))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(8))
            .selected(picked),
    )
}

/// A key that lights up like the mixer's Mute and Lock buttons: solid and glowing in `lit`, otherwise
/// a quiet uncoloured key. `outline` marks an unlit key, and `sense` says whether it can be clicked.
pub fn lamp(
    ui: &mut Ui,
    pal: &Palette,
    text: &str,
    lit: Option<Color32>,
    outline: Option<Color32>,
    width: f32,
    sense: Sense,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 30.0), sense);
    let clickable = sense.senses_click();
    let role = if clickable {
        egui::Role::Button
    } else {
        egui::Role::Label
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(role, true, text));
    let hot = clickable && resp.hovered();
    let radius = f32::from(pal.radius).max(6.0);
    let p = ui.painter();
    let ink = if let Some(c) = lit {
        p.rect_filled(rect.expand(4.0), radius + 4.0, c.gamma_multiply(0.18));
        p.rect_filled(rect.expand(2.0), radius + 2.0, c.gamma_multiply(0.22));
        let white = if hot { 0.12 } else { 0.0 };
        p.rect_filled(rect, radius, c.lerp_to_gamma(Color32::WHITE, white));
        let top = egui::Rect::from_min_max(
            rect.min + Vec2::new(radius * 0.6, 1.5),
            egui::pos2(rect.max.x - radius * 0.6, rect.min.y + 3.0),
        );
        p.rect_filled(top, 1.0, Color32::WHITE.gamma_multiply(0.35));
        // Dark ink on a light colour, light ink on a dark one.
        let lum = 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
        if lum > 150.0 {
            Color32::from_gray(30)
        } else {
            Color32::WHITE
        }
    } else {
        p.rect(
            rect,
            radius,
            if hot { pal.hover } else { pal.control },
            egui::Stroke::new(
                if outline.is_some() { 1.5 } else { 1.0 },
                outline.unwrap_or(pal.edge),
            ),
            egui::StrokeKind::Inside,
        );
        if clickable { pal.text } else { pal.muted }
    };
    ui.painter().with_clip_rect(rect.shrink(4.0)).text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(14.0),
        ink,
    );
    if clickable {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// A small X that removes the line it ends.
pub fn close_button(ui: &mut egui::Ui, pal: &Palette, hint: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
    let col = if resp.hovered() { pal.bad } else { pal.muted };
    if resp.hovered() {
        ui.painter().rect_filled(rect, 8.0, pal.raised);
    }
    let c = rect.center();
    for (from, to) in [((-4.5, -4.5), (4.5, 4.5)), ((-4.5, 4.5), (4.5, -4.5))] {
        ui.painter().line_segment(
            [c + Vec2::new(from.0, from.1), c + Vec2::new(to.0, to.1)],
            egui::Stroke::new(1.6, col),
        );
    }
    resp.on_hover_text(hint).clicked()
}

/// A one-line explanation with an "i" bubble in front.
pub fn info(ui: &mut egui::Ui, pal: &Palette, text: &str) {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, pal.accent.gamma_multiply(0.5)))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                ui.painter()
                    .circle_stroke(r.center(), 7.5, egui::Stroke::new(1.4, pal.accent));
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    "i",
                    egui::FontId::proportional(12.0),
                    pal.accent,
                );
                ui.add(egui::Label::new(egui::RichText::new(text).small()).wrap());
            });
        });
}

/// Which picture a view button carries. `Strips` and `FullWindow` show what pressing gives; the
/// two-way switches swap pictures to show how things are now.
#[derive(Clone, Copy, PartialEq)]
pub enum ViewIcon {
    /// Faders on their own.
    Strips,
    /// The window with its side bar.
    FullWindow,
    /// Channels are wrapped onto rows.
    Wrapped,
    /// Channels are in one row.
    OneRow,
    /// Volume jumps are avoided: a change is smooth.
    Smooth,
    /// Volumes jump to the fader.
    Jumps,
}

/// The switch between one row of channels and wrapped rows. `true` when pressed.
pub fn wrap_button(ui: &mut egui::Ui, pal: &crate::style::Palette, wrapped: bool) -> bool {
    let (icon, tip) = if wrapped {
        (
            ViewIcon::Wrapped,
            "Channels are wrapped onto rows. Click to put them in one row",
        )
    } else {
        (
            ViewIcon::OneRow,
            "Channels are in one row. Click to wrap them onto rows",
        )
    };
    view_button(ui, pal, icon, tip)
}

/// The switch for avoiding volume jumps. `true` when pressed.
pub fn jumps_button(ui: &mut egui::Ui, pal: &crate::style::Palette, avoiding: bool) -> bool {
    let (icon, tip) = if avoiding {
        (
            ViewIcon::Smooth,
            "Avoiding volume jumps: a fader does nothing until you move it to where the volume \
             already is. Click to let volumes jump",
        )
    } else {
        (
            ViewIcon::Jumps,
            "Volumes jump to the fader as soon as you move it. Click to avoid jumps",
        )
    };
    view_button(ui, pal, icon, tip)
}

/// A square button with one of the [`ViewIcon`]s; `tip` says what it does.
pub fn view_button(
    ui: &mut egui::Ui,
    pal: &crate::style::Palette,
    icon: ViewIcon,
    tip: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(32.0), egui::Sense::click());
    let name = match icon {
        ViewIcon::Strips => "Strips only",
        ViewIcon::FullWindow => "Full view",
        ViewIcon::Wrapped => "Wrapped onto rows",
        ViewIcon::OneRow => "One row",
        ViewIcon::Smooth => "Avoiding volume jumps",
        ViewIcon::Jumps => "Volumes jump to the fader",
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let fill = if resp.hovered() {
        pal.hover
    } else {
        pal.raised
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    let at = rect.center();
    let line = Stroke::new(1.5, pal.text);
    let p = ui.painter();
    match icon {
        ViewIcon::Strips => {
            for (x, handle) in [(-6.0, 3.0), (0.0, -3.0), (6.0, 1.0)] {
                p.vline(at.x + x, at.y - 8.0..=at.y + 8.0, line);
                let knob =
                    egui::Rect::from_center_size(at + egui::vec2(x, handle), egui::vec2(5.0, 3.0));
                p.rect_filled(knob, 1.0, pal.text);
            }
        }
        ViewIcon::Wrapped => {
            // Six channels in two rows of three.
            for x in [-7.0, 0.0, 7.0] {
                for y in [-5.0, 5.0] {
                    let strip =
                        egui::Rect::from_center_size(at + egui::vec2(x, y), egui::vec2(4.0, 8.0));
                    p.rect_filled(strip, 1.0, pal.text);
                }
            }
        }
        ViewIcon::OneRow => {
            // Three channels side by side.
            for x in [-7.0, 0.0, 7.0] {
                let strip =
                    egui::Rect::from_center_size(at + egui::vec2(x, 0.0), egui::vec2(4.0, 18.0));
                p.rect_filled(strip, 1.0, pal.text);
            }
        }
        ViewIcon::Smooth => {
            // A level easing from low to high.
            let points = [(-9.0, 6.0), (-1.0, 6.0), (1.0, -6.0), (9.0, -6.0)]
                .map(|(x, y)| at + egui::vec2(x, y));
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                points,
                false,
                egui::Color32::TRANSPARENT,
                Stroke::new(2.0, pal.text),
            ));
        }
        ViewIcon::Jumps => {
            // The same rise made in one step.
            let step = [(-9.0, 6.0), (0.0, 6.0), (0.0, -6.0), (9.0, -6.0)]
                .map(|(x, y)| at + egui::vec2(x, y));
            p.add(egui::Shape::line(step.to_vec(), Stroke::new(2.0, pal.text)));
        }
        ViewIcon::FullWindow => {
            let window = egui::Rect::from_center_size(at, egui::vec2(20.0, 16.0));
            p.rect_stroke(window, 2.0, line, egui::StrokeKind::Middle);
            p.vline(window.left() + 7.0, window.y_range(), line);
            for dy in [-3.0, 1.0] {
                p.hline(window.left() + 2.5..=window.left() + 4.5, at.y + dy, line);
            }
        }
    }
    resp.on_hover_text(tip).clicked()
}
