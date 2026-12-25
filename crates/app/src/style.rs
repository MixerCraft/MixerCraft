//! ArtCraft styling: MixerCraft follows the Craft suite's theme.
//!
//! `craft-theme-store` holds the suite-wide selection (`ArtCraft/themes` in the local config folder),
//! `craft-theme` turns it into semantic tokens, and this module maps those tokens onto egui. Change the
//! theme in any Craft app and MixerCraft picks it up within a few seconds. With no selection it uses
//! the suite default (`craft.artcraft`).
//!
//! This is the token layer only: it does not install the full craft-ui runtime (which takes over the
//! window's keyboard routing) and so keeps the app's own egui widgets.

use crate::prefs::Appearance;
use craft_theme::selection::{
    AppDefaults, ComponentSet, ModeChoice, SuiteChoice, SystemAppearance, ThemePair,
};
use craft_theme::{AppId, AppSizes, Mode, Rgba, Size, ThemeId, Tokens, resolve_selection};
use craft_theme_store::{Store, StoreOptions, SuiteDir};
use eframe::egui::{self, Color32, CornerRadius, Stroke};
use std::path::Path;
use std::time::{Duration, Instant};

/// The colours the app draws with, resolved from the suite theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub panel: Color32,
    pub raised: Color32,
    pub sunken: Color32,
    pub control: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub selected: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub disabled: Color32,
    pub on_accent: Color32,
    pub divider: Color32,
    pub edge: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub bad: Color32,
    pub radius: u8,
}

/// Convert a theme colour.
fn c(r: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(r.0[0], r.0[1], r.0[2], r.0[3])
}

impl Palette {
    /// Take the colours from a theme.
    fn from_tokens(t: &Tokens) -> Self {
        let get = |path: &str, fallback: Color32| {
            craft_theme::ColorToken::from_path(path).map_or(fallback, |tok| c(t.color(tok)))
        };
        let f = Palette::fallback();
        Self {
            panel: get("surface.panel", f.panel),
            raised: get("surface.raised", f.raised),
            sunken: get("surface.sunken", f.sunken),
            control: get("surface.control", f.control),
            hover: get("state.hover", f.hover),
            pressed: get("state.pressed", f.pressed),
            selected: get("state.selected", f.selected),
            text: get("text.normal", f.text),
            muted: get("text.muted", f.muted),
            faint: get("text.faint", f.faint),
            disabled: get("text.disabled", f.disabled),
            on_accent: get("text.on_accent", f.on_accent),
            divider: get("line.divider", f.divider),
            edge: get("line.control_edge", f.edge),
            accent: get("accent.solid", f.accent),
            accent_text: get("accent.text", f.accent_text),
            good: get("status.good.fg", f.good),
            warn: get("status.warn.fg", f.warn),
            bad: get("status.bad.fg", f.bad),
            radius: t.shape.radius.control.round().clamp(0.0, 20.0) as u8,
        }
    }

    /// Used before a theme resolves, or if one can't.
    pub fn fallback() -> Self {
        let g = Color32::from_gray;
        Self {
            panel: g(40),
            raised: g(50),
            sunken: g(28),
            control: g(58),
            hover: g(70),
            pressed: g(80),
            selected: Color32::from_rgb(52, 84, 140),
            text: g(235),
            muted: g(180),
            faint: g(140),
            disabled: g(105),
            on_accent: Color32::WHITE,
            divider: g(64),
            edge: g(90),
            accent: Color32::from_rgb(90, 140, 240),
            accent_text: Color32::from_rgb(140, 180, 255),
            good: Color32::from_rgb(80, 190, 110),
            warn: Color32::from_rgb(240, 180, 80),
            bad: Color32::from_rgb(230, 100, 90),
            radius: 4,
        }
    }

    /// Make egui draw with these colours and MixerCraft's shapes.
    pub fn apply(&self, ctx: &egui::Context) {
        let dark = luminance(self.panel) < 128.0;
        let mut v = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        let radius = self.radius.max(8);
        let r = CornerRadius::same(radius);
        v.panel_fill = self.panel;
        v.window_fill = self.raised;
        v.extreme_bg_color = self.sunken;
        v.faint_bg_color = self.raised;
        v.window_stroke = Stroke::new(1.0, self.divider);
        v.window_corner_radius = CornerRadius::same(radius.saturating_add(8));
        v.window_shadow = egui::Shadow {
            offset: [0, 14],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 130 } else { 55 }),
        };
        v.popup_shadow = egui::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 110 } else { 40 }),
        };
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        v.menu_corner_radius = r;
        v.hyperlink_color = self.accent_text;
        v.warn_fg_color = self.warn;
        v.error_fg_color = self.bad;
        v.selection.bg_fill = self.selected;
        v.selection.stroke = Stroke::new(1.0, self.accent);

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = self.panel;
        w.noninteractive.weak_bg_fill = self.panel;
        w.noninteractive.bg_stroke = Stroke::new(1.0, self.divider);
        w.noninteractive.fg_stroke = Stroke::new(1.0, self.text);
        w.noninteractive.corner_radius = r;
        for (state, fill, stroke) in [
            (&mut w.inactive, self.control, self.divider),
            (&mut w.hovered, self.hover, self.accent),
            (&mut w.active, self.pressed, self.accent),
            (&mut w.open, self.pressed, self.accent),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, stroke);
            state.fg_stroke = Stroke::new(1.0, self.text);
            state.corner_radius = r;
        }
        ctx.set_visuals(v);
        ctx.all_styles_mut(|st| {
            st.spacing.item_spacing = egui::vec2(8.0, 7.0);
            st.spacing.button_padding = egui::vec2(12.0, 6.0);
            st.spacing.interact_size.y = 30.0;
            st.spacing.slider_rail_height = 6.0;
            st.spacing.window_margin = egui::Margin::same(20);
            st.spacing.menu_margin = egui::Margin::same(8);
            // Scroll bars are always drawn (not only when the pointer is near), so it is clear when a page scrolls.
            st.spacing.scroll = egui::style::ScrollStyle::solid();
            // One set of sizes for the whole program, so no two screens disagree.
            for (style, size) in [
                (egui::TextStyle::Heading, 23.0),
                (egui::TextStyle::Body, 14.0),
                (egui::TextStyle::Button, 14.0),
                (egui::TextStyle::Small, 12.0),
            ] {
                st.text_styles
                    .insert(style, egui::FontId::proportional(size));
            }
            st.text_styles
                .insert(egui::TextStyle::Monospace, egui::FontId::monospace(13.0));
        });
    }
}

/// How bright a colour looks (0 to 255).
fn luminance(c: Color32) -> f32 {
    0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())
}

/// A theme the user can pick.
#[derive(Clone, Debug)]
pub struct ThemeInfo {
    pub id: String,
    pub name: String,
    /// Created by the user (in the Themes folder), so it can be deleted.
    pub custom: bool,
}

/// The current theme and the themes that can be chosen.
pub struct Style {
    /// MixerCraft's own theme library: the `Themes` folder beside the program.
    local: Store,
    /// The theme chosen for the whole ArtCraft suite, read only when "follow the suite" is on.
    suite: Option<Store>,
    app: AppId,
    defaults: AppDefaults,
    appearance: Appearance,
    last_poll: Instant,
    dirty: bool,
    shown_key: String,
    library: Vec<ThemeInfo>,
    pub palette: Palette,
    /// Name of the theme in use, for the settings page.
    pub theme_name: String,
}

/// A colour as "#rrggbb".
fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// A theme name made safe for use as an id.
fn slug(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let s = s
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if s.is_empty() { "custom".into() } else { s }
}

/// The text of an ArtCraft theme file (`craft-design-theme` v1) made from two seed colours. Light and dark
/// variants and every other colour are derived by the theme engine.
pub fn theme_file(id: &str, name: &str, accent: Color32, neutral: Color32) -> String {
    let name = name.replace(['\\', '"'], "");
    let accent = hex(accent);
    format!(
        r##"{{
  "schema": "craft-design-theme",
  "schema_version": 1,
  "id": "{id}",
  "name": "{name}",
  "version": 1,
  "variants": "both",
  "contrast_intent": "standard",
  "seeds": {{
    "accent": "{accent}",
    "neutral": "{}",
    "status": {{ "bad": "#ff6259", "good": "#3fd6b8", "info": "{accent}", "warn": "#ffc14d" }}
  }},
  "shape": null,
  "light": {{}},
  "dark": {{}}
}}"##,
        hex(neutral)
    )
}

/// Not offered in the theme list.
pub const HIDDEN_THEME: &str = "craft.artcraft";
/// What is used instead (and by default).
pub const DEFAULT_THEME: &str = "craft.pro";

impl Style {
    /// Load the themes.
    pub fn new(version: &str, themes_dir: &Path) -> Self {
        let local = Store::open(
            &SuiteDir::at(themes_dir.to_path_buf()),
            StoreOptions::new(format!("MixerCraft {version}")),
        );
        let mut s = Self {
            local,
            suite: None,
            app: AppId::parse("mixercraft").expect("valid app id"),
            defaults: AppDefaults {
                theme: ThemePair::same(ThemeId::suite_default()),
                mode: ModeChoice::System,
                size: Size::default(),
                sizes: AppSizes::default(),
                set: ComponentSet::Productivity,
            },
            appearance: Appearance::default(),
            last_poll: Instant::now() - Duration::from_secs(60),
            dirty: true,
            shown_key: String::new(),
            library: Vec::new(),
            palette: Palette::fallback(),
            theme_name: "ArtCraft".into(),
        };
        s.refresh_library();
        s
    }

    /// Apply the user's appearance settings; takes effect on the next frame.
    pub fn set_appearance(&mut self, a: &Appearance) {
        if self.appearance != *a {
            if a.follow_suite && self.suite.is_none() {
                self.suite = Some(Store::open(
                    &SuiteDir::resolve(false),
                    StoreOptions::new("MixerCraft".to_string()),
                ));
            }
            self.appearance = a.clone();
            self.dirty = true;
        }
    }

    /// Rebuild the list of themes.
    fn refresh_library(&mut self) {
        let mut out: Vec<ThemeInfo> = craft_theme::builtins()
            .iter()
            // The suite's own default is not offered as a choice here; it is still what
            // "follow the ArtCraft suite theme" uses.
            .filter(|t| t.id.as_str() != HIDDEN_THEME)
            .map(|t| ThemeInfo {
                id: t.id.as_str().into(),
                name: t.name.clone(),
                custom: false,
            })
            .collect();
        out.extend(self.local.library().entries.iter().map(|e| ThemeInfo {
            id: e.id.as_str().into(),
            name: e.name.clone(),
            custom: true,
        }));
        self.library = out;
    }

    /// Built-in themes first, then the user's own.
    pub fn library(&self) -> &[ThemeInfo] {
        &self.library
    }

    /// Make a custom theme from two colours and save it in the Themes folder. Returns its id.
    pub fn create_custom(
        &mut self,
        name: &str,
        accent: Color32,
        neutral: Color32,
    ) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the theme a name".into());
        }
        let base = format!("mixercraft.{}", slug(name));
        let mut id = base.clone();
        let mut n = 1;
        while self.library.iter().any(|t| t.id == id) {
            n += 1;
            id = format!("{base}-{n}");
        }
        self.local
            .import(theme_file(&id, name, accent, neutral).as_bytes(), false)
            .map_err(|e| format!("The theme file couldn't be changed (details: {e:?})"))?;
        self.refresh_library();
        self.dirty = true;
        Ok(id)
    }

    /// Delete one of the user's own themes.
    pub fn delete_custom(&mut self, id: &str) -> Result<(), String> {
        let tid = ThemeId::parse(id)
            .map_err(|e| format!("The theme file couldn't be changed (details: {e:?})"))?;
        self.local
            .delete(&tid)
            .map_err(|e| format!("The theme file couldn't be changed (details: {e:?})"))?;
        self.refresh_library();
        self.dirty = true;
        Ok(())
    }

    /// Restyle when the settings, the suite choice or the system light/dark mode changed.
    pub fn update(&mut self, ctx: &egui::Context) {
        // Re-resolve when something changed, and keep watching while the answer can change by itself:
        // the shared suite choice, or the system's light/dark setting.
        let watching = self.appearance.follow_suite || self.appearance.mode == "system";
        let due = self.dirty
            || self.shown_key.is_empty()
            || (watching && self.last_poll.elapsed() >= Duration::from_secs(3));
        if !due {
            return;
        }
        self.last_poll = Instant::now();
        self.dirty = false;

        let Self {
            local,
            suite,
            app,
            defaults,
            appearance,
            shown_key,
            palette,
            theme_name,
            ..
        } = self;
        let own_theme =
            ThemeId::parse(&appearance.theme).unwrap_or_else(|_| ThemeId::suite_default());
        let mode = match appearance.mode.as_str() {
            "light" => ModeChoice::Light,
            "dark" => ModeChoice::Dark,
            _ => ModeChoice::System,
        };
        let selection = match suite.as_mut().filter(|_| appearance.follow_suite) {
            Some(s) => {
                let _ = s.load_selection(); // a problem keeps the last accepted state
                s.accepted().suite.with_defaults(defaults)
            }
            None => SuiteChoice {
                theme_light: Some(own_theme.clone()),
                theme_dark: Some(own_theme),
                mode: Some(mode),
                ..SuiteChoice::default()
            }
            .with_defaults(defaults),
        };
        let system = SystemAppearance {
            mode: ctx.system_theme().map(|t| {
                if t == egui::Theme::Dark {
                    Mode::Dark
                } else {
                    Mode::Light
                }
            }),
            contrast: None,
            reduced_motion: None,
        };
        let defaults = defaults.clone();
        let app = app.clone();
        let follow = appearance.follow_suite;
        let shown = resolve_selection(
            &selection,
            system,
            Mode::Dark,
            &defaults,
            Some(&app),
            &mut |id| {
                suite
                    .as_mut()
                    .filter(|_| follow)
                    .and_then(|s| s.theme(id))
                    .or_else(|| local.theme(id))
            },
        );
        let key = format!("{}|{:?}", shown.theme.as_str(), shown.appearance);
        if key != *shown_key {
            *shown_key = key;
            *palette = Palette::from_tokens(&shown.resolved.tokens);
            *theme_name = format!("{} ({:?})", shown.theme.as_str(), shown.appearance.mode);
            palette.apply(ctx);
        }
    }
}
