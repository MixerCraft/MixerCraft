//! The size of the mixer's strips, and the window showing nothing but the strips.

use super::*;

/// How small and how big the strips can be drawn, in percent.
pub(super) const ZOOM_RANGE: std::ops::RangeInclusive<f32> = 50.0..=200.0;
/// The column beside the strips that holds the button back to the full window.
const SIDE_W: f32 = 52.0;
/// The space between two strips.
pub(super) const GAP: f32 = 12.0;
/// Room around the strips, and for a scroll bar under or beside them.
const SPARE: egui::Vec2 = egui::vec2(34.0, 28.0);
/// The smallest the full window may be; see the window's own setting in `main.rs`.
const FULL_MIN: egui::Vec2 = egui::vec2(760.0, 480.0);

/// The strips-only window, and what to put back afterwards.
#[derive(Default)]
pub(super) struct StripsView {
    /// Showing only the strips.
    pub on: bool,
    /// The full window's size and whether it filled the screen.
    full: Option<(egui::Vec2, bool)>,
    /// The size this view was left at, to come back to.
    left_at: Option<egui::Vec2>,
    /// The height and strip size the window was last fitted to.
    fitted: Option<(f32, f32)>,
    /// The window still has to be given its size.
    fit: bool,
    /// Where the strips begin, down the window, as last drawn.
    pub top: f32,
    /// The height of one strip at its usual size, as last drawn (0 = not drawn yet).
    pub strip_h: f32,
    /// Frames to draw before trusting the strips' height, which takes one to even out.
    wait: u8,
    /// The height of all the strips as drawn, and of the space they had.
    #[cfg(test)]
    pub drawn: (f32, f32),
}

impl MixerCraft {
    /// The strips' size, as a multiple of the usual.
    pub(super) fn mixer_scale(&self) -> f32 {
        let percent = match self.store.get().general.mixer_zoom {
            0 => 100.0,
            p => p as f32,
        };
        percent.clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end()) / 100.0
    }

    pub(super) fn set_mixer_zoom(&mut self, percent: f32) {
        let percent = percent
            .clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end())
            .round() as u32;
        if percent != self.store.get().general.mixer_zoom {
            self.store.update(|p| p.general.mixer_zoom = percent);
        }
    }

    /// The − slider + and percentage at the right of the status bar. Laid out right to left.
    pub(super) fn zoom_control(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        let now = (self.mixer_scale() * 100.0).round();
        let mut percent = now;
        let tip = "Size of the mixer's strips. Click for 100%";
        if status_word(ui, &format!("{now:.0}%"), pal.text, 40.0)
            .on_hover_text(tip)
            .clicked()
        {
            percent = 100.0;
        }
        if step_button(ui, &pal, true) {
            percent = (now / 10.0).floor() * 10.0 + 10.0;
        }
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = 100.0;
            ui.spacing_mut().interact_size.y = 16.0;
            ui.visuals_mut().widgets.inactive.bg_fill = pal.faint;
            ui.add(
                egui::Slider::new(&mut percent, ZOOM_RANGE)
                    .show_value(false)
                    .step_by(5.0),
            );
        });
        if step_button(ui, &pal, false) {
            percent = (now / 10.0).ceil() * 10.0 - 10.0;
        }
        if percent != now {
            self.set_mixer_zoom(percent);
        }
    }

    /// Keep the strips-only window above other windows, or let it go behind them.
    fn stay_on_top(&self, ctx: &egui::Context, on: bool) {
        let level = if on {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
    }

    /// Shrink the window to the strips alone.
    pub(super) fn show_strips_only(&mut self, ctx: &egui::Context) {
        let (size, maximized) = ctx.input(|i| {
            let v = i.viewport();
            let size = v
                .inner_rect
                .map_or_else(|| i.content_rect().size(), |r| r.size());
            (size, v.maximized.unwrap_or(false))
        });
        self.strips.full = Some((size, maximized));
        self.strips.on = true;
        self.strips.fit = true;
        self.strips.strip_h = 0.0;
        self.strips.wait = 2;
        self.strips.fitted = None;
        self.page = Page::Mixer;
        if maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
            220.0, 200.0,
        )));
        // Pinned or not, as it was left the last time.
        self.stay_on_top(ctx, self.store.get().general.strips_on_top);
    }

    /// Put the full window back as it was.
    pub(super) fn show_full_window(&mut self, ctx: &egui::Context) {
        self.strips.left_at = Some(ctx.content_rect().size());
        self.strips.on = false;
        // The full window is never held on top.
        self.stay_on_top(ctx, false);
        let (size, maximized) = self
            .strips
            .full
            .take()
            .unwrap_or((egui::vec2(1420.0, 650.0), false));
        for command in [
            egui::ViewportCommand::MaxInnerSize(egui::Vec2::splat(100_000.0)),
            egui::ViewportCommand::MinInnerSize(FULL_MIN),
            egui::ViewportCommand::InnerSize(size),
            egui::ViewportCommand::Maximized(maximized),
        ] {
            ctx.send_viewport_cmd(command);
        }
    }

    /// Size the strips-only window so that nothing needs scrolling up and down: one row of strips,
    /// or with wrapping every row, unless the screen is too short for them. In one row the height is
    /// then fixed and only the width can be dragged; wrapped, it can be dragged both ways.
    fn fit_window(&mut self, ctx: &egui::Context) {
        if self.strips.wait > 0 || self.strips.strip_h <= 0.0 {
            self.strips.wait = self.strips.wait.saturating_sub(1);
            ctx.request_repaint();
            return;
        }
        let scale = self.mixer_scale();
        let wrap = self.store.get().general.wrap_mixer;
        let screen = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(egui::Vec2::splat(100_000.0));
        let count = self.engine.profile().groups.len().max(1);
        let wanted = match self.strips.left_at {
            Some(left) if self.strips.fit => left.x,
            _ if self.strips.fit => {
                let row = count as f32 * (STRIP_OUTER_W + GAP) - GAP;
                row * scale + SPARE.x + SIDE_W
            }
            _ => ctx.content_rect().width(),
        };
        let width = wanted.min(screen.x - 40.0).ceil();
        let rows = if wrap {
            let across = ((width - SIDE_W - 20.0) / scale + GAP) / (STRIP_OUTER_W + GAP);
            count.div_ceil((across.floor() as usize).max(1))
        } else {
            1
        };
        let strips = rows as f32 * (self.strips.strip_h + GAP) - GAP;
        let height = (self.strips.top + strips * scale + SPARE.y)
            .min(screen.y - 80.0)
            .ceil();
        // Wrapped, a window the person has dragged is left alone until the strips change size.
        let changed = self.strips.fitted.is_some_and(|(h, s)| {
            if wrap {
                (s - scale).abs() > 0.001
            } else {
                (h - height).abs() > 1.0
            }
        });
        if !(self.strips.fit || changed) {
            return;
        }
        let (min_h, max_h) = if wrap {
            (200.0, 100_000.0)
        } else {
            (height, height)
        };
        for command in [
            egui::ViewportCommand::MinInnerSize(egui::vec2(220.0, min_h)),
            egui::ViewportCommand::MaxInnerSize(egui::vec2(100_000.0, max_h)),
            egui::ViewportCommand::InnerSize(egui::vec2(width, height)),
        ] {
            ctx.send_viewport_cmd(command);
        }
        self.strips.fitted = Some((height, scale));
        self.strips.fit = false;
    }

    /// The window in the strips-only view.
    pub(super) fn strips_only_page(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        egui::Panel::right("strips_side")
            .exact_size(SIDE_W)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(pal.panel)
                    .inner_margin(egui::Margin::same(8)),
            )
            .show(ui, |ui| {
                let tip = "Full view: bring back the menu and the rest of MixerCraft";
                if view_button(ui, &pal, ViewIcon::FullWindow, tip) {
                    self.show_full_window(ui.ctx());
                }
                ui.add_space(6.0);
                let pinned = self.store.get().general.strips_on_top;
                if pin_button(ui, &pal, pinned) {
                    self.store.update(|p| p.general.strips_on_top = !pinned);
                    self.stay_on_top(ui.ctx(), !pinned);
                }
            });
        let mut frame = egui::Frame::central_panel(ui.style());
        frame.inner_margin = egui::Margin::same(10);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            self.problem_banner(ui);
            self.strips_area(ui);
        });
        if self.strips.on {
            self.fit_window(ui.ctx());
        }
    }
}

/// Small clickable words in the status bar, centred on its line whatever is beside them.
pub(super) fn status_word(
    ui: &mut egui::Ui,
    words: &str,
    color: egui::Color32,
    width: f32,
) -> egui::Response {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(words.to_string(), font, color);
    let size = egui::vec2(width.max(galley.size().x), 20.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
    let corner = rect.center() - galley.size() / 2.0;
    ui.painter().galley(corner, galley, color);
    resp
}

/// The round − or + beside the size slider.
fn step_button(ui: &mut egui::Ui, pal: &crate::style::Palette, plus: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::click());
    let name = if plus { "Bigger" } else { "Smaller" };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if resp.hovered() {
        ui.painter().circle_filled(rect.center(), 9.0, pal.hover);
    }
    let line = Stroke::new(1.5, pal.text);
    let c = rect.center();
    ui.painter().hline(c.x - 5.0..=c.x + 5.0, c.y, line);
    if plus {
        ui.painter().vline(c.x, c.y - 5.0..=c.y + 5.0, line);
    }
    resp.on_hover_text(name).clicked()
}

/// Which picture a view button carries: each shows what pressing it gives.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ViewIcon {
    /// Faders on their own.
    Strips,
    /// The window with its side bar.
    FullWindow,
}

/// A square button with one of the [`ViewIcon`]s; `tip` says what it does.
pub(super) fn view_button(
    ui: &mut egui::Ui,
    pal: &crate::style::Palette,
    icon: ViewIcon,
    tip: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(32.0), egui::Sense::click());
    let name = match icon {
        ViewIcon::Strips => "Strips only",
        ViewIcon::FullWindow => "Full view",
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

/// The drawing pin that holds the strips above other windows: filled in while it does.
fn pin_button(ui: &mut egui::Ui, pal: &crate::style::Palette, pinned: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(32.0), egui::Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, pinned, "Keep on top")
    });
    let fill = if pinned {
        pal.accent
    } else if resp.hovered() {
        pal.hover
    } else {
        pal.raised
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    let ink = if pinned {
        egui::Color32::WHITE
    } else {
        pal.text
    };
    let line = Stroke::new(1.5, ink);
    let c = rect.center();
    let at = |x: f32, y: f32| c + egui::vec2(x, y);
    // The head, the body narrowing below it, the lip and the point.
    let body = vec![at(-4.0, -8.0), at(4.0, -8.0), at(2.5, -2.0), at(-2.5, -2.0)];
    let inside = if pinned {
        ink
    } else {
        egui::Color32::TRANSPARENT
    };
    let p = ui.painter();
    p.add(egui::Shape::convex_polygon(body, inside, line));
    p.line_segment([at(-6.0, 0.5), at(6.0, 0.5)], Stroke::new(2.5, ink));
    p.line_segment([at(0.0, 1.0), at(0.0, 9.0)], line);
    let tip = if pinned {
        "Pinned on top. Click to let other windows cover it"
    } else {
        "Keep on top: stay in front of other windows"
    };
    resp.on_hover_text(tip).clicked()
}
