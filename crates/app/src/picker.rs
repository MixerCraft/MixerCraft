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
    /// Set to show the section as a single row that opens a sub-menu of its own (as plugins are),
    /// saying where each entry sits in it; same order as `entries`.
    pub places: Option<Vec<Place>>,
}

/// Where an entry sits in its section's sub-menu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// The menus to open to reach it, outermost first; empty for the sub-menu's first page.
    pub path: Vec<String>,
    /// Its name inside the menu, where the heading already says the rest.
    pub label: String,
}

/// What a plugin said about one of its things: the menus it is in, and its short name there.
pub type Given = (Vec<String>, Option<String>);

/// A sub-menu with more entries than this is split up by the "Something: " the names start with,
/// for plugins that don't group their own.
const SPLIT_OVER: usize = 8;

/// Where to list each entry of a sub-menu: `items` are (full name, the group and short name the
/// plugin gave it, if any).
pub fn places(items: &[(&str, Option<&Given>)]) -> Vec<Place> {
    let prefix = |name: &str| {
        name.split_once(": ")
            .filter(|(head, rest)| !head.trim().is_empty() && !rest.trim().is_empty())
            .map(|(head, rest)| (head.to_string(), rest.to_string()))
    };
    let split = items.len() > SPLIT_OVER && items.iter().all(|(_, g)| g.is_none());
    let mut shared = std::collections::HashMap::new();
    if split {
        for (name, _) in items {
            if let Some((head, _)) = prefix(name) {
                *shared.entry(head).or_insert(0) += 1;
            }
        }
    }
    items
        .iter()
        .map(|(name, given)| match given {
            Some((path, label)) => Place {
                path: path.clone(),
                label: label.clone().unwrap_or_else(|| name.to_string()),
            },
            None => match prefix(name).filter(|(head, _)| shared.get(head).is_some_and(|n| *n > 1))
            {
                Some((head, rest)) => Place {
                    path: vec![head],
                    label: rest,
                },
                None => Place {
                    path: Vec::new(),
                    label: name.to_string(),
                },
            },
        })
        .collect()
}

/// The tallest the scrolling part of a list gets.
const LIST_HEIGHT: f32 = 380.0;

/// The scrolling part of a list: as tall as what is on the page, up to [`LIST_HEIGHT`].
///
/// A popup remembers its last size and offers only that much room to the next page, so without a
/// minimum a list that has shown a short sub-menu would stay that short.
fn list_area() -> egui::ScrollArea {
    egui::ScrollArea::vertical()
        .max_height(LIST_HEIGHT)
        .min_scrolled_height(LIST_HEIGHT)
        .auto_shrink([false, true])
}

/// What one page of a sub-menu shows: the menus inside it, each with the entries it leads to, then
/// the entries that are on the page itself.
fn page(places: &[Place], at: &[String]) -> (Vec<(String, Vec<usize>)>, Vec<usize>) {
    let mut menus: Vec<(String, Vec<usize>)> = Vec::new();
    let mut here = Vec::new();
    for (i, p) in places.iter().enumerate() {
        if !p.path.starts_with(at) {
            continue;
        }
        match p.path.get(at.len()) {
            None => here.push(i),
            Some(next) => match menus.iter_mut().find(|(name, _)| name == next) {
                Some((_, inside)) => inside.push(i),
                None => menus.push((next.clone(), vec![i])),
            },
        }
    }
    (menus, here)
}

/// The page to open a list on: the sub-menu holding everything that is chosen, or the first page.
/// An open page is `[section title, menu, menu...]`.
fn starting_page<K: PartialEq>(sections: &[Section<K>], chosen: &[K]) -> Vec<String> {
    let mut found: Option<Vec<String>> = None;
    for key in chosen {
        let Some(at) = sections.iter().find_map(|s| {
            let places = s.places.as_ref()?;
            let i = s.entries.iter().position(|e| e.key == *key)?;
            let mut at = vec![s.title.clone()];
            at.extend(places.get(i)?.path.iter().cloned());
            Some(at)
        }) else {
            return Vec::new();
        };
        match &found {
            Some(other) if *other != at => return Vec::new(),
            _ => found = Some(at),
        }
    }
    found.unwrap_or_default()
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
            let page_id = ui.make_persistent_id(("picker_page", id));
            let pass = ui.ctx().cumulative_pass_nr();
            // The list was not up a moment ago: it has just been opened.
            let fresh = ui
                .data_mut(|d| d.get_temp::<u64>(page_id.with("seen")))
                .is_none_or(|seen| pass > seen + 1);
            ui.data_mut(|d| d.insert_temp(page_id.with("seen"), pass));
            let mut at: Vec<String> = if fresh {
                let current: Vec<K> = match multi {
                    Some(keys) => keys.to_vec(),
                    None => vec![current.key.clone()],
                };
                ui.data_mut(|d| d.insert_temp(search_id, String::new()));
                starting_page(sections, &current)
            } else {
                ui.data_mut(|d| d.get_temp(page_id)).unwrap_or_default()
            };
            // A plugin that has stopped takes its menu with it.
            let open = at.first().and_then(|title| {
                sections
                    .iter()
                    .find(|s| s.title == *title && s.places.is_some())
            });
            if open.is_none() {
                at.clear();
            }
            let mut query: String = ui.data_mut(|d| d.get_temp(search_id)).unwrap_or_default();
            let hint = match at.last() {
                Some(name) => format!("Search {name}…"),
                None => "Search…".to_string(),
            };
            if ui
                .add(
                    egui::TextEdit::singleline(&mut query)
                        .hint_text(hint)
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                ui.data_mut(|d| d.insert_temp(search_id, query.clone()));
            }
            ui.add_space(4.0);
            // The way back stays in view while the page scrolls.
            if !at.is_empty() && back_row(ui, &at, pal) {
                at.pop();
                query.clear();
                ui.data_mut(|d| d.insert_temp(search_id, String::new()));
            }
            let q = query.to_lowercase();
            let mut go: Option<Vec<String>> = None;
            list_area().id_salt(("picker_scroll", &at)).show(ui, |ui| {
                // One entry of the list, ticked or chosen when clicked.
                let mut entry_row = |ui: &mut egui::Ui, e: &Entry<K>| {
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
                };
                let matches = |e: &Entry<K>| {
                    q.is_empty()
                        || e.label.to_lowercase().contains(&q)
                        || e.sub.to_lowercase().contains(&q)
                };

                // Inside a sub-menu.
                if let Some((section, places)) = sections
                    .iter()
                    .find(|s| at.first() == Some(&s.title))
                    .and_then(|s| Some((s, s.places.as_ref()?)))
                {
                    let inner = &at[1..];
                    if !q.is_empty() {
                        // Searching looks through everything from here down, by full name.
                        let mut any = false;
                        for (e, p) in section.entries.iter().zip(places) {
                            if p.path.starts_with(inner) && matches(e) {
                                any = true;
                                entry_row(ui, e);
                            }
                        }
                        if !any {
                            ui.label(egui::RichText::new("Nothing matches").color(pal.muted));
                        }
                        return;
                    }
                    let (menus, here) = page(places, inner);
                    for (name, inside) in menus {
                        let count = inside
                            .iter()
                            .filter(|i| {
                                section
                                    .entries
                                    .get(**i)
                                    .is_some_and(|e| chosen_keys(multi, current).contains(&e.key))
                            })
                            .count();
                        if menu_row(ui, &name, None, inside.len(), count, pal) {
                            let mut next = at.clone();
                            next.push(name);
                            go = Some(next);
                        }
                    }
                    for i in here {
                        if let (Some(e), Some(p)) = (section.entries.get(i), places.get(i)) {
                            // The heading already names the plugin, so only the short name.
                            let short = Entry {
                                label: p.label.clone(),
                                sub: String::new(),
                                ..e.clone()
                            };
                            entry_row(ui, &short);
                        }
                    }
                    return;
                }

                // The first page. Always possible to clear, even from a tile or a narrow field
                // with no (x).
                let mut clear = false;
                if q.is_empty() && !unassigned {
                    let e = none;
                    clear = row(ui, e, false, None, pal, icons);
                }
                let mut any = false;
                // Sub-menus come first, so they are in view without scrolling.
                if q.is_empty() && sections.iter().any(|s| s.places.is_some()) {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Plugins")
                            .small()
                            .strong()
                            .color(pal.muted),
                    );
                    for s in sections.iter().filter(|s| s.places.is_some()) {
                        let count = s
                            .entries
                            .iter()
                            .filter(|e| chosen_keys(multi, current).contains(&e.key))
                            .count();
                        any = true;
                        // The plugin's initial, not that of whatever happens to be first in it.
                        let icon = s.entries.first().map(|e| IconSpec {
                            label: &s.title,
                            ..spec(e)
                        });
                        let icon = icon.map(|i| (i, &mut *icons));
                        if menu_row(ui, &s.title, icon, s.entries.len(), count, pal) {
                            go = Some(vec![s.title.clone()]);
                        }
                    }
                }
                if clear {
                    chosen = Some(Vec::new());
                    ticked.clear();
                    if multi.is_none() {
                        ui.close();
                    }
                    return;
                }
                let mut entry_row = |ui: &mut egui::Ui, e: &Entry<K>| {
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
                };
                for section in sections {
                    // A sub-menu's entries are only listed here when searching.
                    if q.is_empty() && section.places.is_some() {
                        continue;
                    }
                    let rows: Vec<&Entry<K>> =
                        section.entries.iter().filter(|e| matches(e)).collect();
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
                        entry_row(ui, e);
                    }
                }
                if !any {
                    ui.label(egui::RichText::new("Nothing matches").color(pal.muted));
                }
            });
            if let Some(next) = go {
                at = next;
                ui.data_mut(|d| d.insert_temp(search_id, String::new()));
                ui.ctx().request_repaint();
            }
            ui.data_mut(|d| d.insert_temp(page_id, at));
        });
    chosen
}

/// The keys that are chosen now.
fn chosen_keys<'a, K>(multi: Option<&'a [K]>, current: &'a Entry<K>) -> &'a [K] {
    multi.unwrap_or(std::slice::from_ref(&current.key))
}

/// The row at the top of a sub-menu that goes back a page. Says where you are.
fn back_row(ui: &mut egui::Ui, at: &[String], pal: &Palette) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
    ui.painter().rect_filled(
        rect,
        f32::from(pal.radius),
        if resp.hovered() {
            pal.hover
        } else {
            pal.control
        },
    );
    chevron(
        ui,
        rect.left_center() + Vec2::new(16.0, 0.0),
        -1.0,
        pal.text,
    );
    let left = rect.left() + 30.0;
    let trail = at.join("  ›  ");
    let g = elided(
        ui,
        &trail,
        FontId::proportional(14.0),
        pal.text,
        rect.right() - left - 10.0,
    );
    ui.painter().galley(
        egui::pos2(left, rect.center().y - g.size().y / 2.0),
        g,
        pal.text,
    );
    resp.on_hover_text("Back").clicked()
}

/// A right (`way` = 1) or left (-1) pointing chevron.
fn chevron(ui: &egui::Ui, c: egui::Pos2, way: f32, color: egui::Color32) {
    ui.painter().add(egui::Shape::line(
        vec![
            c + Vec2::new(-2.0 * way, -4.5),
            c + Vec2::new(2.5 * way, 0.0),
            c + Vec2::new(-2.0 * way, 4.5),
        ],
        Stroke::new(1.5, color),
    ));
}

/// A row that opens a menu: name, how many things are in it (or how many are chosen) and a chevron.
fn menu_row(
    ui: &mut egui::Ui,
    name: &str,
    icon: Option<(IconSpec<'_>, &mut IconCache)>,
    total: usize,
    chosen: usize,
    pal: &Palette,
) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, f32::from(pal.radius), pal.hover);
    }
    let mut left = rect.left() + 8.0;
    if let Some((spec, icons)) = icon {
        let icon_rect = Rect::from_center_size(
            rect.left_center() + Vec2::new(8.0 + ICON / 2.0, 0.0),
            Vec2::splat(ICON),
        );
        icons.paint(ui, icon_rect, spec, pal.text, pal.accent);
        left += ICON + 10.0;
    }
    let (note, note_color) = match chosen {
        0 => (total.to_string(), pal.muted),
        n => (format!("{n} chosen"), pal.accent),
    };
    let note = ui
        .painter()
        .layout_no_wrap(note, FontId::proportional(12.0), note_color);
    let note_x = rect.right() - 30.0 - note.size().x;
    let g = elided(
        ui,
        name,
        FontId::proportional(14.0),
        pal.text,
        note_x - left - 10.0,
    );
    ui.painter().galley(
        egui::pos2(left, rect.center().y - g.size().y / 2.0),
        g,
        pal.text,
    );
    ui.painter().galley(
        egui::pos2(note_x, rect.center().y - note.size().y / 2.0),
        note,
        note_color,
    );
    chevron(
        ui,
        rect.right_center() - Vec2::new(14.0, 0.0),
        1.0,
        pal.muted,
    );
    resp.clicked()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &[&str], label: &str) -> Place {
        Place {
            path: path.iter().map(|s| s.to_string()).collect(),
            label: label.into(),
        }
    }

    #[test]
    fn a_plugin_decides_its_own_menus() {
        let given = (vec!["Desk".to_string()], Some("On".to_string()));
        assert_eq!(
            places(&[("Desk: On", Some(&given)), ("All off", None)]),
            vec![at(&["Desk"], "On"), at(&[], "All off")]
        );
    }

    #[test]
    fn a_long_list_without_menus_is_split_by_how_the_names_start() {
        let names = [
            "Desk: On",
            "Desk: Off",
            "Shelf: On",
            "Shelf: Off",
            "Scene: One",
            "All on",
            "All off",
            "Flash",
            "Reset",
        ];
        let items: Vec<_> = names.iter().map(|n| (*n, None)).collect();
        let got = places(&items);
        assert_eq!(got[0], at(&["Desk"], "On"));
        assert_eq!(got[3], at(&["Shelf"], "Off"));
        // Only one starts this way, so it stays where it is, with its whole name.
        assert_eq!(got[4], at(&[], "Scene: One"));
        assert_eq!(got[5], at(&[], "All on"));
        // A short list is left alone.
        assert_eq!(places(&items[..4])[0], at(&[], "Desk: On"));
    }

    #[test]
    fn a_list_grows_again_after_a_short_page() {
        let ctx = egui::Context::default();
        let height = |rows: usize| {
            let mut tall = 0.0;
            // A few frames, for the popup to settle at its new size.
            for _ in 0..4 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 800.0),
                    )),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    egui::Area::new(egui::Id::unique("list")).show(ui.ctx(), |ui| {
                        // The list keeps a scroll position for each page, so each has its own id.
                        list_area().id_salt(rows).show(ui, |ui| {
                            for _ in 0..rows {
                                ui.allocate_space(egui::vec2(200.0, 30.0));
                            }
                        });
                        // What the list takes up in the popup.
                        tall = ui.min_rect().height();
                    });
                });
                // Nothing is painted, so the textures it asked for are not wanted.
                output.textures_delta.clear();
            }
            tall
        };
        let long = height(40);
        assert!(height(2) < 100.0);
        assert_eq!(height(40), long);
        assert_eq!(long, LIST_HEIGHT);
    }

    #[test]
    fn pages_list_their_menus_then_their_entries() {
        let p = vec![
            at(&["Scenes"], "Live"),
            at(&[], "Record"),
            at(&["Sources", "Live"], "Camera"),
            at(&["Scenes"], "Break"),
        ];
        let (menus, here) = page(&p, &[]);
        assert_eq!(
            menus,
            vec![("Scenes".into(), vec![0, 3]), ("Sources".into(), vec![2])]
        );
        assert_eq!(here, vec![1]);
        let (menus, here) = page(&p, &["Sources".to_string()]);
        assert_eq!((menus, here), (vec![("Live".into(), vec![2])], vec![]));
    }

    #[test]
    fn a_list_opens_where_the_choice_is() {
        let entry = |key: u8| Entry {
            key,
            label: String::new(),
            sub: String::new(),
            kind: IconKind::App,
            exe_path: None,
            available: true,
            extra: Vec::new(),
        };
        let sections = vec![
            Section {
                title: "Apps".into(),
                entries: vec![entry(1)],
                places: None,
            },
            Section {
                title: "OBS".into(),
                entries: vec![entry(2), entry(3)],
                places: Some(vec![at(&["Audio"], "Mic"), at(&["Scenes"], "Live")]),
            },
        ];
        assert_eq!(starting_page(&sections, &[2]), ["OBS", "Audio"]);
        // Things in different places, or outside any menu: start at the top.
        assert!(starting_page(&sections, &[2, 3]).is_empty());
        assert!(starting_page(&sections, &[1]).is_empty());
        assert!(starting_page(&sections, &[]).is_empty());
    }
}
