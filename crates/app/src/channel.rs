//! The widgets of a mixer channel: fader with a position indicator, segmented level meter, gain
//! knob and padlock. They only draw and report what the user did; the app decides what it means.

use crate::style::Palette;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use mixercraft_audio::Peaks;
use mixercraft_core::profile::KnobRole;

/// Width of the on-screen fader.
pub const FADER_W: f32 = 38.0;
/// Height of the on-screen fader.
pub const FADER_H: f32 = 190.0;
/// Width of the pair of level meters.
pub const METER_W: f32 = 18.0;
/// Height of the fader's handle.
const THUMB_H: f32 = 16.0;

/// Where on the track a value sits (the thumb's centre travels between these).
fn track_y(rect: Rect, value: f32) -> f32 {
    let top = rect.top() + THUMB_H / 2.0;
    let bottom = rect.bottom() - THUMB_H / 2.0;
    bottom + (top - bottom) * value.clamp(0.0, 1.0)
}

/// How far the mouse wheel moved a fader or knob this frame, as a part of its whole travel.
/// Only the control directly under the pointer hears it, and it takes the scroll for itself, so the
/// page behind stays where it is. (Ctrl and the wheel still resizes the strips.)
fn wheel(ui: &egui::Ui, resp: &egui::Response) -> f32 {
    if !resp.hovered() {
        return 0.0;
    }
    ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y)) / 1200.0
}

/// A vertical fader with a scale, a readout at the thumb, and (when known) a marker where the
/// physical fader on the controller is. Returns the new value if the user dragged or clicked.
pub fn fader(
    ui: &mut egui::Ui,
    id: egui::Id,
    value: f32,
    enabled: bool,
    hardware: Option<f32>,
    pal: &Palette,
) -> Option<f32> {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(FADER_W, FADER_H), Sense::hover());
    let resp = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let mut out = None;
    if enabled
        && (resp.dragged() || resp.clicked())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let top = rect.top() + THUMB_H / 2.0;
        let bottom = rect.bottom() - THUMB_H / 2.0;
        let v = ((bottom - p.y) / (bottom - top)).clamp(0.0, 1.0);
        out = Some(v);
    }
    if enabled && out.is_none() {
        let turned = wheel(ui, &resp);
        if turned != 0.0 {
            out = Some((value + turned).clamp(0.0, 1.0));
        }
    }
    let shown = out.unwrap_or(value);
    let p = ui.painter();
    let cx = rect.center().x;
    // Scale: a dot every 10%, a longer tick at 0, 50 and 100.
    for i in 0..=10 {
        let y = track_y(rect, i as f32 / 10.0);
        if i % 5 == 0 {
            p.line_segment(
                [Pos2::new(cx + 12.0, y), Pos2::new(cx + 18.0, y)],
                Stroke::new(1.5, pal.faint),
            );
        } else {
            p.circle_filled(Pos2::new(cx + 15.0, y), 1.2, pal.faint.gamma_multiply(0.7));
        }
    }
    // Groove, then a glowing fill that brightens towards the thumb.
    let track = Rect::from_center_size(
        Pos2::new(cx, rect.center().y),
        Vec2::new(8.0, rect.height() - THUMB_H),
    );
    p.rect_filled(track, 4.0, pal.sunken);
    p.rect_stroke(
        track,
        4.0,
        Stroke::new(1.0, pal.divider),
        egui::StrokeKind::Inside,
    );
    let ty = track_y(rect, shown);
    let tint = if enabled { pal.accent } else { pal.disabled };
    let fill = Rect::from_min_max(
        Pos2::new(track.left() + 1.5, ty),
        Pos2::new(track.right() - 1.5, track.bottom() - 1.5),
    );
    if enabled {
        p.rect_filled(fill.expand(3.5), 6.0, pal.accent.gamma_multiply(0.16));
    }
    vertical_gradient(p, fill, tint.gamma_multiply(0.45), tint);
    // Where the controller's own fader is.
    if let Some(h) = hardware {
        let y = track_y(rect, h);
        let c = if enabled { pal.good } else { pal.disabled };
        p.add(egui::Shape::convex_polygon(
            vec![
                Pos2::new(cx - 19.0, y - 5.0),
                Pos2::new(cx - 19.0, y + 5.0),
                Pos2::new(cx - 12.5, y),
            ],
            c,
            Stroke::NONE,
        ));
    }
    // Thumb: a rounded cap with a lit centre line and grip dots.
    let thumb = Rect::from_center_size(Pos2::new(cx, ty), Vec2::new(28.0, THUMB_H));
    let hot = enabled && (resp.hovered() || resp.dragged());
    if enabled {
        p.rect_filled(
            thumb.translate(Vec2::new(0.0, 2.0)).expand(1.0),
            7.0,
            Color32::from_black_alpha(70),
        );
    }
    p.rect(
        thumb,
        6.0,
        if !enabled {
            pal.control
        } else if hot {
            pal.hover
        } else {
            pal.raised.gamma_multiply(1.0)
        },
        Stroke::new(
            if hot { 2.0 } else { 1.5 },
            if enabled { pal.accent } else { pal.edge },
        ),
        egui::StrokeKind::Inside,
    );
    for dx in [-7.0, 7.0] {
        for dy in [-3.0, 3.0] {
            p.circle_filled(
                Pos2::new(cx + dx, ty + dy),
                1.1,
                if enabled { pal.muted } else { pal.disabled },
            );
        }
    }
    p.line_segment(
        [Pos2::new(cx - 4.0, ty), Pos2::new(cx + 4.0, ty)],
        Stroke::new(
            2.5,
            if enabled {
                pal.accent_text
            } else {
                pal.disabled
            },
        ),
    );
    if enabled && resp.double_clicked() {
        out = Some(0.0);
    }
    resp.on_hover_text(format!("{:.0}%", shown * 100.0));
    out
}

/// A rectangle filled with a vertical gradient (`bottom` at its foot, `top` at its head).
pub fn vertical_gradient(p: &egui::Painter, r: Rect, top: Color32, bottom: Color32) {
    if r.height() < 1.0 || r.width() < 1.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    let mix = |t: f32| bottom.lerp_to_gamma(top, t);
    let steps = 12;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let y = r.bottom() - t * r.height();
        let c = mix(t);
        mesh.colored_vertex(Pos2::new(r.left(), y), c);
        mesh.colored_vertex(Pos2::new(r.right(), y), c);
    }
    for i in 0..steps as u32 {
        let k = i * 2;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Slim segmented level meters with a peak-hold marker on each: two side by side for left and
/// right, or one in the middle for a mono source. Both take the same room. The bars rise at once and fall smoothly, so they stay readable between audio polls.
pub fn level_meter(ui: &mut egui::Ui, id: egui::Id, peaks: Peaks, active: bool, pal: &Palette) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(METER_W, FADER_H), Sense::hover());
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    let bar_w = (METER_W - 2.0) / 2.0;
    let mut moving = false;
    let bars = if peaks.mono { 1 } else { 2 };
    let first = rect.left()
        + if peaks.mono {
            (METER_W - bar_w) / 2.0
        } else {
            0.0
        };
    for (ch, level) in peaks.sides.into_iter().take(bars).enumerate() {
        let level = if active { level.clamp(0.0, 1.0) } else { 0.0 };
        // Smoothed level and peak hold, remembered between frames.
        let (mut shown, mut hold): (f32, f32) =
            ui.data(|d| d.get_temp(id.with(ch))).unwrap_or((0.0, 0.0));
        shown = if level >= shown {
            level
        } else {
            (shown - dt * 1.6).max(level)
        };
        hold = shown.max(hold - dt * 0.35);
        ui.data_mut(|d| d.insert_temp(id.with(ch), (shown, hold)));
        moving |= hold > 0.0;
        let x0 = first + ch as f32 * (bar_w + 2.0);
        draw_bar(
            ui,
            Rect::from_min_size(Pos2::new(x0, rect.top()), Vec2::new(bar_w, rect.height())),
            shown,
            hold,
            active,
            pal,
        );
    }
    if moving {
        ui.ctx().request_repaint();
    }
    resp.on_hover_text(if peaks.mono {
        "Level"
    } else {
        "Level, left and right"
    });
}

/// The extra height a strip leaves above its fader for the lamp.
pub const LAMP_ROOM: f32 = 14.0;

/// A small lamp, like an LED on a mixing desk, above the fader in the gap under the name. `row` is
/// where the fader was drawn, in a strip `width` wide whose fader and meter take `total` of it. The
/// lamp takes no room of its own, so strips with and without one stay level.
pub fn lamp(ui: &mut egui::Ui, row: Rect, width: f32, total: f32, lit: bool, pal: &Palette) {
    let x = row.left() + (width - total) / 2.0 + FADER_W / 2.0;
    let c = Pos2::new(x, row.top() - 11.0);
    let p = ui.painter();
    let glass = if lit {
        // The glow around a lit bulb, fading outwards.
        for (radius, strength) in [(9.0, 0.10), (7.5, 0.20), (6.2, 0.32)] {
            p.circle_filled(c, radius, pal.good.gamma_multiply(strength));
        }
        pal.good
    } else {
        pal.good.lerp_to_gamma(Color32::from_gray(20), 0.78)
    };
    // The metal collar, the dome, and the light catching its top.
    p.circle_filled(c, 5.2, Color32::from_gray(20));
    p.circle_stroke(c, 5.2, Stroke::new(1.0, Color32::from_gray(120)));
    p.circle_filled(c, 3.8, glass);
    if lit {
        p.circle_filled(c, 2.1, pal.good.lerp_to_gamma(Color32::WHITE, 0.55));
    }
    let shine = if lit { 230 } else { 80 };
    p.circle_filled(
        c + Vec2::new(-1.2, -1.4),
        1.0,
        Color32::from_white_alpha(shine),
    );
    let area = Rect::from_center_size(c, Vec2::splat(14.0));
    ui.interact(area, ui.scope_id().with(("lamp", x as i32)), Sense::hover())
        .on_hover_text(if lit {
            "Speaking or active now"
        } else {
            "Quiet"
        });
}

/// One vertical level bar with its peak-hold mark.
fn draw_bar(ui: &egui::Ui, rect: Rect, level: f32, hold: f32, active: bool, pal: &Palette) {
    let p = ui.painter();
    p.rect_filled(rect, 3.0, pal.sunken);
    // The meter's colour depends on how loud, not on how much is lit: green, then amber, then red.
    let colour_at = |frac: f32| -> Color32 {
        if frac < 0.68 {
            pal.good
                .lerp_to_gamma(pal.warn, (frac / 0.68).powi(3) * 0.35)
        } else if frac < 0.88 {
            pal.good
                .lerp_to_gamma(pal.warn, 0.35)
                .lerp_to_gamma(pal.warn, (frac - 0.68) / 0.20)
        } else {
            pal.warn
                .lerp_to_gamma(pal.bad, ((frac - 0.88) / 0.12).min(1.0))
        }
    };
    let inner = rect.shrink(1.0);
    let level = if active { level.clamp(0.0, 1.0) } else { 0.0 };
    if level > 0.003 {
        let mut mesh = egui::Mesh::default();
        let steps = 20;
        for i in 0..=steps {
            let t = i as f32 / steps as f32 * level;
            let y = inner.bottom() - t * inner.height();
            let c = colour_at(t);
            mesh.colored_vertex(Pos2::new(inner.left(), y), c);
            mesh.colored_vertex(Pos2::new(inner.right(), y), c);
        }
        for i in 0..steps as u32 {
            let k = i * 2;
            mesh.add_triangle(k, k + 1, k + 2);
            mesh.add_triangle(k + 1, k + 3, k + 2);
        }
        p.add(egui::Shape::mesh(mesh));
    }
    if active && hold > 0.02 {
        let y = inner.bottom() - inner.height() * hold.clamp(0.0, 1.0);
        p.line_segment(
            [Pos2::new(inner.left(), y), Pos2::new(inner.right(), y)],
            Stroke::new(1.5, colour_at(hold).gamma_multiply(1.0)),
        );
    }
}

/// How a knob looks and behaves.
pub struct Knob<'a> {
    /// Diameter.
    pub size: f32,
    /// Lowest value.
    pub min: f32,
    /// Where double-clicking puts it, if it has a resting place.
    pub default: Option<f32>,
    /// Colour of the arc.
    pub tint: Color32,
    pub hover: &'a str,
    /// For a knob with no number beside it: puts its value into words. Such a knob keeps those
    /// words up while it is turned (in place of `hover`), and turns in finer steps.
    pub reading: Option<&'a dyn Fn(f32) -> String>,
}

/// A small rotary knob (drag up/down, scroll). Returns the new value 0..=1.
pub fn knob(
    ui: &mut egui::Ui,
    id: egui::Id,
    value: f32,
    look: Knob<'_>,
    pal: &Palette,
) -> Option<f32> {
    let Knob {
        size,
        min,
        default,
        tint,
        hover,
        reading,
    } = look;
    let fine = reading.is_some();
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let mut out = None;
    if resp.dragged() {
        let dy = -resp.drag_delta().y;
        // How far the pointer travels from one end of the knob to the other.
        let travel = if fine { 200.0 } else { 120.0 };
        out = Some((value + dy / travel).clamp(min, 1.0));
    }
    if resp.double_clicked() {
        out = default;
    }
    let turned = wheel(ui, &resp);
    if turned != 0.0 {
        let step = if fine { turned / 2.0 } else { turned };
        out = Some((value + step).clamp(min, 1.0));
    }
    let shown = out.unwrap_or(value);
    let c = rect.center();
    let r = size / 2.0 - 3.0;
    let p = ui.painter();
    // Arc from -135° to +135° (clockwise from "up" being 0).
    let arc = |from: f32, to: f32| -> Vec<Pos2> {
        let steps = 28;
        (0..=steps)
            .map(|i| {
                let t = from + (to - from) * i as f32 / steps as f32;
                let a = t.to_radians() - std::f32::consts::FRAC_PI_2;
                c + Vec2::new(a.cos(), a.sin()) * (r + 1.0)
            })
            .collect()
    };
    p.add(egui::Shape::line(
        arc(-135.0, 135.0),
        Stroke::new(3.0, pal.sunken),
    ));
    let frac = ((shown - min) / (1.0 - min)).clamp(0.0, 1.0);
    let end = -135.0 + 270.0 * frac;
    if frac > 0.0 {
        p.add(egui::Shape::line(arc(-135.0, end), Stroke::new(3.0, tint)));
    }
    p.circle(
        c,
        r - size * 0.15,
        if resp.hovered() {
            pal.hover
        } else {
            pal.raised
        },
        Stroke::new(1.0, pal.edge),
    );
    let a = end.to_radians() - std::f32::consts::FRAC_PI_2;
    let dir = Vec2::new(a.cos(), a.sin());
    p.line_segment(
        [c + dir * (r * 0.14), c + dir * (r - size * 0.15)],
        Stroke::new(2.0, pal.text),
    );
    match reading {
        // Shown at once, and kept up through scrolling and dragging, which would hide a plain tooltip.
        Some(words) if resp.hovered() || resp.dragged() => resp.show_tooltip_text(words(shown)),
        Some(_) => {}
        None => {
            resp.on_hover_text(hover);
        }
    }
    out
}

/// A light's colour knobs (temperature, hue, saturation: those it has) in a row, as tall as the gain
/// knob's row so cards of both kinds line up. Returns the knob that was turned and where to.
pub fn light_knobs(
    ui: &mut egui::Ui,
    id: egui::Id,
    width: f32,
    knobs: &[(KnobRole, f32)],
    pal: &Palette,
) -> Option<(KnobRole, f32)> {
    const SIZE: f32 = 30.0;
    const CELL: f32 = 34.0;
    const GAP: f32 = 4.0;
    let mut turned = None;
    ui.allocate_ui(egui::vec2(width, 44.0), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let total = knobs.len() as f32 * (CELL + GAP) - GAP;
            ui.add_space(((width - total) / 2.0).max(0.0));
            for &(role, value) in knobs {
                ui.allocate_ui(egui::vec2(CELL, 44.0), |ui| {
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let (short, tint) = match role {
                            // Warm at the bottom of its travel, cool at the top.
                            KnobRole::Temperature => (
                                "Temp",
                                Color32::from_rgb(255, 160, 60)
                                    .lerp_to_gamma(Color32::from_rgb(150, 205, 255), value),
                            ),
                            KnobRole::Hue => (
                                "Hue",
                                egui::ecolor::Hsva::new(value.min(0.999), 0.85, 1.0, 1.0).into(),
                            ),
                            _ => ("Sat", pal.accent),
                        };
                        let reading = |v: f32| match role {
                            KnobRole::Temperature => {
                                format!("Temperature: {:.0}% (warm to cool)", v * 100.0)
                            }
                            KnobRole::Hue => format!("Hue: {:.0}°", v * 360.0),
                            _ => format!("Saturation: {:.0}%", v * 100.0),
                        };
                        let look = Knob {
                            size: SIZE,
                            min: 0.0,
                            default: None,
                            tint,
                            hover: "",
                            reading: Some(&reading),
                        };
                        if let Some(v) = knob(ui, id.with(short), value, look, pal) {
                            turned = Some((role, v));
                        }
                        ui.label(egui::RichText::new(short).size(10.0).color(pal.muted));
                    });
                });
            }
        });
    });
    turned
}

/// A padlock button. Returns true when clicked.
pub fn lock_button(
    ui: &mut egui::Ui,
    locked: bool,
    size: Vec2,
    lit: Color32,
    pal: &Palette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if locked {
        lit
    } else if resp.hovered() {
        pal.hover
    } else {
        pal.control
    };
    // Dark ink on a light colour, light ink on a dark one.
    let lum = 0.299 * f32::from(lit.r()) + 0.587 * f32::from(lit.g()) + 0.114 * f32::from(lit.b());
    let ink = if !locked {
        pal.text
    } else if lum > 150.0 {
        Color32::from_gray(30)
    } else {
        Color32::WHITE
    };
    let p = ui.painter();
    p.rect(
        rect,
        f32::from(pal.radius),
        fill,
        Stroke::new(1.0, if locked { lit } else { pal.edge }),
        egui::StrokeKind::Inside,
    );
    let c = rect.center();
    let body = Rect::from_center_size(c + Vec2::new(0.0, 3.0), Vec2::new(11.0, 8.0));
    p.rect_filled(body, 1.5, ink);
    // Shackle: closed when locked, lifted and open on one side when not.
    let (l, r) = (body.left() + 2.0, body.right() - 2.0);
    let top = body.top() - 6.0;
    let mut pts = vec![Pos2::new(l, body.top())];
    pts.push(Pos2::new(l, top + 2.0));
    pts.push(Pos2::new(l + 1.5, top));
    pts.push(Pos2::new(r - 1.5, top));
    pts.push(Pos2::new(r, top + 2.0));
    if locked {
        pts.push(Pos2::new(r, body.top()));
    } else {
        pts.push(Pos2::new(r, top + 4.0));
    }
    p.add(egui::Shape::line(pts, Stroke::new(1.8, ink)));
    resp.on_hover_text(if locked {
        "Locked: what this channel controls can't be changed. Click to unlock"
    } else {
        "Lock this channel so it can't be re-assigned"
    })
    .clicked()
}

/// A gear, drawn with strokes (also the Settings icon of the side rail).
pub fn gear(p: &egui::Painter, c: Pos2, r: f32, colour: Color32) {
    let ink = Stroke::new(r * 0.26, colour);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let d = Vec2::new(a.cos(), a.sin());
        p.line_segment([c + d * (r * 0.62), c + d * r], ink);
    }
    p.circle_stroke(c, r * 0.6, Stroke::new(r * 0.22, colour));
    p.circle_filled(c, r * 0.2, colour);
}

/// A small gear: opens a channel's settings.
pub fn cog_button(ui: &mut egui::Ui, size: Vec2, hover: &str, pal: &Palette) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if resp.hovered() {
        pal.hover
    } else {
        pal.control
    };
    let p = ui.painter();
    p.rect(
        rect,
        f32::from(pal.radius),
        fill,
        Stroke::new(1.0, pal.edge),
        egui::StrokeKind::Inside,
    );
    gear(
        p,
        rect.center(),
        8.0,
        if resp.hovered() {
            pal.accent_text
        } else {
            pal.text
        },
    );
    resp.on_hover_text(hover).clicked()
}

/// The icons of the side rail, drawn as strokes so they take the theme's colours.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Mixer,
    Profiles,
    Store,
    Buttons,
    Plugins,
    Settings,
}

/// Draw one of the small painted symbols used on buttons and in the navigation bar.
pub fn glyph(p: &egui::Painter, g: Glyph, c: Pos2, colour: Color32) {
    let st = Stroke::new(1.7, colour);
    let pt = |x: f32, y: f32| c + Vec2::new(x, y);
    match g {
        Glyph::Mixer => {
            for (x, y) in [(-7.0, -2.0), (0.0, 3.5), (7.0, -4.5)] {
                p.line_segment([pt(x, -9.0), pt(x, 9.0)], st);
                p.rect_filled(
                    Rect::from_center_size(pt(x, y), Vec2::new(6.5, 4.0)),
                    1.5,
                    colour,
                );
            }
        }
        Glyph::Profiles => {
            p.rect_stroke(
                Rect::from_min_max(pt(-6.0, -9.0), pt(9.0, 4.0)),
                3.0,
                Stroke::new(1.2, colour.gamma_multiply(0.55)),
                egui::StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_min_max(pt(-9.0, -5.0), pt(6.0, 9.0)),
                3.0,
                st,
                egui::StrokeKind::Inside,
            );
            p.line_segment([pt(-5.0, 1.0), pt(2.0, 1.0)], Stroke::new(1.4, colour));
            p.line_segment([pt(-5.0, 5.0), pt(0.0, 5.0)], Stroke::new(1.4, colour));
        }
        Glyph::Store => {
            // An arrow dropping into a tray: something to download.
            p.line_segment([pt(0.0, -9.0), pt(0.0, 3.0)], st);
            p.add(egui::Shape::line(
                vec![pt(-4.5, -1.5), pt(0.0, 3.0), pt(4.5, -1.5)],
                st,
            ));
            p.add(egui::Shape::line(
                vec![pt(-8.0, 3.0), pt(-8.0, 8.5), pt(8.0, 8.5), pt(8.0, 3.0)],
                st,
            ));
        }
        Glyph::Buttons => {
            for (x, y, on) in [
                (-5.0, -5.0, true),
                (5.0, -5.0, false),
                (-5.0, 5.0, false),
                (5.0, 5.0, true),
            ] {
                let r = Rect::from_center_size(pt(x, y), Vec2::splat(8.0));
                if on {
                    p.rect_filled(r, 2.5, colour);
                } else {
                    p.rect_stroke(r, 2.5, st, egui::StrokeKind::Inside);
                }
            }
        }
        Glyph::Plugins => {
            p.rect_stroke(
                Rect::from_min_max(pt(-7.0, -3.0), pt(7.0, 5.0)),
                3.0,
                st,
                egui::StrokeKind::Inside,
            );
            p.line_segment([pt(-3.5, -3.0), pt(-3.5, -9.0)], st);
            p.line_segment([pt(3.5, -3.0), pt(3.5, -9.0)], st);
            p.line_segment([pt(0.0, 5.0), pt(0.0, 9.5)], st);
        }
        Glyph::Settings => gear(p, c, 9.5, colour),
    }
}

/// The light along the top of a channel strip: the channel's state, or black when it has none.
pub fn state_light(ui: &egui::Ui, card: Rect, state: Option<Color32>) {
    let bar = Rect::from_min_max(
        Pos2::new(card.left() + 18.0, card.top() + 1.0),
        Pos2::new(card.right() - 18.0, card.top() + 4.0),
    );
    let colour = state.unwrap_or(Color32::BLACK);
    ui.painter().rect_filled(bar, 2.0, colour);
    if state.is_some() {
        ui.painter().rect_filled(
            bar.expand2(egui::vec2(0.0, 3.0)),
            4.0,
            colour.gamma_multiply(0.14),
        );
    }
}

/// What a mute button switches.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MuteKind {
    /// Sound: a speaker, struck through and lit red while muted.
    Sound,
    /// A light: a bulb, lit in the given colour while the light is on.
    Light(Color32),
    /// A monitor: a screen, lit in the given colour while it is not dimmed.
    Screen(Color32),
}

/// A monitor on its stand: the glass is filled while it is at its usual brightness.
fn screen(p: &egui::Painter, c: Pos2, on: bool, ink: Color32) {
    let glass = Rect::from_center_size(c + Vec2::new(0.0, -2.0), Vec2::new(14.0, 10.0));
    p.rect_stroke(glass, 2.0, Stroke::new(1.6, ink), egui::StrokeKind::Inside);
    if on {
        p.rect_filled(glass.shrink(3.0), 0.5, ink);
    }
    let foot = glass.bottom() + 3.0;
    p.line_segment(
        [Pos2::new(c.x, glass.bottom()), Pos2::new(c.x, foot)],
        Stroke::new(1.6, ink),
    );
    p.line_segment(
        [Pos2::new(c.x - 4.0, foot), Pos2::new(c.x + 4.0, foot)],
        Stroke::new(1.6, ink),
    );
}

/// The Solo button: an S, filled with `lit` while this channel is the one being heard.
pub fn solo_button(
    ui: &mut egui::Ui,
    soloed: bool,
    enabled: bool,
    size: Vec2,
    lit: Color32,
    pal: &Palette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hot = enabled && resp.hovered();
    let fill = if soloed {
        lit
    } else if hot {
        pal.hover
    } else {
        pal.control
    };
    let ink = match (soloed, enabled) {
        // Dark ink on a light colour, light ink on a dark one.
        (true, _) if luminance(lit) > 150.0 => Color32::from_gray(30),
        (true, _) => Color32::WHITE,
        (false, true) => pal.text,
        (false, false) => pal.disabled,
    };
    let p = ui.painter();
    p.rect(
        rect,
        f32::from(pal.radius),
        fill,
        Stroke::new(1.0, if soloed { lit } else { pal.edge }),
        egui::StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "S",
        egui::FontId::proportional(14.0),
        ink,
    );
    resp.on_hover_text(if soloed {
        "Soloed: click to bring the others back"
    } else {
        "Solo: hear only this"
    })
    .clicked()
        && enabled
}

/// The mute button (for a light, its on/off switch), lit like a backlit key.
pub fn mute_button(
    ui: &mut egui::Ui,
    muted: bool,
    enabled: bool,
    kind: MuteKind,
    size: Vec2,
    pal: &Palette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hot = enabled && resp.hovered();
    let p = ui.painter();
    // A screen's key is flat and square-cornered like the lock beside it; the others glow.
    let flat = matches!(kind, MuteKind::Screen(_));
    let radius = if flat {
        f32::from(pal.radius)
    } else {
        f32::from(pal.radius).max(6.0)
    };
    // Red while sound is muted; the light's colour while a light is on.
    let lit = match kind {
        MuteKind::Sound => muted.then_some(pal.bad),
        MuteKind::Light(colour) | MuteKind::Screen(colour) => (!muted).then_some(colour),
    }
    .filter(|_| enabled);
    if let Some(colour) = lit.filter(|_| flat) {
        p.rect(
            rect,
            radius,
            colour,
            Stroke::new(1.0, colour),
            egui::StrokeKind::Inside,
        );
    } else if let Some(colour) = lit {
        // Glow, then the lit key with a bright top edge.
        p.rect_filled(rect.expand(4.0), radius + 4.0, colour.gamma_multiply(0.18));
        p.rect_filled(rect.expand(2.0), radius + 2.0, colour.gamma_multiply(0.22));
        p.rect_filled(
            rect,
            radius,
            colour.lerp_to_gamma(Color32::WHITE, if hot { 0.12 } else { 0.0 }),
        );
        let top = Rect::from_min_max(
            rect.min + Vec2::new(radius * 0.6, 1.5),
            Pos2::new(rect.max.x - radius * 0.6, rect.min.y + 3.0),
        );
        p.rect_filled(top, 1.0, Color32::WHITE.gamma_multiply(0.35));
    } else {
        p.rect(
            rect,
            radius,
            if hot { pal.hover } else { pal.control },
            Stroke::new(1.0, pal.edge),
            egui::StrokeKind::Inside,
        );
    }
    let ink = match lit {
        _ if !enabled => pal.disabled,
        // Dark ink on a light colour, light ink on a dark one.
        Some(c) if luminance(c) > 150.0 => Color32::from_gray(30),
        Some(_) => Color32::WHITE,
        None => pal.muted,
    };
    match kind {
        MuteKind::Sound => {
            // The key's own colour, which parts the line from the speaker.
            let back = lit.unwrap_or(pal.control);
            speaker(p, rect.center(), muted && enabled, ink, back);
        }
        MuteKind::Light(_) => bulb(p, rect.center(), !muted && enabled, ink),
        MuteKind::Screen(_) => screen(p, rect.center(), !muted && enabled, ink),
    }
    let resp = if enabled {
        resp
    } else {
        resp.on_hover_cursor(egui::CursorIcon::NotAllowed)
    };
    resp.on_hover_text(match (kind, muted) {
        (MuteKind::Sound, true) => "Muted: click to unmute",
        (MuteKind::Sound, false) => "Mute",
        (MuteKind::Light(_), true) => "Off: click to turn on",
        (MuteKind::Light(_), false) => "On: click to turn off",
        (MuteKind::Screen(_), true) => "Dimmed: click to restore the brightness",
        (MuteKind::Screen(_), false) => "Click to dim this screen",
    })
    .clicked()
        && enabled
}

/// How light a colour looks, 0..255.
fn luminance(c: Color32) -> f32 {
    0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())
}

/// A speaker with sound waves, or centred with a short line through it.
fn speaker(p: &egui::Painter, c: Pos2, muted: bool, ink: Color32, back: Color32) {
    // Without the waves the speaker is narrower, so it moves across to stay central.
    let c = if muted { c + Vec2::new(4.0, 0.0) } else { c };
    let pt = |x: f32, y: f32| c + Vec2::new(x, y);
    p.rect_filled(Rect::from_min_max(pt(-8.0, -3.0), pt(-4.0, 3.0)), 0.5, ink);
    p.add(egui::Shape::convex_polygon(
        vec![pt(-5.0, -3.0), pt(0.0, -7.0), pt(0.0, 7.0), pt(-5.0, 3.0)],
        ink,
        Stroke::NONE,
    ));
    if muted {
        let ends = [pt(-8.5, -4.5), pt(0.5, 4.5)];
        p.line_segment(ends, Stroke::new(3.6, back));
        p.line_segment(ends, Stroke::new(1.4, ink));
        for end in ends {
            p.circle_filled(end, 0.7, ink);
        }
    } else {
        let line = Stroke::new(1.5, ink);
        for r in [4.0, 7.5] {
            let arc: Vec<Pos2> = (-4..=4)
                .map(|i| {
                    let a = i as f32 * 0.22;
                    pt(0.5 + r * a.cos(), r * a.sin())
                })
                .collect();
            p.add(egui::Shape::line(arc, line));
        }
    }
}

/// A light bulb: filled with rays while on, an outline while off.
fn bulb(p: &egui::Painter, c: Pos2, on: bool, ink: Color32) {
    let pt = |x: f32, y: f32| c + Vec2::new(x, y);
    let glass = pt(0.0, -2.0);
    let line = Stroke::new(1.6, ink);
    if on {
        p.circle_filled(glass, 5.0, ink);
        for (x, y) in [
            (-1.0, 0.0),
            (-0.7, -0.7),
            (0.0, -1.0),
            (0.7, -0.7),
            (1.0, 0.0),
        ] {
            let d = Vec2::new(x, y);
            p.line_segment([glass + d * 6.8, glass + d * 9.2], Stroke::new(1.3, ink));
        }
    } else {
        p.circle_stroke(glass, 5.0, line);
    }
    p.line_segment([pt(-2.5, 5.0), pt(2.5, 5.0)], line);
    p.line_segment([pt(-1.8, 7.8), pt(1.8, 7.8)], line);
}
