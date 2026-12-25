//! The "Update available" window and the update settings.
//!
//! The checking, downloading and installing is in [`crate::update`]; this is the part of the
//! app that drives it and draws it.

use super::{MixerCraft, card};
use crate::style::Palette;
use crate::update::State;
use crate::widgets;
use eframe::egui::{self, RichText, Vec2};

/// What the user chose in the update window.
enum Choice {
    Install,
    Skip,
    Later,
    ReleasePage,
}

impl MixerCraft {
    /// Start automatic checks, collect their results and install a finished download.
    pub(super) fn poll_updates(&mut self, ctx: &egui::Context) {
        let prefs = self.store.get().updates.clone();
        if prefs.check && self.updater.due() {
            self.updater.check(ctx, false);
        }
        self.updater.poll(&prefs.skipped);
        if matches!(self.updater.state, State::Downloaded { .. }) {
            self.install_update(ctx);
        }
    }

    /// Put the downloaded release in place and restart into it.
    fn install_update(&mut self, ctx: &egui::Context) {
        let State::Downloaded { release, zip } =
            std::mem::replace(&mut self.updater.state, State::Idle)
        else {
            return;
        };
        self.save_profile_if_due_now();
        let _ = self.store.flush();
        // A running plugin keeps Node\node.exe locked, so stop them while files are replaced.
        let running: Vec<usize> = (0..self.plugins.len())
            .filter(|&i| self.plugins[i].state == crate::plugins::RunState::Running)
            .collect();
        for &i in &running {
            self.plugins[i].stop();
        }
        let restarted = crate::update::install(&zip).and_then(|exe| {
            std::process::Command::new(exe).spawn().map_err(|e| {
                crate::problem::report("The new version is installed but did not start", e)
            })
        });
        match restarted {
            Ok(_) => self.quit(ctx),
            Err(why) => {
                crate::log_error!("The update failed: {why}");
                for i in running {
                    self.start_plugin(i);
                }
                self.updater.state = State::Failed {
                    release: Some(release),
                    why,
                };
                self.updater.show = true;
            }
        }
    }

    /// The "Update available" window, with download progress.
    pub(super) fn update_window(&mut self, ui: &mut egui::Ui) {
        if !self.updater.show {
            return;
        }
        let (release, progress, error) = match &self.updater.state {
            State::Available(r) => (r.clone(), None, None),
            State::Downloading {
                release,
                done,
                total,
            } => (
                release.clone(),
                Some(*done as f32 / (*total).max(1) as f32),
                None,
            ),
            State::Failed {
                release: Some(r),
                why,
            } => (r.clone(), None, Some(why.clone())),
            _ => return,
        };
        let pal = self.style.palette.clone();
        let mut choice = None;
        let modal = egui::Modal::new(ui.make_persistent_id("update")).show(ui.ctx(), |ui| {
            ui.set_width(430.0);
            if widgets::dialog_header(ui, "Update available") {
                choice = Some(Choice::Later);
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "MixerCraft {} is available (you have {}).",
                    release.version_label(),
                    crate::update::CURRENT
                ))
                .color(pal.muted),
            );
            if !release.notes.trim().is_empty() {
                ui.add_space(10.0);
                release_notes(ui, &pal, &release.notes);
            }
            if let Some(fraction) = progress {
                ui.add_space(12.0);
                ui.label(format!("Downloading update… {:.0}%", fraction * 100.0));
                ui.add(egui::ProgressBar::new(fraction).desired_height(8.0));
            }
            if let Some(why) = &error {
                ui.add_space(8.0);
                ui.label(RichText::new(why).color(pal.warn));
                if ui.button("Open the download page").clicked() {
                    choice = Some(Choice::ReleasePage);
                }
            }
            ui.add_space(16.0);
            let row = Vec2::new(ui.available_width(), 36.0);
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(row, layout, |ui| {
                let idle = progress.is_none();
                let fill = ui.visuals().selection.stroke.color;
                let label = if error.is_some() {
                    "Try again"
                } else {
                    "Download and install"
                };
                if ui
                    .add_enabled(idle, widgets::primary(label, fill, ink_on(fill)))
                    .clicked()
                {
                    choice = Some(Choice::Install);
                }
                ui.add_space(6.0);
                if ui
                    .add_enabled(idle, widgets::secondary("Skip update"))
                    .on_hover_text("Don't mention this version again")
                    .clicked()
                {
                    choice = Some(Choice::Skip);
                }
            });
        });
        if modal.should_close() && progress.is_none() && choice.is_none() {
            choice = Some(Choice::Later);
        }
        match choice {
            Some(Choice::Install) => self.updater.download(ui.ctx()),
            Some(Choice::Skip) => {
                let version = release.version_label();
                self.store.update(|p| p.updates.skipped = version);
                self.updater.show = false;
            }
            Some(Choice::Later) => self.updater.show = false,
            Some(Choice::ReleasePage) => crate::online::open_url(&format!(
                "https://github.com/{}/releases",
                crate::update::REPO
            )),
            None => {}
        }
    }

    /// The "Updates" card on the General settings tab.
    pub(super) fn update_settings(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let mut check = self.store.get().updates.check;
        let mut check_now = false;
        let mut show = false;
        let mut check_plugins = false;
        card(ui, pal, "Updates", |ui| {
            ui.label(format!("You have MixerCraft {}.", crate::update::CURRENT));
            widgets::toggle(ui, &mut check, "Check for new versions automatically");
            ui.horizontal(|ui| {
                check_now = ui.button("Check now").clicked();
                let status = match &self.updater.state {
                    State::Checking => "Checking…".to_string(),
                    State::UpToDate => "You have the newest version.".to_string(),
                    State::Available(r) => {
                        show = ui.button("View update").clicked();
                        format!("Version {} is available.", r.version_label())
                    }
                    State::Failed { why, .. } => why.clone(),
                    _ => String::new(),
                };
                ui.label(RichText::new(status).color(pal.muted));
            });
            ui.horizontal(|ui| {
                check_plugins = ui
                    .add_enabled(
                        !self.plugin_updates.checking,
                        egui::Button::new("Check plugins"),
                    )
                    .clicked();
                ui.label(RichText::new(&self.plugin_updates.status).color(pal.muted));
            });
        });
        ui.add_space(10.0);
        if check != self.store.get().updates.check {
            self.store.update(|p| p.updates.check = check);
        }
        if check_now {
            self.updater.check(ui.ctx(), true);
        }
        if check_plugins {
            self.check_plugin_updates(ui.ctx(), true);
        }
        if show {
            self.updater.show = true;
        }
    }
}

/// The "What's new" panel: the release notes, which are written in Markdown, drawn formatted.
fn release_notes(ui: &mut egui::Ui, pal: &Palette, notes: &str) {
    egui::Frame::new()
        .fill(pal.sunken)
        .stroke(egui::Stroke::new(1.0, pal.divider))
        .corner_radius(f32::from(pal.radius) + 4.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("What's new").strong().size(15.0));
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    crate::markdown::show(ui, &crate::markdown::parse(notes), pal);
                });
        });
}

/// Black or white, whichever reads better on `fill`.
pub(super) fn ink_on(fill: egui::Color32) -> egui::Color32 {
    let light =
        0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if light > 150.0 {
        egui::Color32::BLACK
    } else {
        egui::Color32::WHITE
    }
}
