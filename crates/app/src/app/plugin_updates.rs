//! Looking for newer versions of installed plugins, and the "Plugin updates" window.
//!
//! The versions come from the plugin store's catalogue, and an update is installed the same way as
//! a plugin from the store. (A child module of `app`, so it can use the app's private state.)

use super::store_page::CatalogState;
use super::*;
use crate::plugin_index::{self as pi, PluginInfo, Standing};
use std::collections::BTreeMap;

/// How often a program left running looks again.
const RECHECK: Duration = Duration::from_secs(24 * 60 * 60);

/// Where the plugin update check has got to.
#[derive(Default)]
pub(super) struct PluginUpdates {
    /// Whether the "Plugin updates" window should be shown.
    pub show: bool,
    /// The plugins the window lists.
    pub listed: Vec<String>,
    /// A check is waiting for the store to answer.
    pub checking: bool,
    /// Set for a check the user started: skipped versions are offered again.
    asked: bool,
    last_check: Option<Instant>,
    /// What the last check found, for the settings tab.
    pub status: String,
    /// Why an update failed, by plugin id.
    pub failed: BTreeMap<String, String>,
}

/// A newer version of an installed plugin.
pub(super) struct PluginUpdate {
    pub info: PluginInfo,
    /// The version installed now.
    pub installed: String,
    /// Set when the new version needs a newer MixerCraft than this one.
    pub needs: Option<String>,
}

impl MixerCraft {
    /// Installed plugins that the store has a newer version of.
    pub(super) fn plugin_updates_found(&self) -> Vec<PluginUpdate> {
        use mixercraft_plugin_host::manifest::version_tuple;
        let Some(catalog) = &self.store_ui.plugins.catalog else {
            return Vec::new();
        };
        self.plugins
            .iter()
            .filter_map(|p| {
                let info = catalog.plugins.iter().find(|i| i.id == p.id())?;
                let installed = &p.installed.manifest.version;
                (pi::standing(info, Some(installed)) == Standing::UpdateAvailable).then(|| {
                    PluginUpdate {
                        info: info.clone(),
                        installed: installed.clone(),
                        needs: info
                            .min_version
                            .clone()
                            .filter(|v| version_tuple(v) > version_tuple(crate::update::CURRENT)),
                    }
                })
            })
            .collect()
    }

    /// Start the automatic check when it is due: at start, then daily.
    pub(super) fn poll_plugin_updates(&mut self, ctx: &egui::Context) {
        let due = self
            .plugin_updates
            .last_check
            .is_none_or(|t| t.elapsed() >= RECHECK);
        // Tests never go to the network by themselves.
        if due
            && !cfg!(test)
            && !diag::safe_mode()
            && !self.plugins.is_empty()
            && self.store.get().updates.check
        {
            self.check_plugin_updates(ctx, false);
        }
    }

    /// Ask the store what is new. `asked` is true when the user pressed a button.
    pub(super) fn check_plugin_updates(&mut self, ctx: &egui::Context, asked: bool) {
        self.plugin_updates.asked = asked;
        self.plugin_updates.checking = true;
        self.plugin_updates.last_check = Some(Instant::now());
        self.plugin_updates.status = "Checking…".into();
        if !matches!(self.store_ui.plugins.state, CatalogState::Loading) {
            self.refresh_plugin_store(ctx);
        }
    }

    /// The store answered (or could not be reached): act on a waiting check.
    pub(super) fn plugin_check_finished(&mut self, error: Option<&str>) {
        if !std::mem::take(&mut self.plugin_updates.checking) {
            return;
        }
        let asked = self.plugin_updates.asked;
        if let Some(e) = error {
            self.plugin_updates.status = format!("Could not check for plugin updates: {e}");
            if asked {
                self.notify(self.plugin_updates.status.clone());
            }
            return;
        }
        let found = self.plugin_updates_found();
        self.plugin_updates.status = match found.len() {
            0 => "Your plugins are up to date.".into(),
            1 => "1 plugin has a newer version.".into(),
            n => format!("{n} plugins have newer versions."),
        };
        // An automatic check only speaks up for something that can be installed and hasn't been
        // skipped.
        let skipped = self.store.get().updates.skipped_plugins.clone();
        let offer: Vec<String> = found
            .into_iter()
            .filter(|u| {
                asked || (u.needs.is_none() && skipped.get(&u.info.id) != Some(&u.info.version))
            })
            .map(|u| u.info.id)
            .collect();
        if !offer.is_empty() {
            self.plugin_updates.listed = offer;
            self.plugin_updates.failed.clear();
            self.plugin_updates.show = true;
        } else if asked {
            self.notify(self.plugin_updates.status.clone());
        }
    }

    /// The "Plugin updates" window. It waits for the program's own update window to close.
    pub(super) fn plugin_update_window(&mut self, ui: &mut egui::Ui) {
        if !self.plugin_updates.show || self.updater.show {
            return;
        }
        let pal = self.style.palette.clone();
        let found: Vec<PluginUpdate> = self
            .plugin_updates_found()
            .into_iter()
            .filter(|u| self.plugin_updates.listed.contains(&u.info.id))
            .collect();
        let busy = |id: &str| self.store_ui.plugins.busy.contains(id);
        let working = found.iter().any(|u| busy(&u.info.id));
        let mut install: Vec<PluginInfo> = Vec::new();
        let mut skip = false;
        let mut close = false;
        let modal =
            egui::Modal::new(ui.make_persistent_id("plugin_updates")).show(ui.ctx(), |ui| {
                ui.set_width(430.0);
                close = crate::widgets::dialog_header(ui, "Plugin updates");
                if found.is_empty() {
                    ui.label("Your plugins are up to date.");
                }
                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for u in &found {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&u.info.name).strong());
                                    ui.label(
                                        RichText::new(format!(
                                            "{} to {}",
                                            u.installed, u.info.version
                                        ))
                                        .small()
                                        .color(pal.muted),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if let Some(v) = &u.needs {
                                            ui.label(
                                                RichText::new(format!("Needs MixerCraft {v}"))
                                                    .color(pal.warn),
                                            );
                                        } else if busy(&u.info.id) {
                                            ui.spinner();
                                        } else if ui.button("Update").clicked() {
                                            install.push(u.info.clone());
                                        }
                                    },
                                );
                            });
                            if let Some(why) = self.plugin_updates.failed.get(&u.info.id) {
                                ui.label(RichText::new(why).small().color(pal.warn));
                            }
                            ui.add_space(6.0);
                        }
                    });
                ui.add_space(12.0);
                let row = egui::vec2(ui.available_width(), 36.0);
                let layout = egui::Layout::right_to_left(egui::Align::Center);
                ui.allocate_ui_with_layout(row, layout, |ui| {
                    let fill = ui.visuals().selection.stroke.color;
                    let ink = super::updates::ink_on(fill);
                    let ready: Vec<&PluginUpdate> =
                        found.iter().filter(|u| u.needs.is_none()).collect();
                    if ready.is_empty() {
                        if ui
                            .add(crate::widgets::primary("Close", fill, ink))
                            .clicked()
                        {
                            close = true;
                        }
                        return;
                    }
                    if ui
                        .add_enabled(!working, crate::widgets::primary("Update all", fill, ink))
                        .clicked()
                    {
                        install = ready.iter().map(|u| u.info.clone()).collect();
                    }
                    ui.add_space(6.0);
                    if ui
                        .add_enabled(!working, crate::widgets::secondary("Skip"))
                        .on_hover_text("Don't mention these versions again")
                        .clicked()
                    {
                        skip = true;
                    }
                });
            });
        if skip {
            let versions: Vec<(String, String)> = found
                .iter()
                .map(|u| (u.info.id.clone(), u.info.version.clone()))
                .collect();
            self.store
                .update(|p| p.updates.skipped_plugins.extend(versions));
        }
        if skip || close || modal.should_close() {
            self.plugin_updates.show = false;
        }
        for info in install {
            self.plugin_updates.failed.remove(&info.id);
            self.install_from_store(ui.ctx(), &info);
        }
    }
}
