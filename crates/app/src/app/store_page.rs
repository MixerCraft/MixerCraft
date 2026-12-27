//! The profile store page, and the first-run prompt shown when no profile is installed.
//! (A child module of `app`, so it can use the app's private state.)

use super::*;
use crate::online::{self, Catalog, Job, Msg, Online, StoreEntry};
use crate::plugin_index::PluginCatalog;

/// What is known about a card's picture.
pub(super) enum Pic {
    Loading,
    Missing,
    Ready(egui::TextureHandle),
}

/// How far loading a store catalogue has got.
#[derive(Default)]
pub(super) enum CatalogState {
    #[default]
    NotLoaded,
    Loading,
    Failed(String),
    Ready,
}

/// What the Store page remembers while the app is open.
#[derive(Default)]
pub(super) struct StoreUi {
    pub catalog: Option<Catalog>,
    pub state: CatalogState,
    pub pics: std::collections::HashMap<String, Pic>,
    pub search: String,
    pub maker: String,
    /// Names being downloaded right now.
    pub busy: std::collections::HashSet<String>,
    pub online: Option<Online>,
    /// Results handed over directly (used by the tests).
    pub inbox: Vec<Msg>,
    /// Which half of the store is showing.
    pub tab: StoreTab,
    pub plugins: PluginStoreUi,
}

/// The two halves of the Store.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum StoreTab {
    #[default]
    Profiles,
    Plugins,
}

/// What the plugin half of the Store remembers.
#[derive(Default)]
pub(super) struct PluginStoreUi {
    pub catalog: Option<PluginCatalog>,
    pub state: CatalogState,
    pub search: String,
    pub tag: String,
    /// Plugin ids being downloaded right now.
    pub busy: std::collections::HashSet<String>,
    /// Store icons turned into textures, by plugin id, with the data each was made from.
    pub icons: std::collections::HashMap<String, (String, Option<egui::TextureHandle>)>,
}

/// The last profile catalogue downloaded, shown while offline.
const CACHE_FILE: &str = "profile-store-index.json";
/// The last plugin catalogue downloaded.
pub(super) const PLUGIN_CACHE_FILE: &str = "plugin-store-index.json";
/// Width of a profile card.
const CARD_W: f32 = 236.0;
/// Inner height of a card; every card is exactly this tall.
const CARD_H: f32 = 252.0;
/// Width of a card with its margin and outline.
const CARD_OUTER_W: f32 = CARD_W + 18.0;

impl MixerCraft {
    /// The background downloader, started on first use.
    pub(super) fn online(&mut self, ctx: &egui::Context) -> &Online {
        let ui = &mut self.store_ui;
        ui.online.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Online::start(move || ctx.request_repaint())
        })
    }

    /// Ask the store for its catalogue (and show the copy kept from last time meanwhile).
    pub(super) fn refresh_store(&mut self, ctx: &egui::Context) {
        if self.store_ui.catalog.is_none()
            && let Ok(bytes) = std::fs::read(self.paths.settings.join(CACHE_FILE))
            && let Ok(entries) = online::parse_index(&bytes)
        {
            self.store_ui.catalog = Some(Catalog {
                base: online::SITE_BASE.into(),
                entries,
                cached: true,
            });
        }
        self.store_ui.state = CatalogState::Loading;
        self.online(ctx).send(Job::Catalog);
    }

    /// Per-frame: take whatever the worker has finished.
    pub(super) fn poll_online(&mut self, ctx: &egui::Context) {
        let mut msgs: Vec<Msg> = std::mem::take(&mut self.store_ui.inbox);
        if let Some(o) = &self.store_ui.online {
            msgs.extend(o.results.try_iter());
        }
        for msg in msgs {
            match msg {
                Msg::Catalog(Ok((catalog, raw))) => {
                    if let Some(raw) = raw {
                        let _ = std::fs::write(self.paths.settings.join(CACHE_FILE), raw);
                    }
                    // Pictures may have changed upstream.
                    self.store_ui.pics.retain(|_, p| matches!(p, Pic::Ready(_)));
                    self.store_ui.catalog = Some(catalog);
                    self.store_ui.state = CatalogState::Ready;
                }
                Msg::Catalog(Err(e)) => {
                    self.store_ui.state = CatalogState::Failed(e);
                }
                Msg::PluginCatalog(Ok((catalog, raw))) => {
                    let _ = std::fs::write(self.paths.settings.join(PLUGIN_CACHE_FILE), raw);
                    self.store_ui.plugins.catalog = Some(catalog);
                    self.store_ui.plugins.state = CatalogState::Ready;
                    self.plugin_check_finished(None);
                }
                Msg::PluginCatalog(Err(e)) => {
                    diag::step(&format!("Couldn't load the plugin store: {e}"));
                    self.plugin_check_finished(Some(&e));
                    self.store_ui.plugins.state = CatalogState::Failed(e);
                }
                Msg::Plugin { info, result } => self.finish_plugin_install(&info, result),
                Msg::Image { name, result } => {
                    let pic = match result {
                        Ok((w, h, rgba)) => Pic::Ready(ctx.load_texture(
                            format!("store-{name}"),
                            egui::ColorImage::from_rgba_unmultiplied(
                                [w as usize, h as usize],
                                &rgba,
                            ),
                            egui::TextureOptions::LINEAR,
                        )),
                        Err(_) => Pic::Missing,
                    };
                    self.store_ui.pics.insert(name, pic);
                }
                Msg::Profile {
                    entry,
                    replace,
                    result,
                } => {
                    self.store_ui.busy.remove(&entry.name);
                    match result.and_then(|text| self.profile_store.install_text(&text, replace)) {
                        Ok((p, skipped)) => {
                            let first = self.profiles.is_empty();
                            let sha = entry.sha256.clone();
                            let name = entry.name.clone();
                            self.store.update(|s| {
                                s.store.installed.insert(name, sha);
                            });
                            self.refresh_profiles();
                            let note = if skipped == 0 {
                                String::new()
                            } else {
                                format!(" ({skipped} things couldn't be imported)")
                            };
                            if self.view.as_ref().is_some_and(|v| v.profile.name == p.name) {
                                self.view = None;
                            }
                            if first || replace && self.engine.profile().name == p.name {
                                self.switch_profile(p.clone());
                            }
                            self.notify(format!("Installed “{}”{note}", p.name));
                        }
                        Err(e) if e == crate::online::UNREACHABLE => self.notify(e),
                        Err(e) => self.notify(crate::problem::report(
                            &format!("Couldn't install “{}”", entry.name),
                            e,
                        )),
                    }
                }
            }
        }
    }

    /// Download a profile from the store and save it.
    fn install_entry(&mut self, ctx: &egui::Context, entry: &StoreEntry, replace: bool) {
        let Some(base) = self.store_ui.catalog.as_ref().map(|c| c.base.clone()) else {
            return;
        };
        self.store_ui.busy.insert(entry.name.clone());
        self.online(ctx).send(Job::Profile {
            entry: Box::new(entry.clone()),
            base,
            replace,
        });
    }

    /// Draw the Store page.
    pub(super) fn store_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.store_ui.tab, StoreTab::Profiles, "Profiles");
            ui.selectable_value(&mut self.store_ui.tab, StoreTab::Plugins, "Plugins");
        });
        ui.separator();
        match self.store_ui.tab {
            StoreTab::Profiles => self.profile_store_tab(ui),
            StoreTab::Plugins => self.plugin_store_tab(ui),
        }
    }

    /// Draw the Profiles tab of the Store.
    fn profile_store_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        let ctx = ui.ctx().clone();
        if matches!(self.store_ui.state, CatalogState::NotLoaded) {
            self.refresh_store(&ctx);
        }
        ui.horizontal(|ui| {
            ui.heading("Profile store");
            if ui
                .add_enabled(
                    !matches!(self.store_ui.state, CatalogState::Loading),
                    egui::Button::new("Refresh"),
                )
                .clicked()
            {
                self.refresh_store(&ctx);
            }
            match &self.store_ui.state {
                CatalogState::Loading => {
                    ui.spinner();
                    ui.label(RichText::new("Loading…").color(pal.muted));
                }
                CatalogState::Ready => {
                    let n = self
                        .store_ui
                        .catalog
                        .as_ref()
                        .map_or(0, |c| c.entries.len());
                    ui.label(RichText::new(format!("{n} profiles")).color(pal.muted));
                }
                _ => {}
            }
        });
        ui.label(
            RichText::new(
                "Ready-made profiles for MIDI controllers, from the MixerCraft-Profiles collection. Install one and it appears under Profiles.",
            )
            .small()
            .color(pal.muted),
        );
        if let CatalogState::Failed(e) = &self.store_ui.state {
            let shown = if self.store_ui.catalog.is_some() {
                format!("{e}. Showing the copy from last time.")
            } else {
                e.clone()
            };
            ui.label(RichText::new(shown).color(pal.warn));
        }
        ui.separator();

        let Some(catalog) = self.store_ui.catalog.clone() else {
            if !matches!(self.store_ui.state, CatalogState::Loading) {
                ui.label("Nothing to show yet. Check your internet connection and press Refresh, or import a profile from a file on the Profiles page.");
            }
            return;
        };
        let mut makers: Vec<String> = catalog
            .entries
            .iter()
            .map(|e| e.manufacturer.clone())
            .collect();
        makers.sort_by_key(|m| m.to_lowercase());
        makers.dedup();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.store_ui.search)
                    .hint_text("Search by device, maker or feature…")
                    .desired_width(300.0),
            );
            egui::ComboBox::from_id_salt("store_maker")
                .icon(crate::widgets::chevron)
                .selected_text(if self.store_ui.maker.is_empty() {
                    "All makers".to_string()
                } else {
                    self.store_ui.maker.clone()
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.store_ui.maker, String::new(), "All makers");
                    for m in &makers {
                        ui.selectable_value(&mut self.store_ui.maker, m.clone(), m);
                    }
                });
        });
        ui.add_space(6.0);

        let q = self.store_ui.search.trim().to_lowercase();
        let shown: Vec<&StoreEntry> = catalog
            .entries
            .iter()
            .filter(|e| self.store_ui.maker.is_empty() || e.manufacturer == self.store_ui.maker)
            .filter(|e| {
                q.is_empty()
                    || [
                        &e.name,
                        &e.manufacturer,
                        &e.model,
                        &e.description,
                        &e.author,
                        e.input.as_deref().unwrap_or(""),
                        &e.tags.join(" "),
                    ]
                    .iter()
                    .any(|f| f.to_lowercase().contains(&q))
            })
            .collect();
        if shown.is_empty() {
            ui.label(RichText::new("No profiles match your search.").color(pal.muted));
        }
        let mut action: Option<(StoreEntry, bool)> = None;
        let mut use_profile: Option<String> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                // Rows are laid out by hand so every card is the same size and none runs off the edge.
                let gap = ui.spacing().item_spacing.x;
                let per_row =
                    (((ui.available_width() + gap) / (CARD_OUTER_W + gap)).floor() as usize).max(1);
                for row in shown.chunks(per_row) {
                    ui.horizontal_top(|ui| {
                        for e in row {
                            self.store_card(ui, &ctx, &catalog, e, &mut action, &mut use_profile);
                        }
                    });
                }
            });
        if let Some((entry, replace)) = action {
            self.install_entry(&ctx, &entry, replace);
        }
        if let Some(name) = use_profile
            && let Some(p) = self.profiles.iter().find(|p| p.name == name).cloned()
        {
            self.switch_profile(p);
            self.page = Page::Mixer;
        }
    }

    /// One profile in the store.
    #[allow(clippy::too_many_arguments)]
    fn store_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        catalog: &Catalog,
        e: &StoreEntry,
        action: &mut Option<(StoreEntry, bool)>,
        use_profile: &mut Option<String>,
    ) {
        let pal = self.style.palette.clone();
        let installed = self.profiles.iter().any(|p| p.name == e.name);
        let recorded = self.store.get().store.installed.get(&e.name).cloned();
        let update = installed
            && recorded
                .as_ref()
                .is_some_and(|r| !e.sha256.is_empty() && *r != e.sha256);
        let busy = self.store_ui.busy.contains(&e.name);

        // Fetch the picture the first time the card is drawn.
        if let Some(img) = &e.image
            && !self.store_ui.pics.contains_key(&e.name)
            && !catalog.cached
        {
            self.store_ui.pics.insert(e.name.clone(), Pic::Loading);
            self.online(ctx).send(Job::Image {
                name: e.name.clone(),
                url: online::url_for(&catalog.base, img),
            });
        }

        egui::Frame::new()
            .fill(pal.raised)
            .stroke(Stroke::new(1.0, pal.divider))
            .corner_radius(f32::from(pal.radius) + 4.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.set_width(CARD_W);
                ui.set_height(CARD_H);
                // The row is horizontal; the card's contents run top to bottom.
                ui.vertical(|ui| {
                    let pic_box = egui::vec2(CARD_W, 118.0);
                    match self.store_ui.pics.get(&e.name) {
                        Some(Pic::Ready(tex)) => {
                            ui.add_sized(
                                pic_box,
                                egui::Image::new(tex)
                                    .fit_to_exact_size(pic_box)
                                    .maintain_aspect_ratio(true),
                            );
                        }
                        other => {
                            let (rect, _) = ui.allocate_exact_size(pic_box, egui::Sense::hover());
                            ui.painter()
                                .rect_filled(rect, f32::from(pal.radius), pal.sunken);
                            let text = if matches!(other, Some(Pic::Loading)) {
                                "…"
                            } else {
                                "No picture"
                            };
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                text,
                                egui::FontId::proportional(13.0),
                                pal.faint,
                            );
                        }
                    }
                    ui.add_space(6.0);
                    // One line each, cut with an ellipsis (the full text is in the tooltip), so every
                    // card has the same height.
                    let line = |ui: &mut egui::Ui, text: RichText| {
                        let full = text.text().to_string();
                        ui.add(egui::Label::new(text).truncate())
                            .on_hover_text(full);
                    };
                    line(ui, RichText::new(&e.manufacturer).small().color(pal.muted));
                    line(
                        ui,
                        RichText::new(if e.model.is_empty() {
                            &e.name
                        } else {
                            &e.model
                        })
                        .strong()
                        .size(16.0),
                    );
                    line(
                        ui,
                        RichText::new(format!(
                            "{} groups · {} faders/knobs · {} buttons",
                            e.groups, e.faders, e.buttons
                        ))
                        .small()
                        .color(pal.muted),
                    );
                    let description = if e.description.is_empty() {
                        " "
                    } else {
                        &e.description
                    };
                    ui.add(egui::Label::new(RichText::new(description).small()).truncate())
                        .on_hover_text(&e.description);
                    line(
                        ui,
                        RichText::new(format!(
                            "by {} · v{}",
                            if e.author.is_empty() {
                                "MixerCraft"
                            } else {
                                &e.author
                            },
                            e.version
                        ))
                        .small()
                        .color(pal.faint),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if busy {
                            ui.spinner();
                            ui.label("Installing…");
                        } else if update {
                            if ui
                                .button("Update")
                                .on_hover_text(
                                    "Replace your copy with the newer version from the store",
                                )
                                .clicked()
                            {
                                *action = Some((e.clone(), true));
                            }
                            if ui.button("Use").clicked() {
                                *use_profile = Some(e.name.clone());
                            }
                        } else if installed {
                            ui.label(RichText::new("Installed").color(pal.good));
                            if ui.button("Use").clicked() {
                                *use_profile = Some(e.name.clone());
                            }
                        } else if ui
                            .add(
                                egui::Button::new(RichText::new("Install").color(pal.on_accent))
                                    .fill(pal.accent),
                            )
                            .clicked()
                        {
                            *action = Some((e.clone(), false));
                        }
                    });
                });
            });
    }

    /// Shown instead of the Mixer and Buttons pages when there is no profile at all.
    pub(super) fn no_profile_prompt(&mut self, ui: &mut egui::Ui) {
        let choice = self.empty_prompt(
            ui,
            "Choose a profile for your controller",
            "A profile tells MixerCraft which faders, knobs and buttons your device has. You have none yet.",
            &[
                ("Browse the store", "Download a ready-made profile for your device"),
                ("Import from a file…", "A profile (.json)"),
                ("Create a new profile", "Start from a blank profile and set it up yourself"),
            ],
        );
        match choice {
            Some(0) => self.open_store(StoreTab::Profiles),
            Some(1) if self.dialog.is_none() => {
                self.dialog = Some(dialogs::open_file(
                    Purpose::ImportProfile,
                    "Profile",
                    &["json"],
                ));
            }
            Some(2) => {
                self.new_profile();
                self.page = Page::Profiles;
            }
            _ => {}
        }
    }

    /// Shown on the Plugins page when no plugin is installed.
    pub(super) fn no_plugin_prompt(&mut self, ui: &mut egui::Ui) {
        let choice = self.empty_prompt(
            ui,
            "Add a plugin",
            "Plugins add faders, buttons and pages of their own, for apps such as Discord and OBS Studio and for your lights. You have none yet.",
            &[
                ("Browse the store", "Find and install plugins"),
                ("Install from a file…", "A .mc or .midiMixerPlugin file"),
            ],
        );
        match choice {
            Some(0) => self.open_store(StoreTab::Plugins),
            Some(1) if self.dialog.is_none() => {
                self.dialog = Some(dialogs::open_file(
                    Purpose::InstallPlugin,
                    "MixerCraft or MIDI Mixer plugin",
                    &["mc", "midiMixerPlugin"],
                ));
            }
            _ => {}
        }
    }

    /// Go to one of the Store's tabs.
    fn open_store(&mut self, tab: StoreTab) {
        self.store_ui.tab = tab;
        self.page = Page::Store;
    }

    /// A centred heading, a line of explanation and a row of large buttons, the first one
    /// highlighted. Returns the number of the button pressed.
    fn empty_prompt(
        &self,
        ui: &mut egui::Ui,
        title: &str,
        text: &str,
        buttons: &[(&str, &str)],
    ) -> Option<usize> {
        let pal = self.style.palette.clone();
        let mut pressed = None;
        ui.vertical_centered(|ui| {
            ui.add_space(60.0);
            ui.heading(title);
            ui.add_space(6.0);
            ui.label(RichText::new(text).color(pal.muted));
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                let count = buttons.len() as f32;
                let total = count * 200.0 + (count - 1.0) * ui.spacing().item_spacing.x;
                ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
                for (i, (label, hover)) in buttons.iter().enumerate() {
                    let button = if i == 0 {
                        egui::Button::new(RichText::new(*label).color(pal.on_accent))
                            .fill(pal.accent)
                    } else {
                        egui::Button::new(*label)
                    };
                    if ui
                        .add_sized([200.0, 44.0], button)
                        .on_hover_text(*hover)
                        .clicked()
                    {
                        pressed = Some(i);
                    }
                }
            });
        });
        pressed
    }
}
