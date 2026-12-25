//! The soundboard window: pick a sound file, see its waveform, trim it, set speed, volume and output
//! device, and listen before saving. (A child module of `app`, so it can use the app's private state.)

use super::*;
use crate::widgets;
use mixercraft_core::action::SoundMode;
use std::path::PathBuf;

/// The voice key the preview plays under.
const PREVIEW: &str = "preview";

/// The "Configure soundboard" window while it is open.
pub(super) struct SoundEditor {
    /// The button row the sound belongs to.
    pub key: String,
    pub s: SoundSettings,
    wave: Vec<f32>,
    seconds: f32,
    loaded: String,
    error: Option<String>,
    /// Recordings that can be picked, by name (some may not be recorded yet).
    recordings: Vec<(String, PathBuf)>,
}

impl SoundEditor {
    /// Start editing the sound of one button action.
    pub fn new(key: String, s: SoundSettings, recordings: Vec<(String, PathBuf)>) -> Self {
        let mut e = Self {
            key,
            s,
            wave: Vec::new(),
            seconds: 0.0,
            loaded: String::new(),
            error: None,
            recordings,
        };
        e.reload();
        e
    }

    /// Use another sound file and reset the trim to the whole of it.
    pub fn set_file(&mut self, path: &Path) {
        self.s.path = path.to_string_lossy().into_owned();
        self.s.start = 0.0;
        self.s.end = 1.0;
        self.reload();
    }

    /// A recording was just saved: show it if it is the one chosen.
    pub fn recorded(&mut self, path: &Path) {
        if Path::new(&self.s.path) == path {
            self.reload();
        }
    }

    /// The chosen file is a recording that hasn't been made yet (which is fine to save).
    fn awaiting_recording(&self) -> bool {
        self.recordings
            .iter()
            .any(|r| r.1 == Path::new(&self.s.path))
            && !Path::new(&self.s.path).exists()
    }

    /// Reads the file for the waveform picture.
    fn reload(&mut self) {
        self.loaded = self.s.path.clone();
        self.wave.clear();
        self.seconds = 0.0;
        self.error = None;
        if self.s.path.trim().is_empty() || self.awaiting_recording() {
            return;
        }
        match mixercraft_sound::load(Path::new(&self.s.path)) {
            Ok(sound) => {
                self.seconds = sound.seconds();
                self.wave = sound.waveform(400);
            }
            Err(e) => self.error = Some(crate::problem::plain(e)),
        }
    }
}

/// `0:04.388`
pub(super) fn clock(seconds: f32) -> String {
    let ms = (seconds.max(0.0) * 1000.0).round() as u64;
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

/// The card inside the window. Returns (pick a file was clicked, play / stop was clicked).
fn editor_body(
    ui: &mut egui::Ui,
    ed: &mut SoundEditor,
    playing: Option<f32>,
    outputs: &[String],
    pal: &Palette,
) -> (bool, bool) {
    let (mut pick, mut toggle_preview) = (false, false);
    let usable = ed.seconds > 0.0;

    // The file.
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new("Audio file").strong());
            let name = Path::new(&ed.s.path).file_name().map_or_else(
                || "No file chosen".to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            ui.add(egui::Label::new(RichText::new(name).size(15.0)).truncate());
            let (text, colour) = match (&ed.error, usable) {
                (Some(e), _) => (e.clone(), pal.bad),
                (None, true) => ("Ready".to_string(), pal.muted),
                _ if ed.awaiting_recording() => (
                    "Not recorded yet: it plays once its record button has made it".to_string(),
                    pal.muted,
                ),
                _ => ("WAV, MP3, FLAC, OGG or M4A".to_string(), pal.muted),
            };
            ui.label(RichText::new(text).small().color(colour));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(widgets::secondary("Pick sound")).clicked() {
                pick = true;
            }
            if !ed.recordings.is_empty() {
                let mut chosen = None;
                egui::ComboBox::from_id_salt("sound_recording")
                    .icon(widgets::chevron)
                    .selected_text("Use a recording")
                    .width(130.0)
                    .show_ui(ui, |ui| {
                        for (name, path) in &ed.recordings {
                            if ui.selectable_label(false, name).clicked() {
                                chosen = Some(path.clone());
                            }
                        }
                    });
                if let Some(path) = chosen {
                    ed.set_file(&path);
                }
            }
        });
    });

    // Play and the position.
    let span = (ed.s.end - ed.s.start).max(0.0) * ed.seconds;
    let at = playing.map_or(0.0, |p| p * span);
    ui.horizontal(|ui| {
        ui.add_space((ui.available_width() - 140.0).max(0.0) / 2.0);
        if widgets::play_button(ui, playing.is_some(), usable).clicked() && usable {
            toggle_preview = true;
        }
        ui.add_space(6.0);
        ui.label(RichText::new(clock(at)).monospace().strong());
    });
    ui.add_space(4.0);

    waveform(ui, ed, playing, pal);

    // Start, selection and end.
    ui.columns(3, |c| {
        let part = |ui: &mut egui::Ui, align: egui::Align, name: &str, secs: f32| {
            ui.with_layout(egui::Layout::top_down(align), |ui| {
                let mut job = egui::text::LayoutJob::default();
                let font = egui::FontId::proportional(12.5);
                job.append(
                    &format!("{name}  "),
                    0.0,
                    egui::TextFormat::simple(font.clone(), pal.muted),
                );
                job.append(&clock(secs), 0.0, egui::TextFormat::simple(font, pal.text));
                ui.label(job);
            });
        };
        part(
            &mut c[0],
            egui::Align::Min,
            "Start",
            ed.s.start * ed.seconds,
        );
        part(&mut c[1], egui::Align::Center, "Selection", span);
        part(&mut c[2], egui::Align::Max, "End", ed.s.end * ed.seconds);
    });
    ui.add_space(4.0);

    // Trim, side by side.
    ui.columns(2, |c| {
        c[0].label(RichText::new("Trim start").small().strong());
        let w = c[0].available_width() - 4.0;
        widgets::slider(&mut c[0], &mut ed.s.start, 0.0..=1.0, w);
        c[1].label(RichText::new("Trim end").small().strong());
        widgets::slider(&mut c[1], &mut ed.s.end, 0.0..=1.0, w);
    });
    ed.s.start = ed.s.start.min(ed.s.end - 0.001).max(0.0);
    ed.s.end = ed.s.end.max(ed.s.start + 0.001).min(1.0);
    ui.add_space(4.0);

    egui::Grid::new("sound_settings")
        .num_columns(2)
        .spacing([16.0, 6.0])
        .min_col_width(96.0)
        .show(ui, |ui| {
            let wide = 356.0;
            ui.label(RichText::new("Play on").strong());
            ui.horizontal(|ui| {
                let mut chosen = ed.s.targets();
                let name = |n: &String| {
                    if n.is_empty() {
                        "System default".to_string()
                    } else {
                        n.clone()
                    }
                };
                let summary = match chosen.as_slice() {
                    [] => "No speakers".to_string(),
                    [one] => name(one),
                    many => format!("{} devices", many.len()),
                };
                let before = chosen.clone();
                egui::ComboBox::from_id_salt("sound_device")
                    .icon(widgets::chevron)
                    .selected_text(summary)
                    .width(wide - 130.0)
                    .truncate()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show_ui(ui, |ui| {
                        for n in std::iter::once(&String::new()).chain(outputs) {
                            let mut on = chosen.contains(n);
                            if ui.checkbox(&mut on, name(n)).changed() {
                                if on {
                                    chosen.push(n.clone());
                                } else {
                                    chosen.retain(|c| c != n);
                                }
                            }
                        }
                    });
                if chosen != before {
                    ed.s.outputs = Some(chosen);
                }
                widgets::toggle(ui, &mut ed.s.to_mic, "Virtual mic")
                    .on_hover_text("Also send it to the virtual microphone, so a call hears it (set up in Settings, Soundboard)");
            });
            ui.end_row();
            ui.label(RichText::new("Speed").strong());
            ui.horizontal(|ui| {
                widgets::slider(ui, &mut ed.s.speed, 0.25..=3.0, wide - 64.0);
                ui.label(RichText::new(format!("{:.2}×", ed.s.speed)).strong());
            });
            ui.end_row();
            ui.label(RichText::new("Sound volume").strong());
            ui.horizontal(|ui| {
                widgets::slider(ui, &mut ed.s.volume, 0.0..=1.5, wide - 64.0);
                ui.label(RichText::new(format!("{:.0}%", ed.s.volume * 100.0)).strong());
            });
            ui.end_row();
            ui.label(RichText::new("When pressed").strong());
            ui.horizontal(|ui| {
                widgets::segmented(
                    ui,
                    &mut ed.s.mode,
                    &[
                        (SoundMode::Play, "Play"),
                        (SoundMode::PlayStop, "Play / stop"),
                        (SoundMode::WhileHeld, "While held"),
                    ],
                );
                ui.add_space(8.0);
                widgets::toggle(ui, &mut ed.s.looping, "Loop");
            });
            ui.end_row();
        });
    (pick, toggle_preview)
}

/// The sound's shape with the part that will play lit, time marks, and draggable trim lines.
fn waveform(ui: &mut egui::Ui, ed: &mut SoundEditor, playing: Option<f32>, pal: &Palette) {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 96.0),
        egui::Sense::click_and_drag(),
    );
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 10.0, pal.sunken);
    p.rect_stroke(
        rect,
        10.0,
        Stroke::new(1.0, pal.divider),
        egui::StrokeKind::Inside,
    );
    if ed.seconds <= 0.0 {
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "The sound's waveform appears here",
            egui::FontId::proportional(13.0),
            pal.muted,
        );
        return;
    }
    let inner = rect.shrink2(egui::vec2(2.0, 0.0));
    let x_of = |f: f32| inner.left() + f * inner.width();
    let base = rect.bottom() - 18.0;
    let mid = (rect.top() + base) / 2.0;
    let half = (base - rect.top()) * 0.42;

    // Time marks: a round step that gives a handful of them.
    let step = [0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 120.0]
        .into_iter()
        .find(|s| ed.seconds / s <= 6.0)
        .unwrap_or(300.0);
    let mut t = 0.0_f32;
    while t < ed.seconds - step * 0.3 {
        let x = x_of(t / ed.seconds);
        p.line_segment(
            [egui::pos2(x, rect.top() + 1.0), egui::pos2(x, base)],
            Stroke::new(1.0, pal.divider.gamma_multiply(0.7)),
        );
        let mark = if step < 1.0 {
            format!("{t:.2}s")
        } else {
            format!("{}:{:02}", t as u32 / 60, t as u32 % 60)
        };
        p.text(
            egui::pos2(x + 3.0, rect.bottom() - 4.0),
            egui::Align2::LEFT_BOTTOM,
            mark,
            egui::FontId::proportional(10.5),
            pal.muted,
        );
        t += step;
    }

    let n = ed.wave.len().max(1);
    for (i, v) in ed.wave.iter().enumerate() {
        let f = (i as f32 + 0.5) / n as f32;
        let inside = f >= ed.s.start && f <= ed.s.end;
        let col = if inside {
            pal.accent
        } else {
            pal.muted.gamma_multiply(0.35)
        };
        let h = (v * half).max(0.6);
        p.line_segment(
            [egui::pos2(x_of(f), mid - h), egui::pos2(x_of(f), mid + h)],
            Stroke::new((inner.width() / n as f32).max(1.0), col),
        );
    }
    for f in [ed.s.start, ed.s.end] {
        let x = x_of(f);
        p.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, base)],
            Stroke::new(2.0, pal.accent_text),
        );
        p.circle_filled(egui::pos2(x, rect.top() + 6.0), 4.0, pal.accent_text);
    }
    if let Some(prog) = playing {
        let x = x_of(ed.s.start + (ed.s.end - ed.s.start) * prog);
        p.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, base)],
            Stroke::new(1.5, pal.text),
        );
    }
    // Dragging moves whichever trim line is nearer.
    if (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let f = ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
        if (f - ed.s.start).abs() <= (f - ed.s.end).abs() {
            ed.s.start = f.min(ed.s.end - 0.001);
        } else {
            ed.s.end = f.max(ed.s.start + 0.001);
        }
    }
}

impl MixerCraft {
    /// Draw the soundboard editor, if it is open.
    pub(super) fn sound_editor_window(&mut self, ui: &mut egui::Ui) {
        let Some(mut ed) = self.sound_edit.take() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let pal = self.style.palette.clone();
        let outputs: Vec<String> = self
            .devices
            .iter()
            .filter(|d| d.flow == Flow::Output)
            .map(|d| d.name.clone())
            .collect();
        let (mut save, mut cancel, mut pick) = (false, false, false);
        let playing = self.sound.progress(PREVIEW);
        let mut toggle_preview = false;
        let modal = egui::Modal::new(ui.make_persistent_id("sound_editor")).show(&ctx, |ui| {
            ui.set_width(520.0);
            if widgets::dialog_header(ui, "Configure soundboard") {
                cancel = true;
            }
            let height = (ui.ctx().content_rect().height() - 140.0).clamp(220.0, 640.0);
            egui::ScrollArea::vertical()
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Frame::new()
                        .fill(pal.panel)
                        .stroke(Stroke::new(1.0, pal.divider))
                        .corner_radius(egui::CornerRadius::same(14))
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            (pick, toggle_preview) =
                                editor_body(ui, &mut ed, playing, &outputs, &pal);
                        });
                });
            let usable = ed.seconds > 0.0 || ed.awaiting_recording();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 292.0).max(0.0) / 2.0);
                if ui.add(widgets::secondary("Cancel")).clicked() {
                    cancel = true;
                }
                if ui
                    .add_enabled(usable, widgets::primary("Save", pal.accent, pal.on_accent))
                    .clicked()
                {
                    save = true;
                }
            });
        });
        if modal.should_close() {
            cancel = true;
        }
        if toggle_preview {
            if playing.is_some() {
                self.sound.stop(PREVIEW);
            } else {
                // The preview always plays once through (or loops), whatever the button's mode.
                // It is for your ears only: never into the virtual microphone (and so into a call).
                let preview = SoundSettings {
                    mode: SoundMode::Play,
                    to_mic: false,
                    outputs: Some(ed.s.targets())
                        .filter(|t| !t.is_empty())
                        .or_else(|| Some(vec![String::new()])),
                    ..ed.s.clone()
                };
                self.sound.play(PREVIEW, &preview);
            }
        }
        if playing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        if pick && self.dialog.is_none() {
            self.dialog = Some(dialogs::open_file(
                Purpose::PickSound,
                "Sound file",
                &["wav", "mp3", "flac", "ogg", "m4a", "aac"],
            ));
        }
        if ed.loaded != ed.s.path {
            ed.reload();
        }
        if save {
            let (key, s) = (ed.key.clone(), ed.s.clone());
            self.set_button_action(&key, &Action::Sound(s));
        }
        if save || cancel {
            self.sound.stop(PREVIEW);
        } else {
            self.sound_edit = Some(ed);
        }
    }
}
