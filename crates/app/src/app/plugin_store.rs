//! The plugin store: browse the MixerCraft-Plugins collection, search it, and install a plugin with
//! one click. (A child module of `app`, so it can use the app's private state.)

use super::store_page::{CatalogState, PLUGIN_CACHE_FILE};
use super::*;
use crate::online::Job;
use crate::plugin_index::{self as pi, PluginCatalog, PluginInfo, Standing};

/// Inner width of a plugin card.
const CARD_W: f32 = 300.0;
/// Inner height of a plugin card.
const CARD_H: f32 = 140.0;
/// Width of a card with its margin.
const CARD_OUTER_W: f32 = CARD_W + 18.0;

impl MixerCraft {
    /// Ask the store for its catalogue (showing the copy kept from last time meanwhile).
    pub(super) fn refresh_plugin_store(&mut self, ctx: &egui::Context) {
        if self.store_ui.plugins.catalog.is_none()
            && let Ok(bytes) = std::fs::read(self.paths.settings.join(PLUGIN_CACHE_FILE))
            && let Ok(plugins) = pi::parse_index(&bytes)
        {
            self.store_ui.plugins.catalog = Some(PluginCatalog {
                base: pi::SITE_BASE.into(),
                plugins,
                cached: true,
            });
        }
        self.store_ui.plugins.state = CatalogState::Loading;
        self.online(ctx).send(Job::PluginCatalog);
    }

    /// Download a plugin from the store, check it and install it.
    pub(super) fn install_from_store(&mut self, ctx: &egui::Context, info: &PluginInfo) {
        let Some(base) = self
            .store_ui
            .plugins
            .catalog
            .as_ref()
            .map(|c| c.base.clone())
        else {
            return;
        };
        self.store_ui.plugins.busy.insert(info.id.clone());
        self.online(ctx).send(Job::Plugin {
            info: Box::new(info.clone()),
            base,
        });
    }

    /// A download finished: install it (replacing an older copy, and restarting it if it was running).
    pub(super) fn finish_plugin_install(
        &mut self,
        info: &PluginInfo,
        result: Result<Vec<u8>, String>,
    ) {
        self.store_ui.plugins.busy.remove(&info.id);
        let bytes = match result {
            Ok(b) => b,
            Err(e) => {
                let why = if e == crate::online::UNREACHABLE {
                    e
                } else {
                    crate::problem::report(&format!("Couldn't download “{}”", info.name), e)
                };
                return self.plugin_install_failed(info, why);
            }
        };
        let ext = if info.file.ends_with(".mc") {
            "mc"
        } else {
            "midiMixerPlugin"
        };
        let _ = std::fs::create_dir_all(&self.paths.plugins);
        let temp = self.paths.plugins.join(format!(".download.{ext}"));
        if let Err(e) = std::fs::write(&temp, &bytes) {
            return self.plugin_install_failed(
                info,
                crate::problem::report("Couldn't save the download", e),
            );
        }
        // A running plugin holds its folder open, so it stops while the files are replaced.
        let old = self.plugins.iter().position(|p| p.id() == info.id);
        let old_dir = old.map(|i| self.plugins[i].installed.dir.clone());
        let was_running = old.is_some_and(|i| self.plugins[i].is_running());
        if let Some(i) = old {
            self.plugins[i].stop();
        }
        let installed = mixercraft_plugin_host::package::install_package_for(
            &temp,
            &self.paths.plugins,
            Some(env!("CARGO_PKG_VERSION")),
        );
        let _ = std::fs::remove_file(&temp);
        match installed {
            // The package must be the plugin the store said it was.
            Ok(p) if p.manifest.id != info.id => {
                let _ = std::fs::remove_dir_all(&p.dir);
                self.plugin_install_failed(
                    info,
                    format!(
                        "“{}” is not what the store listed (it is {}); not installed",
                        info.name, p.manifest.id
                    ),
                );
            }
            Ok(p) => {
                // A copy that was in a differently named folder would hide the new one.
                if let Some(dir) = old_dir
                    && dir != p.dir
                    && dir.starts_with(&self.paths.plugins)
                {
                    let _ = std::fs::remove_dir_all(dir);
                }
                self.after_plugin_installed(&p.manifest.id);
                self.notify(format!(
                    "Installed plugin {} {}",
                    p.manifest.name, p.manifest.version
                ));
            }
            Err(e) => {
                self.plugin_install_failed(
                    info,
                    crate::problem::report(&format!("Couldn't install “{}”", info.name), e),
                );
            }
        }
        if was_running
            && let Some(i) = self.plugins.iter().position(|p| p.id() == info.id)
            && !self.plugins[i].is_running()
        {
            self.start_plugin(i);
        }
    }

    /// Say why a plugin could not be installed, and keep it for the updates window.
    fn plugin_install_failed(&mut self, info: &PluginInfo, why: String) {
        self.plugin_updates
            .failed
            .insert(info.id.clone(), why.clone());
        self.notify(why);
    }

    /// Pick up a freshly installed (or updated) plugin. A copy that was running is stopped before its
    /// files are re-read, then started again.
    pub(super) fn after_plugin_installed(&mut self, id: &str) {
        let mut was_running = false;
        if let Some(i) = self.plugins.iter().position(|p| p.id() == id) {
            was_running = self.plugins[i].is_running();
            self.plugins[i].stop();
            self.plugins.remove(i);
        }
        self.reload_plugins();
        if was_running && let Some(i) = self.plugins.iter().position(|p| p.id() == id) {
            self.start_plugin(i);
        }
    }

    /// Draw the Plugins tab of the Store.
    pub(super) fn plugin_store_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        let ctx = ui.ctx().clone();
        if matches!(self.store_ui.plugins.state, CatalogState::NotLoaded) {
            self.refresh_plugin_store(&ctx);
        }
        ui.horizontal(|ui| {
            ui.heading("Plugin store");
            if ui
                .add_enabled(
                    !matches!(self.store_ui.plugins.state, CatalogState::Loading),
                    egui::Button::new("Refresh"),
                )
                .clicked()
            {
                self.refresh_plugin_store(&ctx);
            }
            match &self.store_ui.plugins.state {
                CatalogState::Loading => {
                    ui.spinner();
                    ui.label(RichText::new("Loading…").color(pal.muted));
                }
                CatalogState::Ready => {
                    let n = self
                        .store_ui
                        .plugins
                        .catalog
                        .as_ref()
                        .map_or(0, |c| c.plugins.len());
                    ui.label(RichText::new(format!("{n} plugins")).color(pal.muted));
                }
                _ => {}
            }
        });
        ui.label(
            RichText::new(
                "Plugins add faders, buttons and screens for other programs (Discord, OBS...). Plugins run code on your computer, so install ones you trust.",
            )
            .small()
            .color(pal.muted),
        );
        if let CatalogState::Failed(e) = &self.store_ui.plugins.state {
            let shown = if self.store_ui.plugins.catalog.is_some() {
                format!("{e}. Showing the copy from last time.")
            } else {
                e.clone()
            };
            ui.label(RichText::new(shown).color(pal.warn));
        }
        ui.separator();

        let Some(catalog) = self.store_ui.plugins.catalog.clone() else {
            if !matches!(self.store_ui.plugins.state, CatalogState::Loading) {
                ui.label("Nothing to show yet. Check your internet connection and press Refresh, or install a .mc or .midiMixerPlugin file from the Plugins page.");
            }
            return;
        };
        let mut tags: Vec<String> = catalog
            .plugins
            .iter()
            .flat_map(|p| p.tags.iter().cloned())
            .collect();
        tags.sort_by_key(|t| t.to_lowercase());
        tags.dedup();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.store_ui.plugins.search)
                    .hint_text("Search plugins…")
                    .desired_width(300.0),
            );
            egui::ComboBox::from_id_salt("plugin_store_tag")
                .icon(crate::widgets::chevron)
                .selected_text(if self.store_ui.plugins.tag.is_empty() {
                    "All tags".to_string()
                } else {
                    self.store_ui.plugins.tag.clone()
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.store_ui.plugins.tag, String::new(), "All tags");
                    for t in &tags {
                        ui.selectable_value(&mut self.store_ui.plugins.tag, t.clone(), t);
                    }
                });
        });
        ui.add_space(6.0);

        let q = self.store_ui.plugins.search.trim().to_lowercase();
        let tag = self.store_ui.plugins.tag.clone();
        let shown: Vec<&PluginInfo> = catalog
            .plugins
            .iter()
            .filter(|p| tag.is_empty() || p.tags.contains(&tag))
            .filter(|p| {
                q.is_empty()
                    || [&p.name, &p.author, &p.description, &p.id, &p.tags.join(" ")]
                        .iter()
                        .any(|f| f.to_lowercase().contains(&q))
            })
            .collect();
        if shown.is_empty() {
            ui.label(RichText::new("No plugins match your search.").color(pal.muted));
        }
        let mut install: Option<PluginInfo> = None;
        let mut open: Option<String> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                let gap = ui.spacing().item_spacing.x;
                let per_row =
                    (((ui.available_width() + gap) / (CARD_OUTER_W + gap)).floor() as usize).max(1);
                for row in shown.chunks(per_row) {
                    ui.horizontal_top(|ui| {
                        for p in row {
                            self.plugin_card(ui, p, &mut install, &mut open);
                        }
                    });
                }
            });
        if let Some(info) = install {
            self.install_from_store(&ctx, &info);
        }
        if let Some(id) = open
            && let Some(i) = self.plugins.iter().position(|p| p.id() == id)
        {
            self.plugin_sel = i;
            self.page = Page::Plugins;
        }
    }

    /// The texture for a plugin's store icon, made the first time it is shown.
    fn plugin_icon(&mut self, ctx: &egui::Context, p: &PluginInfo) -> Option<egui::TextureHandle> {
        let data = p.icon.as_deref()?;
        let icons = &mut self.store_ui.plugins.icons;
        if icons
            .get(&p.id)
            .is_none_or(|(made_from, _)| made_from != data)
        {
            let texture = pi::icon_pixels(data).map(|(size, rgba)| {
                ctx.load_texture(
                    format!("plugin-icon-{}", p.id),
                    egui::ColorImage::from_rgba_unmultiplied(size, &rgba),
                    egui::TextureOptions::LINEAR,
                )
            });
            icons.insert(p.id.clone(), (data.to_string(), texture));
        }
        icons.get(&p.id).and_then(|(_, t)| t.clone())
    }

    /// One plugin in the store.
    fn plugin_card(
        &mut self,
        ui: &mut egui::Ui,
        p: &PluginInfo,
        install: &mut Option<PluginInfo>,
        open: &mut Option<String>,
    ) {
        let pal = self.style.palette.clone();
        let installed_version = self
            .plugins
            .iter()
            .find(|x| x.id() == p.id)
            .map(|x| x.installed.manifest.version.clone());
        let standing = pi::standing(p, installed_version.as_deref());
        let busy = self.store_ui.plugins.busy.contains(&p.id);
        let too_new = p.min_version.as_deref().is_some_and(|v| {
            mixercraft_plugin_host::manifest::version_tuple(v)
                > mixercraft_plugin_host::manifest::version_tuple(env!("CARGO_PKG_VERSION"))
        });
        egui::Frame::new()
            .fill(pal.raised)
            .stroke(Stroke::new(1.0, pal.divider))
            .corner_radius(f32::from(pal.radius) + 4.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.set_width(CARD_W);
                ui.set_height(CARD_H);
                // One column holds the whole card: the card sits in a left-to-right row, and without
                // this the bottom part would be laid out beside the top.
                ui.vertical(|ui| {
                    ui.vertical(|ui| {
                        let icon = self.plugin_icon(ui.ctx(), p);
                        ui.horizontal(|ui| {
                            // The plugin's icon; without one, a tile with its initial.
                            let (rect, _) = ui
                                .allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                            if let Some(t) = &icon {
                                let fit = t.size_vec2() * (44.0 / t.size_vec2().max_elem());
                                egui::Image::new((t.id(), fit))
                                    .paint_at(ui, egui::Rect::from_center_size(rect.center(), fit));
                            } else {
                                ui.painter().rect_filled(
                                    rect,
                                    f32::from(pal.radius) + 2.0,
                                    pal.accent.gamma_multiply(0.25),
                                );
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    p.name
                                        .chars()
                                        .next()
                                        .unwrap_or('?')
                                        .to_uppercase()
                                        .to_string(),
                                    egui::FontId::proportional(22.0),
                                    pal.accent_text,
                                );
                            }
                            ui.vertical(|ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(&p.name).strong().size(16.0))
                                        .truncate(),
                                )
                                .on_hover_text(&p.name);
                                let by = format!(
                                    "{}v{}{}",
                                    if p.author.is_empty() {
                                        String::new()
                                    } else {
                                        format!("{} · ", p.author)
                                    },
                                    p.version,
                                    if p.screens { " · has screens" } else { "" }
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(by.clone()).small().color(pal.muted),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(by);
                            });
                        });
                        ui.add_space(4.0);
                        // Up to four lines of description; the whole text is in the tooltip.
                        ui.add(
                            egui::Label::new(RichText::new(&p.description).small())
                                .wrap_mode(egui::TextWrapMode::Wrap),
                        )
                        .on_hover_text(&p.description);
                    });
                    // Buttons and tags live at the bottom of the card, whatever the description's length.
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                        ui.horizontal(|ui| {
                            if busy {
                                ui.spinner();
                                ui.label("Installing…");
                            } else if too_new {
                                ui.label(
                                    RichText::new(format!(
                                        "Needs MixerCraft {} or newer",
                                        p.min_version.clone().unwrap_or_default()
                                    ))
                                    .color(pal.warn),
                                );
                            } else {
                                match standing {
                                    Standing::NotInstalled => {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Install").color(pal.on_accent),
                                                )
                                                .fill(pal.accent),
                                            )
                                            .clicked()
                                        {
                                            *install = Some(p.clone());
                                        }
                                    }
                                    Standing::UpdateAvailable => {
                                        if ui.button("Update").clicked() {
                                            *install = Some(p.clone());
                                        }
                                        if ui.button("Open").clicked() {
                                            *open = Some(p.id.clone());
                                        }
                                    }
                                    Standing::UpToDate => {
                                        ui.label(RichText::new("Installed").color(pal.good));
                                        if ui.button("Open").clicked() {
                                            *open = Some(p.id.clone());
                                        }
                                    }
                                }
                            }
                            if let Some(h) = &p.homepage
                                && ui.button("Website").clicked()
                            {
                                crate::online::open_url(h);
                            }
                        });
                        if !p.tags.is_empty() {
                            let t = p.tags.join(" · ");
                            ui.add(
                                egui::Label::new(RichText::new(t.clone()).small().color(pal.faint))
                                    .truncate(),
                            )
                            .on_hover_text(t);
                        }
                    });
                });
            });
    }
}
