//! The Buttons page: a list of the spare buttons, and a screen for editing one of them.
//!
//! The list shows what each button does at a glance. The editor shows one gesture's steps in the
//! order they run, and a chooser with the kinds of step down its left side.

use super::*;
use mixercraft_core::action::{MAX_ACTIONS, MAX_WAIT_MS};

/// What is open on the Buttons page.
#[derive(Default)]
pub(super) struct ButtonEditor {
    /// The settings key of the button being edited; `None` shows the list of buttons.
    pub(super) button: Option<String>,
    /// The step chooser, while it is open: the row it fills.
    pub(super) choosing: Option<usize>,
    /// The kind of step picked on the left of the chooser.
    pub(super) category: usize,
    /// What has been typed to search the chooser.
    search: String,
    /// The list of buttons is being put in order.
    pub(super) reordering: bool,
}

/// The button being dragged to another place in the list: its position now.
struct DraggedButton(usize);

/// Six dots: the sign that something can be dragged.
fn grip(painter: &egui::Painter, left: egui::Pos2, colour: egui::Color32) {
    for x in [3.0, 9.0] {
        for y in [-6.0, 0.0, 6.0] {
            painter.circle_filled(left + egui::vec2(x, y), 1.6, colour);
        }
    }
}

/// One spare button of the loaded profile.
struct Spare {
    /// The settings key, `<profile id>|<control id>`.
    key: String,
    /// What the profile calls it.
    name: String,
    /// Its index among the profile's controls.
    control: usize,
}

/// Something the user asked for while a step was being drawn. It is done after the whole list has
/// been drawn, so that the list doesn't change underneath the drawing.
enum StepEdit {
    Change(usize),
    Remove(usize),
    MoveUp(usize),
    MoveDown(usize),
}

impl MixerCraft {
    /// The loaded profile's spare buttons.
    fn spare_buttons(&self) -> Vec<Spare> {
        let profile = self.engine.profile();
        let mut buttons = profile.generic_buttons();
        // The user's own order; buttons it doesn't name follow in the profile's order.
        if let Some(order) = self.store.get().mixer.button_order.get(&profile.id) {
            buttons.sort_by_key(|i| {
                let id = &profile.controls[*i].id;
                order.iter().position(|o| o == id).unwrap_or(order.len())
            });
        }
        buttons
            .into_iter()
            .map(|i| Spare {
                key: format!("{}|{}", profile.id, profile.controls[i].id),
                name: profile.controls[i].name.clone(),
                control: i,
            })
            .collect()
    }

    /// Move the button at `from` in the list so that it sits before what is now at `to`
    /// (`to` = the number of buttons puts it at the end), and remember the order.
    pub(super) fn move_button(&mut self, from: usize, to: usize) {
        let profile = self.engine.profile();
        let id = profile.id.clone();
        let mut order: Vec<String> = self
            .spare_buttons()
            .iter()
            .map(|b| profile.controls[b.control].id.clone())
            .collect();
        if from >= order.len() || to > order.len() || to == from || to == from + 1 {
            return;
        }
        let moved = order.remove(from);
        order.insert(if to > from { to - 1 } else { to }, moved);
        self.store.update(|p| {
            p.mixer.button_order.insert(id, order);
        });
    }

    /// The user's own name for a button, or the profile's.
    fn button_name(&self, spare: &Spare) -> String {
        self.store
            .get()
            .mixer
            .button_names
            .get(&spare.key)
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(&spare.name)
            .clone()
    }

    /// One line saying what a list of steps does, such as "Mute / unmute: Discord → Wait 1 s".
    fn summary(&self, key: &str) -> Option<String> {
        let steps: Vec<String> = self
            .button_actions(key)
            .iter()
            .filter(|a| **a != Action::None)
            .map(|a| self.action_entry(a).label)
            .collect();
        (!steps.is_empty()).then(|| steps.join("  →  "))
    }

    /// Draw the Buttons page: the editor when a button is open, otherwise the list.
    pub(super) fn buttons_page(&mut self, ui: &mut egui::Ui) {
        if self.profiles.is_empty() {
            ui.heading("Buttons");
            ui.separator();
            self.no_profile_prompt(ui);
            return;
        }
        let buttons = self.spare_buttons();
        let open = self
            .button_editor
            .button
            .as_ref()
            .and_then(|key| buttons.iter().find(|b| b.key == *key));
        match open {
            Some(spare) => self.button_screen(ui, spare),
            None => {
                // The open button belongs to a profile that is no longer loaded.
                self.button_editor.button = None;
                self.button_list(ui, &buttons);
            }
        }
    }

    /// Open the editor for a button.
    pub(super) fn open_button(&mut self, key: String) {
        // The lists a step can choose from, as they are now.
        self.windows = crate::windows_list::programs();
        self.monitors.rescan();
        self.button_editor = ButtonEditor {
            button: Some(key),
            ..ButtonEditor::default()
        };
    }

    /// The list of buttons, one card each, and the press timings.
    fn button_list(&mut self, ui: &mut egui::Ui, buttons: &[Spare]) {
        let pal = self.style.palette.clone();
        let reordering = self.button_editor.reordering;
        ui.horizontal(|ui| {
            ui.heading("Buttons");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = if reordering { "Done" } else { "Edit order" };
                if buttons.len() > 1 && ui.button(text).clicked() {
                    self.button_editor.reordering = !reordering;
                }
                let id = self.engine.profile().id.clone();
                if reordering
                    && self.store.get().mixer.button_order.contains_key(&id)
                    && ui
                        .button("Reset order")
                        .on_hover_text("Go back to the order the profile lists them in")
                        .clicked()
                {
                    self.store.update(|p| {
                        p.mixer.button_order.remove(&id);
                    });
                }
            });
        });
        let help = if reordering {
            "Drag a button to where you want it, or use the arrows. Click Done when you're finished."
        } else {
            "Buttons this profile doesn't use for mute, assign or run. Choose one to set what it does; its light comes on while it has something to do."
        };
        ui.label(RichText::new(help).color(pal.muted));
        self.press_timings(ui);
        ui.separator();
        if buttons.is_empty() {
            ui.label("This profile has no spare buttons.");
            return;
        }
        if reordering {
            self.button_order_list(ui, buttons);
            return;
        }
        let mut open: Option<String> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for spare in buttons {
                // One line for the plain press and one for each added gesture that does something.
                let mut lines: Vec<(String, String)> = Vec::new();
                let gestures = self.button_gestures(&spare.key);
                if let Some(text) = self.summary(&spare.key) {
                    let label = if gestures.is_empty() {
                        "Press"
                    } else {
                        "Press once"
                    };
                    lines.push((label.into(), text));
                }
                for g in &gestures {
                    if let Some(text) = self.summary(&format!("{}{}", spare.key, g.suffix())) {
                        lines.push((g.label(), text));
                    }
                }
                egui::Frame::new()
                    .fill(pal.raised)
                    .stroke(Stroke::new(1.0, pal.divider))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            // A fixed-width column, so the buttons and summaries line up.
                            ui.allocate_ui_with_layout(
                                egui::vec2(150.0, 28.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_width(150.0);
                                    let name = RichText::new(self.button_name(spare)).strong();
                                    ui.add(egui::Label::new(name).truncate());
                                },
                            );
                            if ui.button("Edit").clicked() {
                                open = Some(spare.key.clone());
                            }
                            if lines.is_empty() {
                                ui.label(RichText::new("Does nothing yet").color(pal.faint));
                            }
                            ui.vertical(|ui| {
                                for (gesture, text) in &lines {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(gesture).small().color(pal.muted));
                                        ui.add(egui::Label::new(text).truncate());
                                    });
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });
        if let Some(key) = open {
            self.open_button(key);
        }
    }

    /// The list while it is being put in order: one short card each, to drag or nudge.
    fn button_order_list(&mut self, ui: &mut egui::Ui, buttons: &[Spare]) {
        let pal = self.style.palette.clone();
        let mut moved: Option<(usize, usize)> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let dragged = egui::DragAndDrop::payload::<DraggedButton>(ui.ctx());
                // Dragging near the top or bottom scrolls a list too long for the window.
                if let (Some(_), Some(at)) = (&dragged, ui.ctx().pointer_interact_pos()) {
                    let view = ui.clip_rect();
                    let step = if at.y < view.top() + 30.0 {
                        8.0
                    } else if at.y > view.bottom() - 30.0 {
                        -8.0
                    } else {
                        0.0
                    };
                    if step != 0.0 {
                        ui.scroll_with_delta(egui::vec2(0.0, step));
                        ui.ctx().request_repaint();
                    }
                }
                for (n, spare) in buttons.iter().enumerate() {
                    let held = dragged.as_ref().is_some_and(|d| d.0 == n);
                    let card = egui::Frame::new()
                        .fill(if held { pal.hover } else { pal.raised })
                        .stroke(Stroke::new(1.0, pal.divider))
                        .corner_radius(egui::CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            // Laid out from the right, so the arrows always fit and the rest of
                            // the card is the handle to drag by.
                            let right = egui::Layout::right_to_left(egui::Align::Center);
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), 28.0),
                                right,
                                |ui| {
                                    if ui
                                        .add_enabled(n + 1 < buttons.len(), egui::Button::new("▼"))
                                        .on_hover_text("Move down")
                                        .clicked()
                                    {
                                        moved = Some((n, n + 2));
                                    }
                                    if ui
                                        .add_enabled(n > 0, egui::Button::new("▲"))
                                        .on_hover_text("Move up")
                                        .clicked()
                                    {
                                        moved = Some((n, n - 1));
                                    }
                                    let (rect, handle) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 28.0),
                                        egui::Sense::drag(),
                                    );
                                    grip(ui.painter(), rect.left_center(), pal.muted);
                                    let text = rect.with_min_x(rect.left() + 26.0);
                                    let left = egui::Layout::left_to_right(egui::Align::Center);
                                    let mut inside = ui.new_child(
                                        egui::UiBuilder::new().max_rect(text).layout(left),
                                    );
                                    inside.set_clip_rect(text.intersect(ui.clip_rect()));
                                    let name = RichText::new(self.button_name(spare)).strong();
                                    inside.add(egui::Label::new(name).selectable(false).truncate());
                                    if let Some(does) = self.summary(&spare.key) {
                                        let does = RichText::new(does).color(pal.muted);
                                        inside.add(
                                            egui::Label::new(does).selectable(false).truncate(),
                                        );
                                    }
                                    handle.dnd_set_drag_payload(DraggedButton(n));
                                    handle.on_hover_cursor(egui::CursorIcon::Grab);
                                },
                            );
                        });
                    // A line shows where the dragged button will land.
                    let row = card.response;
                    if let (Some(from), Some(at)) = (
                        row.dnd_hover_payload::<DraggedButton>(),
                        ui.ctx().pointer_interact_pos(),
                    ) {
                        let above = at.y < row.rect.center().y;
                        let (to, y) = if above {
                            (n, row.rect.top() - 2.0)
                        } else {
                            (n + 1, row.rect.bottom() + 2.0)
                        };
                        ui.painter()
                            .hline(row.rect.x_range(), y, Stroke::new(3.0, pal.accent));
                        if row.dnd_release_payload::<DraggedButton>().is_some() {
                            moved = Some((from.0, to));
                        }
                    }
                    ui.add_space(4.0);
                }
                if dragged.is_some() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
            });
        if let Some((from, to)) = moved {
            self.move_button(from, to);
        }
    }

    /// How long a hold is, and how close together presses must be to count as one gesture.
    fn press_timings(&mut self, ui: &mut egui::Ui) {
        let g = &self.store.get().general;
        let before = (g.hold_ms, g.press_gap_ms);
        let (mut hold, mut gap) = before;
        ui.horizontal(|ui| {
            ui.label("Holding counts after");
            ui.add(
                egui::DragValue::new(&mut hold)
                    .range(100..=3000)
                    .suffix(" ms"),
            );
            ui.label("  Double presses must be within");
            ui.add(
                egui::DragValue::new(&mut gap)
                    .range(80..=1500)
                    .suffix(" ms"),
            );
        });
        if (hold, gap) != before {
            self.store.update(|p| {
                p.general.hold_ms = hold;
                p.general.press_gap_ms = gap;
            });
        }
    }

    /// The editor for one button: its name, its gestures, and the steps of the chosen gesture.
    fn button_screen(&mut self, ui: &mut egui::Ui, spare: &Spare) {
        let pal = self.style.palette.clone();
        let base = spare.key.as_str();
        ui.horizontal(|ui| {
            if ui.button("‹ All buttons").clicked() {
                self.button_editor = ButtonEditor::default();
                self.recording_keys = None;
            }
            let mut name = self
                .store
                .get()
                .mixer
                .button_names
                .get(base)
                .cloned()
                .unwrap_or_default();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut name)
                        .hint_text(&spare.name)
                        .desired_width(220.0),
                )
                .on_hover_text("Your own name for this button")
                .changed()
            {
                self.store.update(|p| {
                    if name.is_empty() {
                        p.mixer.button_names.remove(base);
                    } else {
                        p.mixer.button_names.insert(base.to_string(), name);
                    }
                });
            }
            if crate::channel::cog_button(
                ui,
                egui::vec2(24.0, 26.0),
                "Settings for this button: when it acts and when its light is on",
                &pal,
            ) {
                self.open_button_config(spare.control);
            }
        });
        ui.add_space(4.0);
        let (selected, key) = self.gesture_bar(ui, base);
        ui.separator();
        match self.button_editor.choosing {
            Some(row) => self.step_chooser(ui, &key, row),
            None => self.step_list(ui, base, &key, selected),
        }
    }

    /// The row of gestures: pick which one to edit, add another, or take one away. Returns the
    /// chosen gesture and the settings key its steps are stored under.
    fn gesture_bar(&mut self, ui: &mut egui::Ui, base: &str) -> (Option<Gesture>, String) {
        let gestures = self.button_gestures(base);
        let mut selected = self
            .button_gesture
            .get(base)
            .copied()
            .flatten()
            .filter(|g| gestures.contains(g));
        let mut add: Option<Gesture> = None;
        let mut remove: Option<Gesture> = None;
        let dot = |on: bool| if on { " •" } else { "" };
        ui.horizontal_wrapped(|ui| {
            let plain = format!(
                "{}{}",
                if gestures.is_empty() { "Press" } else { "Press once" },
                dot(self.summary(base).is_some())
            );
            if crate::widgets::pill(ui, selected.is_none(), &plain)
                .on_hover_text("On its own it acts the moment you press. If you add other ways to press, it waits to see that you pressed only once.")
                .clicked()
            {
                selected = None;
                self.button_editor.choosing = None;
            }
            for g in &gestures {
                let has = self.summary(&format!("{base}{}", g.suffix())).is_some();
                if crate::widgets::pill(ui, selected == Some(*g), &format!("{}{}", g.label(), dot(has)))
                    .clicked()
                {
                    selected = Some(*g);
                    self.button_editor.choosing = None;
                }
            }
            ui.menu_button("+ Add another way to press", |ui| {
                for (presses, hold) in
                    [(2, false), (3, false), (4, false), (1, true), (2, true), (3, true)]
                {
                    let g = Gesture::new(presses, hold);
                    if !gestures.contains(&g) && ui.button(g.label()).clicked() {
                        add = Some(g);
                        ui.close();
                    }
                }
            });
            if let Some(g) = selected
                && ui.button("Remove this way of pressing").clicked()
            {
                remove = Some(g);
            }
        });
        if let Some(g) = add {
            self.add_button_gesture(base, g);
            selected = Some(g);
            self.button_editor.choosing = None;
        }
        if let Some(g) = remove {
            self.stop_button_recordings(&format!("{base}{}", g.suffix()));
            self.remove_button_gesture(base, g);
            selected = None;
        }
        self.button_gesture.insert(base.to_string(), selected);
        let key = selected.map_or_else(|| base.to_string(), |g| format!("{base}{}", g.suffix()));
        (selected, key)
    }

    /// Finish any recording started by the steps under `key`, before those steps move or go.
    fn stop_button_recordings(&mut self, key: &str) {
        let running: Vec<String> = self
            .rec_active
            .iter()
            .filter(|k| {
                k.strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with('#'))
            })
            .cloned()
            .collect();
        for k in running {
            self.stop_recording(&k);
        }
    }

    /// The steps of one gesture, in the order they run.
    fn step_list(&mut self, ui: &mut egui::Ui, base: &str, key: &str, selected: Option<Gesture>) {
        let pal = self.style.palette.clone();
        let steps = self.button_actions(key);
        let has_gestures = !self.button_gestures(base).is_empty();
        let mut edit: Option<StepEdit> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            if steps.is_empty() {
                ui.label(
                    RichText::new("Nothing happens yet. Add the first step.").color(pal.muted),
                );
            }
            for (row, action) in steps.iter().enumerate() {
                egui::Frame::new()
                    .fill(pal.raised)
                    .stroke(Stroke::new(1.0, pal.divider))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{}.", row + 1)).color(pal.muted));
                            let shown = self.action_entry(action);
                            // A mute or volume step wears the icon of what it acts on.
                            match action {
                                Action::Mute { target, .. }
                                | Action::SetLevel { target, .. }
                                | Action::Solo { target }
                                    if !target.is_empty() =>
                                {
                                    let on = self.entry_for(&decode(target));
                                    picker::icon(ui, &on, &pal, &mut self.icons);
                                }
                                _ => picker::icon(ui, &shown, &pal, &mut self.icons),
                            }
                            let title = RichText::new(&shown.label).strong();
                            ui.label(if shown.available {
                                title
                            } else {
                                title.color(pal.faint)
                            });
                            if !shown.sub.is_empty() {
                                ui.label(RichText::new(&shown.sub).small().color(pal.muted));
                            }
                            // The controls for the step itself sit at the right-hand end.
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if crate::widgets::close_button(ui, &pal, "Remove this step") {
                                        edit = Some(StepEdit::Remove(row));
                                    }
                                    if ui
                                        .add_enabled(row + 1 < steps.len(), egui::Button::new("▼"))
                                        .on_hover_text("Move later")
                                        .clicked()
                                    {
                                        edit = Some(StepEdit::MoveDown(row));
                                    }
                                    if ui
                                        .add_enabled(row > 0, egui::Button::new("▲"))
                                        .on_hover_text("Move earlier")
                                        .clicked()
                                    {
                                        edit = Some(StepEdit::MoveUp(row));
                                    }
                                    if ui.button("Change").clicked() {
                                        edit = Some(StepEdit::Change(row));
                                    }
                                    // Recording needs a real press; a wait on its own shows nothing.
                                    if action.is_ready()
                                        && !matches!(action, Action::Record(_) | Action::Wait(_))
                                        && ui
                                            .button("Test")
                                            .on_hover_text("Do this step now")
                                            .clicked()
                                    {
                                        self.perform(action);
                                    }
                                },
                            );
                        });
                        let row_key = format!("{key}#{row}");
                        if self.has_settings(action) {
                            ui.horizontal_wrapped(|ui| self.step_settings(ui, &row_key, action));
                        }
                        if let Action::Record(r) = action {
                            let how = record_help(selected, has_gestures);
                            self.record_row(ui, &row_key, r, &how);
                        }
                    });
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                if steps.len() < MAX_ACTIONS && ui.button("+ Add step").clicked() {
                    self.windows = crate::windows_list::programs();
                    self.button_editor.choosing = Some(steps.len());
                    self.button_editor.search.clear();
                }
                if steps.len() > 1
                    && ui
                        .button("Test all")
                        .on_hover_text("Do every step in order, pauses included")
                        .clicked()
                {
                    // A recording needs a second press to finish it, so a test leaves it out.
                    let test: Vec<Action> = steps
                        .iter()
                        .filter(|a| !matches!(a, Action::Record(_)))
                        .map(momentary)
                        .collect();
                    self.run_steps("test", test);
                }
            });
        });
        let Some(edit) = edit else {
            return;
        };
        let mut list = steps.clone();
        match edit {
            StepEdit::Change(row) => {
                self.windows = crate::windows_list::programs();
                self.button_editor.choosing = Some(row);
                self.button_editor.search.clear();
                return;
            }
            StepEdit::Remove(row) => {
                list.remove(row);
            }
            StepEdit::MoveUp(row) => list.swap(row, row - 1),
            StepEdit::MoveDown(row) => list.swap(row, row + 1),
        }
        // Rows move, so nothing here may be left recording.
        self.stop_button_recordings(key);
        self.recording_keys = None;
        self.set_button_actions(key, &list);
    }

    /// The step chooser: kinds of step on the left, what can be chosen on the right.
    fn step_chooser(&mut self, ui: &mut egui::Ui, key: &str, row: usize) {
        let pal = self.style.palette.clone();
        let steps = self.button_actions(key);
        let sections = self.action_sections(&self.taken_slots(&steps, row));
        self.button_editor.category = self
            .button_editor
            .category
            .min(sections.len().saturating_sub(1));
        let mut chosen: Option<String> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Choose what this step does").strong());
            ui.add(
                egui::TextEdit::singleline(&mut self.button_editor.search)
                    .hint_text("Search")
                    .desired_width(220.0),
            );
            if ui.button("Cancel").clicked() {
                self.button_editor.choosing = None;
            }
        });
        ui.add_space(4.0);
        let search = self.button_editor.search.trim().to_lowercase();
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            // Each column takes the height left in the window and scrolls on its own.
            ui.set_min_height(height);
            ui.vertical(|ui| {
                ui.set_width(180.0);
                egui::ScrollArea::vertical()
                    .id_salt("step_kinds")
                    .auto_shrink([false, false])
                    .max_height(height)
                    .show(ui, |ui| {
                        for (i, section) in sections.iter().enumerate() {
                            let on = search.is_empty() && i == self.button_editor.category;
                            let button = egui::Button::selectable(on, &section.title);
                            if ui.add_sized([164.0, 28.0], button).clicked() {
                                self.button_editor.category = i;
                                self.button_editor.search.clear();
                            }
                        }
                    });
            });
            ui.separator();
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("steps", self.button_editor.category))
                    .auto_shrink([false, false])
                    .max_height(height)
                    .show(ui, |ui| {
                        // A search looks through every kind of step; otherwise show one kind.
                        for (i, section) in sections.iter().enumerate() {
                            if search.is_empty() && i != self.button_editor.category {
                                continue;
                            }
                            let mut heading = String::new();
                            for (n, entry) in section.entries.iter().enumerate() {
                                // Entries may sit under sub-headings, with a shorter name there.
                                let place = section.places.as_ref().and_then(|p| p.get(n));
                                let label = place.map_or(&entry.label, |p| &p.label);
                                let group = place.map_or_else(String::new, |p| p.path.join(" › "));
                                let found = format!("{} {group} {}", section.title, entry.label)
                                    .to_lowercase()
                                    .contains(&search);
                                if !found {
                                    continue;
                                }
                                let title = match (search.is_empty(), group.is_empty()) {
                                    (true, _) => group,
                                    (false, true) => section.title.clone(),
                                    (false, false) => format!("{} › {group}", section.title),
                                };
                                if title != heading {
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(&title).small().color(pal.muted));
                                    heading = title;
                                }
                                // The same entry under the shorter name it has on this list.
                                let shown = Entry {
                                    key: (),
                                    label: label.clone(),
                                    sub: entry.sub.clone(),
                                    kind: entry.kind,
                                    exe_path: entry.exe_path.clone(),
                                    available: entry.available,
                                    extra: Vec::new(),
                                };
                                let width = ui.available_width().min(520.0);
                                let clicked = ui
                                    .allocate_ui_with_layout(
                                        egui::vec2(width, 34.0),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.set_width(width);
                                            picker::row(
                                                ui,
                                                &shown,
                                                false,
                                                None,
                                                &pal,
                                                &mut self.icons,
                                            )
                                        },
                                    )
                                    .inner;
                                if clicked {
                                    chosen = Some(entry.key.clone());
                                }
                            }
                        }
                    });
            });
        });
        if let Some(text) = chosen {
            self.choose_step(key, row, Action::parse(&text));
        }
    }

    /// Put the chosen step in `row` and close the chooser.
    pub(super) fn choose_step(&mut self, key: &str, row: usize, action: Action) {
        self.stop_button_recordings(key);
        self.recording_keys = None;
        let row_key = format!("{key}#{row}");
        // Changing only what a mute or volume step points at keeps the rest of its settings.
        let action = match (self.button_actions(key).get(row), action) {
            (Some(Action::Mute { how, .. }), Action::Mute { target, .. }) => {
                Action::Mute { target, how: *how }
            }
            (Some(Action::SetLevel { percent, .. }), Action::SetLevel { target, .. }) => {
                Action::SetLevel {
                    target,
                    percent: *percent,
                }
            }
            (_, action) => action,
        };
        // A cycle step needs its devices: open that list straight away.
        if matches!(action, Action::CycleOutput(_) | Action::CycleInput(_)) {
            self.open_cycle = Some(row_key.clone());
        }
        self.set_button_action(&row_key, &action);
        self.button_editor.choosing = None;
    }

    /// Whether a step has anything to set under its title.
    fn has_settings(&self, action: &Action) -> bool {
        match action {
            Action::Mute { .. }
            | Action::SetLevel { .. }
            | Action::Solo { .. }
            | Action::ShowWindow(_)
            | Action::Wait(_)
            | Action::RunFile { .. }
            | Action::CycleOutput(_)
            | Action::CycleInput(_)
            | Action::Keys(_)
            | Action::Sound(_) => true,
            Action::Plugin {
                plugin_id,
                button_id,
                ..
            } => self
                .plugins
                .iter()
                .find(|p| p.id() == plugin_id)
                .and_then(|p| p.button_types.get(button_id))
                .is_some_and(|b| b.amount.is_some()),
            _ => false,
        }
    }

    /// The settings that belong to one step, under its title. `key` names the step's row.
    fn step_settings(&mut self, ui: &mut egui::Ui, key: &str, action: &Action) {
        let pal = self.style.palette.clone();
        match action {
            Action::Mute { target, how } => {
                for choice in MuteHow::ALL {
                    let label = self.mute_label(&decode(target), choice);
                    if ui.radio(*how == choice, label).clicked() {
                        self.set_button_action(
                            key,
                            &Action::Mute {
                                target: target.clone(),
                                how: choice,
                            },
                        );
                    }
                }
            }
            Action::SetLevel { target, percent } => {
                let mut level = *percent;
                ui.label(self.level_name(&decode(target)));
                if ui
                    .add(egui::Slider::new(&mut level, 0..=100).suffix(" %"))
                    .changed()
                {
                    self.set_button_action(
                        key,
                        &Action::SetLevel {
                            target: target.clone(),
                            percent: level,
                        },
                    );
                }
            }
            Action::Solo { target } => {
                let what = match self.level_name(&decode(target)) {
                    "Brightness" => "Dims the other screens. Press again to bring them back.",
                    "Level" => "Turns the others off. Press again to bring them back.",
                    _ => "Mutes the others of its kind. Press again to bring them back.",
                };
                ui.label(RichText::new(what).small().color(pal.muted));
            }
            Action::ShowWindow(_) => {
                ui.label(
                    RichText::new("Brings it to the front; press again for its next window.")
                        .small()
                        .color(pal.muted),
                );
            }
            Action::Wait(ms) => {
                let mut seconds = *ms as f32 / 1000.0;
                ui.label("Pause for");
                let field = egui::DragValue::new(&mut seconds)
                    .range(0.1..=MAX_WAIT_MS as f32 / 1000.0)
                    .speed(0.1)
                    .max_decimals(1)
                    .suffix(" s");
                if ui
                    .add(field)
                    .on_hover_text("Click to type a number, or drag")
                    .changed()
                {
                    self.set_button_action(key, &Action::Wait((seconds * 1000.0).round() as u32));
                }
                ui.label(RichText::new("before the next step").color(pal.muted));
            }
            Action::Plugin {
                plugin_id,
                button_id,
                amount,
            } => {
                let spec = self
                    .plugins
                    .iter()
                    .find(|p| p.id() == plugin_id)
                    .and_then(|p| p.button_types.get(button_id))
                    .and_then(|b| b.amount.clone());
                if let Some(spec) = spec {
                    let mut n = amount.unwrap_or(spec.default);
                    ui.label(&spec.label);
                    let field = egui::DragValue::new(&mut n)
                        .range(spec.min..=spec.max)
                        .suffix(&spec.suffix);
                    if ui
                        .add(field)
                        .on_hover_text("Click to type a number, or drag")
                        .changed()
                    {
                        self.set_button_action(
                            key,
                            &Action::Plugin {
                                plugin_id: plugin_id.clone(),
                                button_id: button_id.clone(),
                                amount: Some(n),
                            },
                        );
                    }
                }
            }
            Action::RunFile { path, args } => {
                let (mut p, mut a) = (path.clone(), args.clone());
                let changed = ui
                    .add(
                        egui::TextEdit::singleline(&mut p)
                            .hint_text("path to a file or program")
                            .desired_width(320.0),
                    )
                    .changed()
                    | ui.add(
                        egui::TextEdit::singleline(&mut a)
                            .hint_text("arguments (optional)")
                            .desired_width(160.0),
                    )
                    .changed();
                if changed {
                    self.set_button_action(key, &Action::RunFile { path: p, args: a });
                }
                if ui.button("Browse…").clicked() && self.dialog.is_none() {
                    self.dialog = Some(dialogs::open_file(
                        Purpose::PickRunFile(key.to_string()),
                        "Any file",
                        &[],
                    ));
                }
            }
            Action::CycleOutput(ids) | Action::CycleInput(ids) => {
                self.cycle_settings(ui, key, action, ids);
            }
            Action::Keys(text) => {
                let recording = self.recording_keys.as_deref() == Some(key);
                let mut t = text.clone();
                if ui
                    .add_enabled(
                        !recording,
                        egui::TextEdit::singleline(&mut t)
                            .hint_text("e.g. ctrl+shift+m")
                            .desired_width(220.0),
                    )
                    .changed()
                {
                    self.set_button_action(key, &Action::Keys(t));
                }
                if ui
                    .button(if recording { "Stop" } else { "Record" })
                    .on_hover_text(if recording {
                        "Stop recording"
                    } else {
                        "Press any keys; it keeps listening until you click Stop"
                    })
                    .clicked()
                {
                    self.recording_keys = (!recording).then(|| key.to_string());
                }
                if recording {
                    let held = self.recording_preview();
                    ui.label(
                        RichText::new(if held.is_empty() {
                            "Recording… press the keys, then click Stop".to_string()
                        } else {
                            format!("Recording: {held}")
                        })
                        .color(pal.accent),
                    );
                } else if !text.is_empty()
                    && let Err(e) = KeyCombo::parse(text)
                {
                    ui.label(RichText::new(e).small().color(pal.warn));
                }
            }
            Action::Sound(s) => {
                let label = if s.path.is_empty() {
                    "Choose sound…"
                } else {
                    "Edit sound…"
                };
                if ui.button(label).clicked() {
                    self.open_sound_editor(key.to_string(), s.clone());
                }
            }
            _ => {}
        }
    }

    /// The list of devices a "cycle" step switches between.
    fn cycle_settings(&mut self, ui: &mut egui::Ui, key: &str, action: &Action, ids: &[String]) {
        let pal = self.style.palette.clone();
        let output = matches!(action, Action::CycleOutput(_));
        let flow = if output { Flow::Output } else { Flow::Input };
        let mut entries: Vec<Entry<String>> = self
            .devices
            .iter()
            .filter(|d| d.flow == flow)
            .map(|d| self.device_choice(&d.id))
            .collect();
        // Devices chosen earlier that are unplugged stay listed, so they can be un-ticked.
        let missing: Vec<Entry<String>> = ids
            .iter()
            .filter(|i| !entries.iter().any(|e| e.key == **i))
            .map(|i| self.device_choice(i))
            .collect();
        entries.extend(missing);
        let face = match ids.len() {
            0 => Entry {
                label: "Choose the devices…".into(),
                ..self.device_choice("")
            },
            1 => self.device_choice(&ids[0]),
            n => Entry {
                label: format!("{n} devices"),
                ..self.device_choice(&ids[0])
            },
        };
        let none = Entry {
            label: "Every device".into(),
            ..self.device_choice("")
        };
        // Just chosen from the step chooser: open the device list at once.
        let open_now = self.open_cycle.as_deref() == Some(key);
        if open_now {
            self.open_cycle = None;
        }
        let sections = vec![Section {
            title: if output {
                "Output devices to cycle through".into()
            } else {
                "Input devices to cycle through".into()
            },
            places: None,
            entries,
        }];
        if let Some(list) = picker::picker_multi(
            ui,
            ("cycle", key),
            300.0,
            PickerStyle::Field,
            &face,
            &none,
            ids,
            &sections,
            &pal,
            &mut self.icons,
            true,
            open_now,
        ) {
            self.set_button_action(
                key,
                &if output {
                    Action::CycleOutput(list)
                } else {
                    Action::CycleInput(list)
                },
            );
        }
        ui.label(
            RichText::new(if ids.is_empty() {
                "Tick the devices to switch between (none ticked = every device)"
            } else {
                "Each press switches to the next ticked device"
            })
            .small()
            .color(pal.muted),
        );
    }
}
