//! The picker: a dropdown that shows *what* something is, the way MIDI Mixer does. A closed field with
//! the current choice's icon and name; an open list in sections, each row with its icon, name and, in
//! grey, a note (an executable name, "Default"...). It is generic over the key it chooses, so the same
//! widget picks a target for a mixer group and an action for a spare button.

use crate::icons::{IconCache, IconKind, IconSpec};
use crate::style::Palette;
use eframe::egui::{self, FontId, Rect, Sense, Stroke, Vec2};

/// One choice in a picker list.
#[derive(Clone, Debug)]
pub struct Entry<K> {
    pub key: K,
    pub label: String,
    /// Grey text at the right: the executable name, or a note such as "Default".
    pub sub: String,
    pub kind: IconKind,
    pub exe_path: Option<String>,
    /// False for something that is chosen but not present right now (app closed, device unplugged).
    pub available: bool,
    /// More icons to show beside the main one when several things are chosen together:
    /// (kind, label, executable path).
    pub extra: Vec<(IconKind, String, Option<String>)>,
}

/// A titled group of choices.
pub struct Section<K> {
    pub title: String,
    pub entries: Vec<Entry<K>>,
}

/// How the closed picker looks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PickerStyle {
    /// A one-line field: icon, name, (note), clear button and arrow.
    Field,
    /// A tile with a large icon and a short caption. For a mixer strip whose target is set; an
    /// unset one falls back to `Field` so it reads as an empty dropdown.
    Tile,
}

/// Height of a row in the list.
const ROW_H: f32 = 34.0;
/// Size of a row's icon.
const ICON: f32 = 22.0;

/// One line of text that is cut with an ellipsis instead of spilling over its neighbours.
fn elided(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    color: egui::Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(font, color),
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.painter().layout_job(job)
}

/// Draws the picker; returns the key the user chose this frame. `none` is the "nothing chosen" entry
/// (its key is returned when the user clears the choice).
#[allow(clippy::too_many_arguments)]
pub fn picker<K: Clone + PartialEq>(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    width: f32,
    style: PickerStyle,
    current: &Entry<K>,
    none: &Entry<K>,
    sections: &[Section<K>],
    pal: &Palette,
    icons: &mut IconCache,
) -> Option<K> {
    let chosen = picker_impl(
        ui, id, width, style, current, none, sections, pal, icons, None, true, false, true,
    )?;
    Some(
        chosen
            .into_iter()
            .next()
            .unwrap_or_else(|| none.key.clone()),
    )
}

/// `picker` without the (x) inside the field, for lines that have their own remove button.
#[allow(clippy::too_many_arguments)]
pub fn picker_no_clear<K: Clone + PartialEq>(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    width: f32,
    style: PickerStyle,
    current: &Entry<K>,
    none: &Entry<K>,
    sections: &[Section<K>],
    pal: &Palette,
    icons: &mut IconCache,
) -> Option<K> {
    let chosen = picker_impl(
        ui, id, width, style, current, none, sections, pal, icons, None, true, false, false,
    )?;
    Some(
        chosen
            .into_iter()
            .next()
            .unwrap_or_else(|| none.key.clone()),
    )
}

/// A picker that allows several choices (checkboxes, the list stays open). `current` is how the
/// selection looks when closed; `selected` are the keys that are ticked. Returns the new list of
/// ticked keys whenever it changes (empty = cleared).
#[allow(clippy::too_many_arguments)]
pub fn picker_multi<K: Clone + PartialEq>(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    width: f32,
    style: PickerStyle,
    current: &Entry<K>,
    none: &Entry<K>,
    selected: &[K],
    sections: &[Section<K>],
    pal: &Palette,
    icons: &mut IconCache,
    enabled: bool,
    open_now: bool,
) -> Option<Vec<K>> {
    picker_impl(
        ui,
        id,
        width,
        style,
        current,
        none,
        sections,
        pal,
        icons,
        Some(selected),
        enabled,
        open_now,
        true,
    )
}

/// The shared body of all the pickers: the closed field and the list that opens from it.
#[allow(clippy::too_many_arguments)]
fn picker_impl<K: Clone + PartialEq>(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    width: f32,
    style: PickerStyle,
    current: &Entry<K>,
    none: &Entry<K>,
    sections: &[Section<K>],
    pal: &Palette,
    icons: &mut IconCache,
    multi: Option<&[K]>,
    enabled: bool,
    open_now: bool,
    clearable: bool,
) -> Option<Vec<K>> {
    let unassigned = current.key == none.key;
    let tile = style == PickerStyle::Tile && !unassigned;
    let wide = width >= 260.0;
    let height = if tile { 92.0 } else { 32.0 };
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hot = enabled && (resp.hovered() || resp.has_focus());
    ui.painter().rect(
        rect,
        f32::from(pal.radius),
        if hot { pal.hover } else { pal.control },
        Stroke::new(
            1.0,
            if resp.has_focus() {
                pal.accent
            } else {
                pal.edge
            },
        ),
        egui::StrokeKind::Inside,
    );

    let name_color = if unassigned {
        pal.muted
    } else if current.available {
        pal.text
    } else {
        pal.disabled
    };
    let mut cleared = false;
    if tile {
        // Big icon, short caption, small arrow in the corner.
        let icon_rect = Rect::from_center_size(
            egui::pos2(rect.center().x, rect.top() + 34.0),
            Vec2::splat(44.0),
        );
        let tint = if current.available {
            pal.text
        } else {
            pal.disabled
        };
        if current.extra.is_empty() {
            icons.paint(ui, icon_rect, spec(current), tint, pal.accent);
        } else {
            // Several things at once: up to three overlapping icons, the first in front.
            let all: Vec<IconSpec<'_>> = std::iter::once(spec(current))
                .chain(current.extra.iter().map(|(kind, label, exe)| IconSpec {
                    kind: *kind,
                    label,
                    exe_path: exe.as_deref(),
                }))
                .take(3)
                .collect();
            let n = all.len() as f32;
            let size = 32.0;
            let step = 14.0;
            let x0 = rect.center().x - (size + step * (n - 1.0)) / 2.0 + size / 2.0;
            for (i, sp) in all.into_iter().enumerate().rev() {
                let c = egui::pos2(x0 + step * i as f32, rect.top() + 34.0);
                icons.paint(
                    ui,
                    Rect::from_center_size(c, Vec2::splat(size)),
                    sp,
                    tint,
                    pal.accent,
                );
            }
        }
        let caption = if current.available {
            current.label.clone()
        } else {
            format!("{} (n/a)", current.label)
        };
        let g = elided(
            ui,
            &caption,
            FontId::proportional(12.5),
            name_color,
            width - 14.0,
        );
        let x = rect.center().x - g.size().x / 2.0;
        ui.painter().galley(
            egui::pos2(x, rect.bottom() - 10.0 - g.size().y),
            g,
            name_color,
        );
        let c = egui::pos2(rect.right() - 11.0, rect.top() + 11.0);
        ui.painter().add(egui::Shape::line(
            vec![
                c + Vec2::new(-3.5, -1.5),
                c + Vec2::new(0.0, 2.0),
                c + Vec2::new(3.5, -1.5),
            ],
            Stroke::new(1.3, pal.muted),
        ));
        resp.clone().on_hover_text(if current.sub.is_empty() {
            current.label.clone()
        } else {
            format!("{} ({})", current.label, current.sub)
        });
    } else {
        // [icon] name ........ [x] [chevron]; the right-hand controls are reserved first so the name
        // can never run into them.
        let chevron_w = 22.0;
        let clear_w = if clearable && wide && !unassigned {
            24.0
        } else {
            0.0
        };
        let mut text_x = rect.left() + 8.0;
        if !unassigned {
            let icon_rect = Rect::from_center_size(
                rect.left_center() + Vec2::new(8.0 + ICON / 2.0, 0.0),
                Vec2::splat(ICON),
            );
            icons.paint(
                ui,
                icon_rect,
                spec(current),
                if current.available {
                    pal.text
                } else {
                    pal.disabled
                },
                pal.accent,
            );
            text_x += ICON + 8.0;
        }
        let label = if unassigned {
            none.label.clone()
        } else if current.available {
            current.label.clone()
        } else {
            format!("{} (not available)", current.label)
        };
        let galley = elided(
            ui,
            &label,
            FontId::proportional(14.0),
            name_color,
            rect.right() - chevron_w - clear_w - text_x - 4.0,
        );
        let pos = egui::pos2(text_x, rect.center().y - galley.size().y / 2.0);
        let avail = rect.right() - chevron_w - clear_w - text_x - 4.0;
        if !unassigned
            && ui
                .painter()
                .layout_no_wrap(label.clone(), FontId::proportional(14.0), name_color)
                .size()
                .x
                > avail
        {
            // Cut short: the full name is in the tooltip.
            resp.clone().on_hover_text(label.clone());
        }
        let name_right = pos.x + galley.size().x;
        ui.painter().galley(pos, galley, name_color);
        if wide && !unassigned && current.available && !current.sub.is_empty() {
            let room = rect.right() - chevron_w - clear_w - name_right - 16.0;
            if room > 60.0 {
                let g = elided(
                    ui,
                    &current.sub,
                    FontId::proportional(12.0),
                    pal.muted,
                    room,
                );
                ui.painter().galley(
                    egui::pos2(name_right + 10.0, rect.center().y - g.size().y / 2.0),
                    g,
                    pal.muted,
                );
            }
        }
        let c = egui::pos2(rect.right() - chevron_w / 2.0, rect.center().y);
        ui.painter().add(egui::Shape::line(
            vec![
                c + Vec2::new(-4.0, -2.0),
                c + Vec2::new(0.0, 2.5),
                c + Vec2::new(4.0, -2.0),
            ],
            Stroke::new(1.4, pal.muted),
        ));
        if clear_w > 0.0 {
            let x_rect = Rect::from_center_size(
                egui::pos2(rect.right() - chevron_w - clear_w / 2.0, rect.center().y),
                Vec2::splat(20.0),
            );
            let x_resp = ui.interact(
                x_rect,
                ui.make_persistent_id(("picker_clear", id)),
                Sense::click(),
            );
            let col = if x_resp.hovered() { pal.bad } else { pal.muted };
            let c = x_rect.center();
            ui.painter().line_segment(
                [c + Vec2::new(-3.5, -3.5), c + Vec2::new(3.5, 3.5)],
                Stroke::new(1.4, col),
            );
            ui.painter().line_segment(
                [c + Vec2::new(-3.5, 3.5), c + Vec2::new(3.5, -3.5)],
                Stroke::new(1.4, col),
            );
            cleared = x_resp.on_hover_text("Clear").clicked();
        }
    }
    if cleared {
        return Some(Vec::new());
    }

    let mut chosen: Option<Vec<K>> = None;
    let mut ticked: Vec<K> = multi.map(<[K]>::to_vec).unwrap_or_default();
    if !enabled {
        return None;
    }
    if open_now {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
    }
    egui::Popup::from_toggle_button_response(&resp)
        .width(width.max(380.0))
        // Clicking the search box (or a tick box) must not close the list; only clicking outside
        // it, choosing in a single picker, or Escape does.
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let search_id = ui.make_persistent_id(("picker_search", id));
            let mut query: String = ui.data_mut(|d| d.get_temp(search_id)).unwrap_or_default();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut query)
                        .hint_text("Search…")
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                ui.data_mut(|d| d.insert_temp(search_id, query.clone()));
            }
            ui.add_space(4.0);
            let q = query.to_lowercase();
            egui::ScrollArea::vertical()
                .max_height(380.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    // Always possible to clear, even from a tile or a narrow field with no (x).
                    if q.is_empty() && !unassigned && row(ui, none, false, None, pal, icons) {
                        chosen = Some(Vec::new());
                        ticked.clear();
                        if multi.is_none() {
                            ui.close();
                        }
                    }
                    let mut any = false;
                    for section in sections {
                        let rows: Vec<&Entry<K>> = section
                            .entries
                            .iter()
                            .filter(|e| {
                                q.is_empty()
                                    || e.label.to_lowercase().contains(&q)
                                    || e.sub.to_lowercase().contains(&q)
                            })
                            .collect();
                        if rows.is_empty() {
                            continue;
                        }
                        any = true;
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(section.title.as_str())
                                .small()
                                .strong()
                                .color(pal.muted),
                        );
                        for e in rows {
                            let is_on = if multi.is_some() {
                                ticked.contains(&e.key)
                            } else {
                                e.key == current.key
                            };
                            if row(ui, e, is_on, multi.map(|_| is_on), pal, icons) {
                                if multi.is_some() {
                                    if is_on {
                                        ticked.retain(|k| *k != e.key);
                                    } else {
                                        ticked.push(e.key.clone());
                                    }
                                    chosen = Some(ticked.clone());
                                } else {
                                    chosen = Some(vec![e.key.clone()]);
                                    ui.data_mut(|d| d.insert_temp(search_id, String::new()));
                                    ui.close();
                                }
                            }
                        }
                    }
                    if !any {
                        ui.label(egui::RichText::new("Nothing matches").color(pal.muted));
                    }
                });
        });
    chosen
}

/// The icon description for a picker entry.
fn spec<K>(e: &Entry<K>) -> IconSpec<'_> {
    IconSpec {
        kind: e.kind,
        label: &e.label,
        exe_path: e.exe_path.as_deref(),
    }
}

/// One row of the list.
fn row<K>(
    ui: &mut egui::Ui,
    e: &Entry<K>,
    selected: bool,
    checkbox: Option<bool>,
    pal: &Palette,
    icons: &mut IconCache,
) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
    if selected {
        ui.painter()
            .rect_filled(rect, f32::from(pal.radius), pal.selected);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, f32::from(pal.radius), pal.hover);
    }
    let mut icon_x = 8.0;
    if let Some(on) = checkbox {
        let b =
            Rect::from_center_size(rect.left_center() + Vec2::new(16.0, 0.0), Vec2::splat(16.0));
        ui.painter().rect(
            b,
            3.0,
            if on { pal.accent } else { pal.control },
            Stroke::new(1.0, if on { pal.accent } else { pal.edge }),
            egui::StrokeKind::Inside,
        );
        if on {
            let c = b.center();
            ui.painter().add(egui::Shape::line(
                vec![
                    c + Vec2::new(-4.0, 0.0),
                    c + Vec2::new(-1.0, 3.0),
                    c + Vec2::new(4.5, -3.5),
                ],
                Stroke::new(1.8, pal.on_accent),
            ));
        }
        icon_x = 30.0;
    }
    let icon_rect = Rect::from_center_size(
        rect.left_center() + Vec2::new(icon_x + ICON / 2.0, 0.0),
        Vec2::splat(ICON),
    );
    let (name_col, sub_col) = if e.available {
        (pal.text, pal.muted)
    } else {
        (pal.disabled, pal.disabled)
    };
    icons.paint(
        ui,
        icon_rect,
        IconSpec {
            kind: e.kind,
            label: &e.label,
            exe_path: e.exe_path.as_deref(),
        },
        if e.available { pal.text } else { pal.disabled },
        pal.accent,
    );

    // The grey note gets up to 40% of the row, the name the rest; each is cut with an ellipsis.
    let left = rect.left() + icon_x + ICON + 10.0;
    let right = rect.right() - 10.0;
    let sub_w = if e.sub.is_empty() {
        0.0
    } else {
        ((right - left) * 0.4).min(190.0)
    };
    let name_w = right - left - sub_w - if sub_w > 0.0 { 10.0 } else { 0.0 };
    let name = elided(ui, &e.label, FontId::proportional(14.0), name_col, name_w);
    let full_w = ui
        .painter()
        .layout_no_wrap(e.label.clone(), FontId::proportional(14.0), name_col)
        .size()
        .x;
    let resp = if full_w > name_w {
        // Cut short: show everything on hover.
        resp.on_hover_text(if e.sub.is_empty() {
            e.label.clone()
        } else {
            format!("{}\n{}", e.label, e.sub)
        })
    } else {
        resp
    };
    ui.painter().galley(
        egui::pos2(left, rect.center().y - name.size().y / 2.0),
        name,
        name_col,
    );
    if sub_w > 0.0 {
        let sub = elided(ui, &e.sub, FontId::proportional(12.0), sub_col, sub_w);
        let x = right - sub.size().x;
        ui.painter().galley(
            egui::pos2(x, rect.center().y - sub.size().y / 2.0),
            sub,
            sub_col,
        );
    }
    resp.clicked()
}
