//! The Log tab of a plugin: how much it writes, the lines themselves, and ways to pass them on.

use super::{MixerCraft, open_file, show_in_folder};
use crate::logger::Level;
use crate::plugin_log::{self, PluginLog};
use eframe::egui::{self, Color32, RichText, TextFormat, text::LayoutJob};

impl MixerCraft {
    /// Give a plugin's log the choices saved for it.
    pub(super) fn apply_plugin_log(&mut self, i: usize) {
        let id = self.plugins[i].id().to_string();
        let choice = self
            .store
            .get()
            .plugins
            .logs
            .get(&id)
            .cloned()
            .unwrap_or_default();
        let path = PluginLog::file_for(&self.paths.logs, &id);
        self.plugins[i]
            .log
            .configure(path, choice.enabled, Level::from_id(&choice.level));
    }

    /// Draw the Log tab of one plugin.
    pub(super) fn plugin_log_tab(&mut self, ui: &mut egui::Ui, i: usize) {
        let pal = self.style.palette.clone();
        let id = self.plugins[i].id().to_string();
        let before = self
            .store
            .get()
            .plugins
            .logs
            .get(&id)
            .cloned()
            .unwrap_or_default();
        let mut choice = before.clone();
        let mut level = Level::from_id(&choice.level);
        let log = &mut self.plugins[i].log;

        ui.horizontal_wrapped(|ui| {
            crate::widgets::toggle(ui, &mut choice.enabled, "Keep a log");
            ui.add_space(12.0);
            ui.add_enabled_ui(choice.enabled, |ui| {
                ui.label("Detail");
                egui::ComboBox::from_id_salt("plugin_log_level")
                    .selected_text(level.label())
                    .show_ui(ui, |ui| {
                        for l in Level::ALL {
                            ui.selectable_value(&mut level, l, l.label())
                                .on_hover_text(plugin_log::describe(l));
                        }
                    });
            });
            ui.add_space(12.0);
            if ui
                .add_enabled(!log.lines().is_empty(), egui::Button::new("Copy all"))
                .on_hover_text("Copy these lines, ready to paste into a message")
                .clicked()
            {
                ui.ctx().copy_text(log.text());
            }
            let saved = log.path().filter(|p| p.is_file());
            if ui
                .add_enabled(saved.is_some(), egui::Button::new("Open log"))
                .on_hover_text("Open the log file")
                .clicked()
                && let Some(path) = saved
            {
                open_file(path);
            }
            if ui
                .add_enabled(saved.is_some(), egui::Button::new("Show in folder"))
                .on_hover_text("Find the log file, to attach it to a message")
                .clicked()
                && let Some(path) = saved
            {
                show_in_folder(path);
            }
            if ui.button("Clear").on_hover_text("Empty this log").clicked() {
                log.clear();
            }
        });
        let help = if choice.enabled {
            format!(
                "{} A change applies to what happens next.",
                plugin_log::describe(level)
            )
        } else {
            "Nothing new is being logged for this plugin.".to_string()
        };
        ui.label(RichText::new(help).small().color(pal.muted));
        if let Some(path) = log.path() {
            ui.label(
                RichText::new(path.display().to_string())
                    .small()
                    .color(pal.faint),
            );
        }
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt(("plugin_log", &id))
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if log.lines().is_empty() {
                    ui.label(RichText::new("Nothing logged yet.").color(pal.muted));
                    return;
                }
                // Text that can be selected and copied, but not typed over.
                let text = log.text();
                let font = egui::TextStyle::Monospace.resolve(ui.style());
                let normal = ui.visuals().text_color();
                let mut colours = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, width: f32| {
                    let mut job = LayoutJob::default();
                    job.wrap.max_width = width;
                    // The text is the log's own lines, so the two run side by side.
                    let mut rest = buf.as_str();
                    for line in log.lines() {
                        let colour = match line.level {
                            Level::Error => Color32::from_rgb(230, 100, 90),
                            Level::Warn => Color32::from_rgb(240, 180, 80),
                            _ => normal,
                        };
                        let end = rest.find('\n').map_or(rest.len(), |n| n + 1);
                        let (this, after) = rest.split_at(end);
                        job.append(this, 0.0, TextFormat::simple(font.clone(), colour));
                        rest = after;
                    }
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                ui.add(
                    egui::TextEdit::multiline(&mut text.as_str())
                        .id_salt("plugin_log_text")
                        .desired_width(f32::INFINITY)
                        .frame(egui::Frame::NONE)
                        .layouter(&mut colours),
                );
            });

        choice.level = level.id().into();
        if choice != before {
            self.store.update(|p| {
                p.plugins.logs.insert(id, choice);
            });
            self.apply_plugin_log(i);
        }
    }
}
