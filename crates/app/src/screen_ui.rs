//! Draws a plugin screen: the plugin sends a small tree of plain data, MixerCraft draws it in the
//! app's theme and reports what the user did. See `docs/PLUGIN_SCREENS.md` for the vocabulary.
//!
//! The plugin owns the state. A control shows the value the plugin last sent, except while the user
//! is working it (dragging a slider, typing), when their own value is shown so nothing jumps.

use crate::channel;
use crate::style::Palette;
use crate::widgets::{ViewIcon, view_button};
use eframe::egui::{self, RichText};
use mixercraft_audio::Peaks;
use mixercraft_core::profile::KnobRole;
use mixercraft_plugin_host::protocol::{StripButton, StripStyle};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

/// How deep and how big a screen may be; anything beyond is ignored, so a buggy plugin can't
/// freeze the window.
const MAX_DEPTH: usize = 12;
/// Largest number of elements drawn from a plugin's screen.
const MAX_NODES: usize = 3000;
/// Longest text shown from a plugin.
const MAX_TEXT: usize = 4000;
/// Slider events are sent at most this often while dragging (the last value is always sent).
const SLIDER_EVERY: Duration = Duration::from_millis(60);

/// What the user did on a screen: `(element id, value)`.
pub type ScreenEvent = (String, Value);

/// Size of a channel strip on a screen; a light with colour knobs is wider and taller.
const STRIP_SIZE: egui::Vec2 = egui::vec2(104.0, 290.0);
const KNOB_STRIP_SIZE: egui::Vec2 = egui::vec2(132.0, 338.0);

/// The colours of a strip's light, as chosen under Settings.
#[derive(Clone, Copy, Debug, Default)]
pub struct StripLights {
    pub active: egui::Color32,
    pub muted: egui::Color32,
    pub soloed: egui::Color32,
}

/// One of the plugin's own channels, as a screen's `strip` shows it.
#[derive(Clone, Debug, Default)]
pub struct StripChannel {
    pub volume: f32,
    pub meter: f32,
    /// The small lamp: `None` if the strip has none, else whether it is lit.
    pub lamp: Option<bool>,
    pub muted: bool,
    /// Which parts the strip has.
    pub style: StripStyle,
    /// The mixer's colours for the light along the top of a strip.
    pub colours: StripLights,
    /// Heard alone because of a solo, or quiet because of one.
    pub soloed: bool,
    pub silenced: bool,
    /// A light's colour controls: which, the channel behind it, and where it stands.
    pub knobs: Vec<(KnobRole, String, f32)>,
}

/// What the user did to a channel strip. The plugin hears it just as it hears the mixer.
#[derive(Clone, Debug, PartialEq)]
pub enum ChannelEvent {
    Volume(String, f32),
    Mute(String),
    Solo(String),
}

/// What the user did on a screen this frame.
#[derive(Default)]
pub struct Done {
    pub events: Vec<ScreenEvent>,
    pub channels: Vec<ChannelEvent>,
    /// The group of strips the user asked to see in a window of its own, by [`StripGroup::key`].
    pub pop_out: Option<String>,
}

/// Strips that belong together on a screen: those of one section, or those outside any section.
pub struct StripGroup<'a> {
    /// The section's `id`, or its place among the groups; empty for strips outside any section.
    pub key: String,
    pub title: &'a str,
    /// The `strip` elements, in the order the screen shows them.
    pub strips: Vec<&'a Value>,
}

/// The groups of strips on a screen that can be popped out. A section says `popOut: false` to stay.
pub fn strip_groups(tree: &Value) -> Vec<StripGroup<'_>> {
    /// Walk the tree, adding each strip to the group `at`: the innermost section around it.
    fn walk<'a>(v: &'a Value, at: usize, depth: usize, found: &mut Vec<(bool, StripGroup<'a>)>) {
        if depth > MAX_DEPTH {
            return;
        }
        let mut at = at;
        match str_of(v, "type") {
            "strip" => {
                if found[at].1.strips.len() < MAX_NODES {
                    found[at].1.strips.push(v);
                }
            }
            "section" => {
                at = found.len();
                let id = str_of(v, "id");
                let key = if id.is_empty() {
                    format!("#{at}")
                } else {
                    id.to_string()
                };
                let group = StripGroup {
                    key,
                    title: str_of(v, "title"),
                    strips: Vec::new(),
                };
                found.push((flag(v, "popOut", true), group));
            }
            _ => {}
        }
        if let Some(list) = v.get("children").and_then(Value::as_array) {
            for c in list {
                walk(c, at, depth + 1, found);
            }
        }
    }
    let loose = StripGroup {
        key: String::new(),
        title: "",
        strips: Vec::new(),
    };
    let mut found = vec![(true, loose)];
    walk(tree, 0, 0, &mut found);
    found
        .into_iter()
        .filter_map(|(may, group)| may.then_some(group))
        .collect()
}

/// A screen as the plugin last described it, plus what the user is doing to it right now.
#[derive(Default)]
pub struct ScreenState {
    pub title: String,
    pub tree: Value,
    /// Values the user is editing (slider being dragged, text being typed), by element id.
    local: HashMap<String, Value>,
    last_sent: HashMap<String, Instant>,
    busy: HashSet<String>,
}

impl ScreenState {
    /// A screen as a plugin published it.
    pub fn new(title: String, tree: Value) -> Self {
        Self {
            title,
            tree,
            ..Self::default()
        }
    }

    /// The plugin sent a new picture of the screen.
    pub fn replace(&mut self, title: String, tree: Value) {
        self.title = title;
        self.tree = tree;
        // Keep only what the user is in the middle of.
        let busy = std::mem::take(&mut self.busy);
        self.local.retain(|k, _| busy.contains(k));
        self.busy = busy;
    }
}

/// Draw `state.tree` and return what the user did this frame. `channels` are the plugin's own
/// channels, by id, for the strips on the screen.
pub fn show(
    ui: &mut egui::Ui,
    state: &mut ScreenState,
    pal: &Palette,
    channels: &BTreeMap<String, StripChannel>,
) -> Done {
    let mut cx = Cx {
        pal,
        channels,
        done: Done::default(),
        nodes: 0,
        busy_now: HashSet::new(),
        poppable: Vec::new(),
        sections: 0,
    };
    let tree = state.tree.clone();
    // Groups with a channel to show get a button that pops them out.
    for group in strip_groups(&tree) {
        let shown = group
            .strips
            .iter()
            .any(|s| channels.contains_key(str_of(s, "channel")));
        if shown {
            cx.poppable.push(group.key);
        }
    }
    if tree.is_null() {
        ui.label(RichText::new("This screen is empty.").color(pal.muted));
    } else {
        if cx.poppable.iter().any(String::is_empty) {
            // Loose strips have no title row, so their button gets a line of its own, at the right.
            ui.horizontal(|ui| {
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| pop_out_button(ui, &mut cx, ""));
            });
        }
        node(ui, &tree, state, &mut cx, 0);
    }
    state.busy = cx.busy_now;
    cx.done
}

/// What is needed while drawing a screen.
struct Cx<'a> {
    pal: &'a Palette,
    channels: &'a BTreeMap<String, StripChannel>,
    done: Done,
    nodes: usize,
    busy_now: HashSet<String>,
    /// The keys of the groups of strips that can be popped out.
    poppable: Vec<String>,
    /// Sections met so far, which numbers those without an `id` as [`strip_groups`] does.
    sections: usize,
}

/// The button that opens a group of strips in the strips-only window.
fn pop_out_button(ui: &mut egui::Ui, cx: &mut Cx<'_>, key: &str) {
    let tip = "Strips only: shrink the window to just these channels, for a corner of the screen or a touch screen";
    if view_button(ui, cx.pal, ViewIcon::Strips, tip) {
        cx.done.pop_out = Some(key.to_string());
    }
}

/// A text property, or "".
fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Cut text to the maximum length.
fn clip(s: &str) -> String {
    s.chars().take(MAX_TEXT).collect()
}

/// Characters common in names that MixerCraft's fonts lack, swapped for ones that look alike.
pub fn lookalikes(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{30FB}' | '\u{FF65}' => '\u{00B7}', // Japanese middle dots
            '\u{FE31}' | '\u{2503}' | '\u{FF5C}' | '\u{4E28}' => '|', // decorative bars
            _ => c,
        })
        .collect()
}

/// Text from a plugin without the symbols MixerCraft's fonts can't draw, which would show as
/// empty boxes: names often carry decorative ones. Letters and numbers are always kept.
pub fn drawable(ui: &egui::Ui, s: &str) -> String {
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.fonts_mut(|fonts| {
        lookalikes(&clip(s))
            .chars()
            .filter(|&c| c.is_alphanumeric() || c.is_whitespace() || fonts.has_glyph(&font, c))
            .collect()
    })
}

/// A true/false property.
fn flag(v: &Value, key: &str, default: bool) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(default)
}

/// A numeric property.
fn number(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

/// Draw an element's children.
fn children(ui: &mut egui::Ui, v: &Value, st: &mut ScreenState, cx: &mut Cx<'_>, depth: usize) {
    if let Some(list) = v.get("children").and_then(Value::as_array) {
        for c in list {
            node(ui, c, st, cx, depth + 1);
        }
    }
}

/// Draw one element of a plugin screen.
fn node(ui: &mut egui::Ui, v: &Value, st: &mut ScreenState, cx: &mut Cx<'_>, depth: usize) {
    cx.nodes += 1;
    if depth > MAX_DEPTH || cx.nodes > MAX_NODES {
        return;
    }
    let pal = cx.pal;
    let id = str_of(v, "id").to_string();
    let enabled = flag(v, "enabled", true);
    match str_of(v, "type") {
        "column" => {
            ui.vertical(|ui| children(ui, v, st, cx, depth));
        }
        "row" => {
            if flag(v, "wrap", false) {
                // Tops in line, whatever their heights.
                let layout = egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true);
                let start = egui::vec2(ui.available_width(), 0.0);
                ui.allocate_ui_with_layout(start, layout, |ui| children(ui, v, st, cx, depth));
            } else {
                ui.horizontal(|ui| children(ui, v, st, cx, depth));
            }
        }
        "strip" => strip(ui, v, cx),
        "section" => {
            let title = str_of(v, "title");
            cx.sections += 1;
            let key = match str_of(v, "id") {
                "" => format!("#{}", cx.sections),
                id => id.to_string(),
            };
            let pops = cx.poppable.contains(&key);
            egui::Frame::new()
                .fill(pal.raised)
                .stroke(egui::Stroke::new(1.0, pal.divider))
                .corner_radius(f32::from(pal.radius) + 2.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if !title.is_empty() || pops {
                        let title = drawable(ui, title);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(title).strong().size(15.0));
                            if pops {
                                let right = egui::Layout::right_to_left(egui::Align::Center);
                                ui.with_layout(right, |ui| pop_out_button(ui, cx, &key));
                            }
                        });
                        ui.add_space(4.0);
                    }
                    ui.vertical(|ui| children(ui, v, st, cx, depth));
                });
        }
        "text" => {
            let text = drawable(ui, str_of(v, "text"));
            let rich = match str_of(v, "style") {
                "heading" => RichText::new(text).heading(),
                "muted" => RichText::new(text).color(pal.muted),
                "small" => RichText::new(text).small().color(pal.muted),
                "code" => RichText::new(text).monospace(),
                "warn" => RichText::new(text).color(pal.warn),
                "good" => RichText::new(text).color(pal.good),
                "bad" => RichText::new(text).color(pal.bad),
                _ => RichText::new(text),
            };
            let label = egui::Label::new(rich);
            let resp = if flag(v, "truncate", false) {
                ui.add(label.truncate())
            } else {
                ui.add(label)
            };
            if let Some(t) = v.get("tooltip").and_then(Value::as_str) {
                resp.on_hover_text(clip(t));
            }
        }
        "separator" => {
            ui.separator();
        }
        "toggle" => {
            let mut on = local(st, &id, v.get("value")).as_bool().unwrap_or(false);
            let resp = ui
                .add_enabled_ui(enabled, |ui| {
                    crate::widgets::toggle(ui, &mut on, clip(str_of(v, "label")))
                })
                .inner;
            tip(resp.clone(), v);
            if resp.changed() && !id.is_empty() {
                st.local.insert(id.clone(), Value::Bool(on));
                cx.done.events.push((id, Value::Bool(on)));
            }
        }
        "button" => {
            let resp = ui.add_enabled(enabled, egui::Button::new(clip(str_of(v, "label"))));
            tip(resp.clone(), v);
            if resp.clicked() && !id.is_empty() {
                cx.done.events.push((id, Value::Null));
            }
        }
        "slider" => slider(ui, v, &id, enabled, st, cx),
        "select" => {
            // (value, label, heading it sits under)
            let options: Vec<(String, String, String)> = v
                .get("options")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .take(500)
                        .map(|o| match o {
                            Value::String(s) => (s.clone(), s.clone(), String::new()),
                            _ => (
                                o.get("value")
                                    .map(|x| x.as_str().map_or_else(|| x.to_string(), String::from))
                                    .unwrap_or_default(),
                                clip(str_of(o, "label")),
                                clip(str_of(o, "group")),
                            ),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let current = local(st, &id, v.get("value"));
            let current = current
                .as_str()
                .map_or_else(|| current.to_string(), String::from);
            let shown = options
                .iter()
                .find(|(val, _, _)| *val == current)
                .map_or_else(|| current.clone(), |(_, l, _)| l.clone());
            ui.horizontal(|ui| {
                label_of(ui, v);
                let mut picked: Option<String> = None;
                ui.add_enabled_ui(enabled, |ui| {
                    egui::ComboBox::from_id_salt(("screen_select", &id))
                        .icon(crate::widgets::chevron)
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            let mut heading = "";
                            for (val, label, group) in &options {
                                if group != heading {
                                    heading = group;
                                    if !group.is_empty() {
                                        ui.label(egui::RichText::new(group).small().weak());
                                    }
                                }
                                if ui.selectable_label(*val == current, label).clicked() {
                                    picked = Some(val.clone());
                                }
                            }
                        });
                });
                if let Some(p) = picked
                    && !id.is_empty()
                {
                    st.local.insert(id.clone(), Value::String(p.clone()));
                    cx.done.events.push((id.clone(), Value::String(p)));
                }
            });
        }
        "input" => {
            let mut text = local(st, &id, v.get("value"))
                .as_str()
                .unwrap_or("")
                .to_string();
            ui.horizontal(|ui| {
                label_of(ui, v);
                let mut edit = egui::TextEdit::singleline(&mut text)
                    .hint_text(clip(str_of(v, "placeholder")))
                    .desired_width(
                        number(v, "width").map_or(220.0, |w| w.clamp(40.0, 800.0) as f32),
                    );
                if flag(v, "password", false) {
                    edit = edit.password(true);
                }
                let resp = ui.add_enabled(enabled, edit);
                if resp.changed() {
                    st.local.insert(id.clone(), Value::String(text.clone()));
                }
                if resp.has_focus() {
                    cx.busy_now.insert(id.clone());
                }
                // Sent when the user finishes (Enter, or clicking elsewhere), not on every key.
                if resp.lost_focus() && !id.is_empty() {
                    cx.done
                        .events
                        .push((id.clone(), Value::String(text.clone())));
                }
            });
        }
        "meter" => {
            let level = number(v, "value").unwrap_or(0.0).clamp(0.0, 1.0) as f32;
            ui.horizontal(|ui| {
                label_of(ui, v);
                let w = number(v, "width").map_or(180.0, |w| w.clamp(40.0, 800.0) as f32);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 8.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 4.0, pal.sunken);
                let mut fill = rect;
                fill.set_width(rect.width() * level);
                ui.painter().rect_filled(fill, 4.0, pal.accent);
            });
        }
        _ => {}
    }
}

/// Draw one group of strips on its own, for the strips-only window: side by side, or wrapped onto
/// as many rows as they need. Returns what the user did and the height of one row.
pub fn show_strips(
    ui: &mut egui::Ui,
    strips: &[&Value],
    wrap: bool,
    pal: &Palette,
    channels: &BTreeMap<String, StripChannel>,
) -> (Done, f32) {
    let mut cx = Cx {
        pal,
        channels,
        done: Done::default(),
        nodes: 0,
        busy_now: HashSet::new(),
        poppable: Vec::new(),
        sections: 0,
    };
    let across = if wrap {
        let step = strip_width(strips, channels) + ui.spacing().item_spacing.x;
        (((ui.available_width() + ui.spacing().item_spacing.x) / step) as usize).max(1)
    } else {
        usize::MAX
    };
    let mut height = 0.0_f32;
    for row in strips.chunks(across.min(strips.len().max(1))) {
        let drawn = ui.horizontal_top(|ui| {
            for v in row {
                strip(ui, v, &mut cx);
            }
        });
        height = height.max(drawn.response.rect.height());
    }
    (cx.done, height)
}

/// The width of the widest of these strips.
pub fn strip_width(strips: &[&Value], channels: &BTreeMap<String, StripChannel>) -> f32 {
    let knobs = strips.iter().any(|s| {
        channels
            .get(str_of(s, "channel"))
            .is_some_and(|c| !c.knobs.is_empty())
    });
    if knobs {
        KNOB_STRIP_SIZE.x
    } else {
        STRIP_SIZE.x
    }
}

/// A channel drawn as the mixer draws one: name, fader, level meter and mute button. The values come
/// straight from the plugin's channel, so they move without the screen being sent again.
fn strip(ui: &mut egui::Ui, v: &Value, cx: &mut Cx<'_>) {
    let pal = cx.pal;
    let id = str_of(v, "channel");
    let Some(ch) = cx.channels.get(id) else {
        return;
    };
    let name = drawable(ui, str_of(v, "label"));
    // What the top of the fader stands for, where that isn't 100.
    let top = number(v, "max").map_or(100.0, |m| m.clamp(1.0, 10_000.0) as f32);
    let suffix: String = v
        .get("suffix")
        .and_then(Value::as_str)
        .unwrap_or("%")
        .chars()
        .take(8)
        .collect();
    // The page may leave parts out of this one strip; a light keeps its own.
    let light = !ch.knobs.is_empty();
    let style = if light { ch.style } else { ch.style.with(v) };
    let sound = style.button == StripButton::Mute;
    let off = ch.muted && !sound;
    let size = if ch.knobs.is_empty() {
        STRIP_SIZE
    } else {
        KNOB_STRIP_SIZE
    };
    let layout = egui::Layout::top_down(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        let card = egui::Frame::new()
            .fill(pal.sunken)
            .stroke(egui::Stroke::new(
                1.0,
                if ch.muted && sound && !ch.silenced {
                    pal.bad
                } else {
                    pal.divider
                },
            ))
            .corner_radius(f32::from(pal.radius).max(8.0) + 4.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                let width = size.x - 18.0;
                ui.set_width(width);
                ui.vertical_centered(|ui| {
                    ui.add(egui::Label::new(RichText::new(&name).size(13.0)).truncate())
                        .on_hover_text(&name);
                    let room = if ch.lamp.is_some() {
                        channel::LAMP_ROOM
                    } else {
                        0.0
                    };
                    ui.add_space(6.0 + room);
                    let total = if !style.meter {
                        channel::FADER_W
                    } else {
                        channel::FADER_W + 8.0 + channel::METER_W
                    };
                    let row = ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.add_space(((width - total) / 2.0).max(0.0));
                        let fader = ui.make_persistent_id(("screen_fader", id));
                        if let Some(value) = channel::fader(ui, fader, ch.volume, true, None, pal) {
                            cx.done
                                .channels
                                .push(ChannelEvent::Volume(id.to_string(), value));
                        }
                        if style.meter {
                            let level = if ch.muted { 0.0 } else { ch.meter };
                            let meter = ui.make_persistent_id(("screen_meter", id));
                            channel::level_meter(ui, meter, Peaks::mono(level), true, pal);
                        }
                    });
                    if let Some(lit) = ch.lamp {
                        channel::lamp(ui, row.response.rect, width, total, lit, pal);
                    }
                    ui.add_space(2.0);
                    let readout = if off {
                        "Off".to_string()
                    } else {
                        format!("{:.0}{suffix}", ch.volume * top)
                    };
                    ui.label(RichText::new(readout).strong());
                    if !ch.knobs.is_empty() {
                        let knobs: Vec<(KnobRole, f32)> =
                            ch.knobs.iter().map(|(role, _, v)| (*role, *v)).collect();
                        let salt = ui.make_persistent_id(("screen_knobs", id));
                        if let Some((role, value)) =
                            channel::light_knobs(ui, salt, width, &knobs, pal)
                            && let Some((_, knob, _)) = ch.knobs.iter().find(|k| k.0 == role)
                        {
                            cx.done
                                .channels
                                .push(ChannelEvent::Volume(knob.clone(), value));
                        }
                    }
                    let btn = egui::vec2(if style.solo { 30.0 } else { 36.0 }, 26.0);
                    let lit = ch.colours.active;
                    let kind = match style.button {
                        StripButton::Mute => channel::MuteKind::Sound,
                        StripButton::Power => channel::MuteKind::Light(lit),
                        StripButton::Screen => channel::MuteKind::Screen(lit),
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let total = if style.solo { btn.x * 2.0 + 4.0 } else { btn.x };
                        ui.add_space(((width - total) / 2.0).max(0.0));
                        if channel::mute_button(ui, ch.muted, true, kind, btn, pal) {
                            cx.done.channels.push(ChannelEvent::Mute(id.to_string()));
                        }
                        if style.solo
                            && channel::solo_button(
                                ui,
                                ch.soloed,
                                true,
                                btn,
                                ch.colours.soloed,
                                pal,
                            )
                        {
                            cx.done.channels.push(ChannelEvent::Solo(id.to_string()));
                        }
                    });
                });
            });
        // The same light as on the Mixer page.
        let state = if ch.silenced && ch.muted {
            None
        } else if ch.soloed {
            Some(ch.colours.soloed)
        } else if ch.muted {
            sound.then_some(ch.colours.muted)
        } else {
            Some(ch.colours.active)
        };
        channel::state_light(ui, card.response.rect, state);
    });
    // Meters keep moving while they are in view.
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}

/// The value to show: what the user is editing, else what the plugin sent.
fn local(st: &ScreenState, id: &str, from_plugin: Option<&Value>) -> Value {
    st.local
        .get(id)
        .cloned()
        .or_else(|| from_plugin.cloned())
        .unwrap_or(Value::Null)
}

/// The label in front of an input.
fn label_of(ui: &mut egui::Ui, v: &Value) {
    let l = str_of(v, "label");
    if !l.is_empty() {
        let w = number(v, "labelWidth").map_or(140.0, |w| w.clamp(20.0, 400.0) as f32);
        ui.add_sized(
            [w, 20.0],
            egui::Label::new(clip(l))
                .truncate()
                .halign(egui::Align::LEFT),
        )
        .on_hover_text(clip(l));
    }
}

/// Attach the element's tooltip.
fn tip(resp: egui::Response, v: &Value) {
    if let Some(t) = v.get("tooltip").and_then(Value::as_str) {
        resp.on_hover_text(clip(t));
    }
}

/// A plugin screen's slider.
fn slider(
    ui: &mut egui::Ui,
    v: &Value,
    id: &str,
    enabled: bool,
    st: &mut ScreenState,
    cx: &mut Cx<'_>,
) {
    let min = number(v, "min").unwrap_or(0.0);
    let max = number(v, "max").unwrap_or(1.0).max(min + f64::EPSILON);
    // 0..1 sliders read as percentages unless the plugin says otherwise.
    let percent = flag(v, "percent", (min, max) == (0.0, 1.0));
    let mut val = local(st, id, v.get("value"))
        .as_f64()
        .unwrap_or(min)
        .clamp(min, max);
    ui.horizontal(|ui| {
        label_of(ui, v);
        let mut s = egui::Slider::new(&mut val, min..=max).clamping(egui::SliderClamping::Always);
        if percent {
            s = s
                .custom_formatter(|n, _| format!("{:.0}%", (n - min) / (max - min) * 100.0))
                .custom_parser(|t| {
                    t.trim_end_matches('%')
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .map(|p| min + p / 100.0 * (max - min))
                });
        } else if let Some(suffix) = v.get("suffix").and_then(Value::as_str) {
            s = s.suffix(suffix.to_string());
        }
        if let Some(step) = number(v, "step") {
            s = s.step_by(step);
            // Whole steps read as whole numbers.
            if !percent && step >= 1.0 && step.fract() == 0.0 {
                s = s.fixed_decimals(0);
            }
        }
        ui.spacing_mut().slider_width =
            number(v, "width").map_or(200.0, |w| w.clamp(60.0, 800.0) as f32);
        let resp = ui.add_enabled(enabled, s);
        if resp.dragged() || resp.has_focus() {
            cx.busy_now.insert(id.to_string());
        }
        if (resp.changed() || resp.drag_stopped()) && !id.is_empty() {
            st.local.insert(id.to_string(), Value::from(val));
            let due = resp.drag_stopped()
                || st
                    .last_sent
                    .get(id)
                    .is_none_or(|t| t.elapsed() >= SLIDER_EVERY);
            if due {
                st.last_sent.insert(id.to_string(), Instant::now());
                cx.done.events.push((id.to_string(), Value::from(val)));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(
        ctx: &egui::Context,
        state: &mut ScreenState,
        input: egui::RawInput,
    ) -> Vec<ScreenEvent> {
        let pal = Palette::fallback();
        let mut events = Vec::new();
        let mut out = ctx.run_ui(input, |ui| {
            events.extend(show(ui, state, &pal, &BTreeMap::new()).events);
        });
        out.textures_delta.clear();
        events
    }

    fn big_tree() -> Value {
        json!({"type":"column","children":[
            {"type":"text","text":"Hello","style":"heading"},
            {"type":"section","title":"Who","children":[
                {"type":"row","children":[
                    {"type":"text","text":"Ann"},
                    {"type":"slider","id":"vol-ann","label":"Volume","value":0.5},
                    {"type":"toggle","id":"mute-ann","label":"Mute","value":false}]}]},
            {"type":"select","id":"mode","label":"Mode","value":"a","options":[{"value":"a","label":"A"},"b"]},
            {"type":"input","id":"name","label":"Name","value":"x","placeholder":"p"},
            {"type":"meter","value":0.4},
            {"type":"button","id":"go","label":"Go"},
            {"type":"separator"},
            {"type":"mystery-element-from-the-future"}
        ]})
    }

    #[test]
    fn strips_are_grouped_by_the_section_around_them() {
        let strip = |id: &str| json!({"type":"strip","channel":id});
        let tree = json!({"type":"column","children":[
            strip("loose"),
            {"type":"section","title":"Sound","children":[strip("a"),
                {"type":"section","id":"people","title":"Room",
                 "children":[{"type":"row","children":[strip("b"), strip("c")]}]}]},
            {"type":"section","title":"Stays put","popOut":false,"children":[strip("d")]}]});
        let groups = strip_groups(&tree);
        let found: Vec<(&str, &str, usize)> = groups
            .iter()
            .map(|g| (g.key.as_str(), g.title, g.strips.len()))
            .collect();
        assert_eq!(
            found,
            [("", "", 1), ("#1", "Sound", 1), ("people", "Room", 2)]
        );
    }

    #[test]
    fn every_element_draws_and_unknown_ones_are_skipped() {
        let ctx = egui::Context::default();
        let mut st = ScreenState::new("T".into(), big_tree());
        for _ in 0..3 {
            assert!(run(&ctx, &mut st, egui::RawInput::default()).is_empty());
        }
        let mut empty = ScreenState::new("T".into(), Value::Null);
        run(&ctx, &mut empty, egui::RawInput::default());
    }

    #[test]
    fn a_hostile_tree_cannot_hang_the_window() {
        // Absurdly deep, and absurdly wide.
        let mut deep = json!({"type":"text","text":"bottom"});
        for _ in 0..200 {
            deep = json!({"type":"column","children":[deep]});
        }
        let wide = json!({"type":"column","children":
            (0..20000).map(|_| json!({"type":"text","text":"x"})).collect::<Vec<_>>()});
        let ctx = egui::Context::default();
        for tree in [deep, wide] {
            let mut st = ScreenState::new("T".into(), tree);
            run(&ctx, &mut st, egui::RawInput::default());
        }
    }

    #[test]
    fn the_users_own_value_survives_a_redraw_only_while_they_hold_it() {
        let mut st = ScreenState::new("T".into(), big_tree());
        st.local.insert("vol-ann".into(), json!(0.9));
        st.local.insert("name".into(), json!("typed"));
        st.busy.insert("vol-ann".into());
        st.replace("T".into(), big_tree());
        assert_eq!(
            st.local.get("vol-ann"),
            Some(&json!(0.9)),
            "still being dragged"
        );
        assert!(
            !st.local.contains_key("name"),
            "not being edited: the plugin's value wins"
        );
    }

    #[test]
    fn values_come_from_the_plugin_unless_the_user_changed_them() {
        let mut st = ScreenState::new("T".into(), Value::Null);
        assert_eq!(local(&st, "a", Some(&json!(0.3))), json!(0.3));
        st.local.insert("a".into(), json!(0.8));
        assert_eq!(local(&st, "a", Some(&json!(0.3))), json!(0.8));
    }

    #[test]
    fn a_strip_shows_only_a_channel_the_plugin_has() {
        let ctx = egui::Context::default();
        let pal = Palette::fallback();
        let mut state = ScreenState::new(
            "t".into(),
            json!({"type":"row","wrap":true,"children":[
                {"type":"strip","channel":"mic","label":"Mic","max":200},
                {"type":"strip","channel":"gone","label":"Gone"}
            ]}),
        );
        let channels = BTreeMap::from([(
            "mic".to_string(),
            StripChannel {
                volume: 0.5,
                meter: 0.3,
                knobs: vec![(KnobRole::Hue, "mic:hue".into(), 0.1)],
                ..StripChannel::default()
            },
        )]);
        let mut done = Done::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            done = show(ui, &mut state, &pal, &channels);
        });
        out.textures_delta.clear();
        // Nothing is sent until the user touches it.
        assert!(done.events.is_empty() && done.channels.is_empty());
    }
}
