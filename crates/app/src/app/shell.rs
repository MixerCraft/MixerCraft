//! How MixerCraft sits on the desktop: the tray icon, hiding the window instead of closing or
//! minimising it, starting minimised, and the on-screen display (and their settings).

use super::*;
use crate::osd;
use crate::tray::{self, Tray};

/// How long the display takes to fade out at the end.
const OSD_FADE: Duration = Duration::from_millis(350);

/// How long after start a hidden or minimised window is kept that way.
pub(super) const START_SETTLE: Duration = Duration::from_millis(1500);

/// Add MixerCraft to (or remove it from) the apps Windows starts at sign-in. Done with the `reg` tool
/// on the current user's Run key, so it needs no permissions. The path is written again each time
/// MixerCraft starts with this on, so moving the (portable) folder doesn't break it.
pub(super) fn set_autostart(on: bool) {
    #[cfg(windows)]
    {
        match write_run_value(on) {
            Ok(true) => {
                crate::log_info!("Start with Windows: {}", if on { "on" } else { "off" })
            }
            Ok(false) => {}
            Err(e) => crate::log_warn!("Couldn't change Start with Windows. Details: {e}"),
        }
    }
    #[cfg(not(windows))]
    let _ = on;
}

/// Write or remove MixerCraft's value under the current user's Run key. Returns whether anything
/// had to change.
#[cfg(windows)]
fn write_run_value(on: bool) -> Result<bool, String> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows::core::{PCWSTR, w};

    const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    const NAME: PCWSTR = w!("MixerCraft");

    if !on {
        // SAFETY: the key and value names are constant, NUL-terminated strings.
        let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME) };
        return match result {
            ERROR_SUCCESS => Ok(true),
            ERROR_FILE_NOT_FOUND => Ok(false),
            other => Err(format!("Windows error {}", other.0)),
        };
    }

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let value: Vec<u16> = format!("\"{}\"", exe.display())
        .encode_utf16()
        .chain([0])
        .collect();

    // Leave the registry alone when it already says this.
    let mut current = vec![0u16; value.len()];
    let mut size = (current.len() * 2) as u32;
    // SAFETY: `size` is the length of `current` in bytes, so Windows cannot write past it.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            NAME,
            RRF_RT_REG_SZ,
            None,
            Some(current.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if read == ERROR_SUCCESS && current == value {
        return Ok(false);
    }

    // SAFETY: `value` is NUL-terminated and the size passed is its length in bytes.
    let result = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            KEY,
            NAME,
            REG_SZ.0,
            Some(value.as_ptr().cast()),
            (value.len() * 2) as u32,
        )
    };
    if result == ERROR_SUCCESS {
        Ok(true)
    } else {
        Err(format!("Windows error {}", result.0))
    }
}

impl MixerCraft {
    /// Per-frame: the tray icon and its menu, and what closing or minimising does.
    pub(super) fn window_policy(&mut self, ctx: &egui::Context) {
        let g = self.store.get().general.clone();
        let wanted = g.tray_on_close || g.tray_on_minimize;
        if wanted && self.tray.is_none() && self.tray_error.is_none() {
            match Tray::new(ctx) {
                Ok(t) => self.tray = Some(t),
                Err(e) => {
                    diag::step(&format!("Couldn't create the tray icon. Details: {e}"));
                    self.tray_error = Some(e);
                }
            }
        }
        if !wanted {
            self.tray = None;
            self.tray_error = None;
            if self.hidden {
                self.show_window(ctx);
            }
        }
        // A tray that can't be made (Windows may not be ready for one this early) must not leave
        // the window hidden with no way to get it back.
        if self.hidden && self.tray.is_none() && self.tray_error.is_some() {
            self.hidden = false;
            self.start_minimize = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
        self.settle_start(ctx);
        let events = self.tray.as_ref().map(Tray::poll).unwrap_or_default();
        for ev in events {
            match ev {
                tray::Event::Open => self.show_window(ctx),
                tray::Event::Quit => self.quit(ctx),
                tray::Event::Restart => self.restart(ctx),
            }
        }

        let (close_requested, minimized) = ctx.input(|i| {
            (
                i.viewport().close_requested(),
                i.viewport().minimized.unwrap_or(false),
            )
        });
        let has_tray = self.tray.is_some();
        if close_requested && !self.quitting && g.tray_on_close && has_tray {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_to_tray(ctx);
        } else if minimized
            && g.tray_on_minimize
            && has_tray
            && !self.hidden
            && Instant::now() >= self.ignore_minimize_until
        {
            self.hide_to_tray(ctx);
        }
    }

    /// Keep a window that starts hidden or minimised that way. The window library shows the window
    /// itself once the first frame has been drawn, whatever it was asked for when created, so it has
    /// to be told again afterwards.
    fn settle_start(&mut self, ctx: &egui::Context) {
        let Some(until) = self.start_settling else {
            return;
        };
        if Instant::now() >= until {
            self.start_settling = None;
            self.start_minimize = false;
            return;
        }
        if self.hidden {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        } else if self.start_minimize {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    /// Hide the window, leaving the tray icon.
    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        self.hidden = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    /// Bring the window back from the tray.
    pub(super) fn show_window(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        self.start_settling = None;
        // The "minimised" flag lags a frame behind; don't hide again because of it.
        self.ignore_minimize_until = Instant::now() + Duration::from_millis(800);
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Close the program for real, even when closing normally hides it.
    pub(super) fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Start a new copy of the program and close this one. The new copy waits for the MIDI port
    /// to be free again by itself (it retries every couple of seconds).
    fn restart(&mut self, ctx: &egui::Context) {
        match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).spawn()) {
            Ok(_) => self.quit(ctx),
            Err(e) => self.notify(crate::problem::report("Couldn't restart", e)),
        }
    }

    // ---------- on-screen display ----------

    /// A channel just changed: show the display for it.
    pub(super) fn osd_trigger(&mut self, group: usize, volume: Option<f32>, muted: Option<bool>) {
        let o = self.store.get().osd.clone();
        if !o.enabled {
            return;
        }
        if self.osd_until.is_none() || self.osd_group != group {
            // Fresh display: start from where the channel is.
            self.osd_shown = volume.unwrap_or_else(|| self.engine.view(group).0);
            self.osd_last = Instant::now();
        }
        self.osd_group = group;
        self.osd_target = volume.unwrap_or_else(|| self.engine.view(group).0);
        if let Some(m) = muted {
            self.osd_muted = Some((m, Instant::now()));
        }
        self.osd_until = Some(Instant::now() + Duration::from_millis(u64::from(o.duration_ms)));
    }

    /// Per-frame: draw (or hide) the display.
    pub(super) fn osd_tick(&mut self) {
        let Some(until) = self.osd_until else {
            return;
        };
        let o = self.store.get().osd.clone();
        let now = Instant::now();
        if !o.enabled || now >= until || self.osd_group >= self.engine.profile().groups.len() {
            self.osd_until = None;
            self.osd_key.clear();
            if let Some(w) = &self.osd_win {
                w.hide();
            }
            return;
        }
        if self.osd_win.is_none() {
            self.osd_win = osd::Window::new();
        }
        let Some(win) = &self.osd_win else {
            return;
        };
        let monitors = osd::monitors();
        let Some(mon) = monitors.get(o.monitor as usize).or(monitors.first()) else {
            return;
        };
        // The bar glides towards the fader's value a little behind it (about 40 ms), so a stepped
        // MIDI fader looks continuous; the number settles on the real value.
        let dt = now.duration_since(self.osd_last).as_secs_f32().min(0.1);
        self.osd_last = now;
        let k = 1.0 - (-dt * 30.0).exp();
        self.osd_shown += (self.osd_target - self.osd_shown) * k;
        if (self.osd_target - self.osd_shown).abs() < 0.002 {
            self.osd_shown = self.osd_target;
        }
        let volume = self.osd_shown;
        let muted = match self.osd_muted {
            Some((m, at)) if at.elapsed() < Duration::from_millis(400) => m,
            _ => self.engine.view(self.osd_group).1,
        };
        let name = self.label_of(self.osd_group);
        // A monitor reads like a light here: "Off" while dimmed, rather than "muted".
        let light = self.is_light(self.osd_group) || self.is_monitor(self.osd_group);
        let fade = (until - now).as_secs_f32() / OSD_FADE.as_secs_f32();
        let opacity = o.opacity.clamp(0.2, 1.0) * fade.min(1.0);
        let key = format!(
            "{name}|{:.0}|{muted}|{light}|{}|{}|{}|{}|{}|{}|{:.2}",
            volume * 1000.0,
            o.position,
            o.margin,
            o.background,
            o.foreground,
            o.accent,
            o.monitor,
            opacity
        );
        if key == self.osd_key {
            return;
        }
        self.osd_key = key;
        let look = osd::Look::from_settings(&o.background, &o.foreground, &o.accent);
        let img = osd::render(
            &osd::View {
                name: &name,
                volume,
                muted,
                light,
            },
            &look,
            mon.scale,
        );
        let margin = (o.margin as f32 * mon.scale) as i32;
        let (x, y) = osd::place(mon, (img.width, img.height), &o.position, margin);
        win.show(&img, x, y, opacity);
    }

    // ---------- settings ----------

    /// Tray, close/minimise and startup options.
    pub(super) fn window_settings(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        let mut g = self.store.get().general.clone();
        let before = g.clone();
        crate::widgets::toggle(
            ui,
            &mut g.tray_on_close,
            "Closing the window hides MixerCraft in the system tray",
        );
        crate::widgets::toggle(
            ui,
            &mut g.tray_on_minimize,
            "Minimising the window hides MixerCraft in the system tray",
        );
        crate::widgets::toggle(ui, &mut g.start_with_windows, "Start MixerCraft when Windows starts")
            .on_hover_text(
                "Adds MixerCraft to your Windows startup apps. Tick Start minimised as well to have it wait in the tray.",
            );
        crate::widgets::toggle(ui, &mut g.start_minimized, "Start minimised").on_hover_text(
            "Goes to the tray if either tray option is on, otherwise to the taskbar",
        );
        ui.label(
            RichText::new(
                "Right-click the tray icon for Open, Restart and Quit. MixerCraft keeps working while it is in the tray.",
            )
            .small()
            .color(pal.muted),
        );
        if self.tray_error.is_some() {
            ui.label(RichText::new("Tray icon unavailable").color(pal.warn));
        }
        if g.start_with_windows != before.start_with_windows {
            set_autostart(g.start_with_windows);
        }
        if g != before {
            self.store.update(|p| p.general = g);
        }
    }

    /// The on-screen display options.
    pub(super) fn osd_settings(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        let mut o = self.store.get().osd.clone();
        let before = o.clone();
        crate::widgets::toggle(
            ui,
            &mut o.enabled,
            "Show a bar with the level and mute state when a channel is changed",
        );
        ui.add_enabled_ui(o.enabled, |ui| {
            egui::Grid::new("osd_grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Position");
                    let shown = osd::POSITIONS
                        .iter()
                        .find(|(id, _)| *id == o.position)
                        .map_or("Bottom centre", |(_, n)| *n);
                    egui::ComboBox::from_id_salt("osd_position")
                        .icon(crate::widgets::chevron)
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            for (id, name) in osd::POSITIONS {
                                ui.selectable_value(&mut o.position, id.to_string(), name);
                            }
                        });
                    ui.end_row();

                    ui.label("Screen");
                    let monitors = osd::monitors();
                    let describe = |i: usize, m: &osd::MonitorRect| {
                        format!(
                            "Screen {}{} ({}×{})",
                            i + 1,
                            if m.primary { ", main" } else { "" },
                            m.width,
                            m.height
                        )
                    };
                    let shown = monitors
                        .get(o.monitor as usize)
                        .map_or("Main screen".to_string(), |m| {
                            describe(o.monitor as usize, m)
                        });
                    egui::ComboBox::from_id_salt("osd_monitor")
                        .icon(crate::widgets::chevron)
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            for (i, m) in monitors.iter().enumerate() {
                                ui.selectable_value(&mut o.monitor, i as u32, describe(i, m));
                            }
                        });
                    ui.end_row();

                    ui.label("Opacity");
                    ui.add(
                        egui::Slider::new(&mut o.opacity, 0.2..=1.0)
                            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                    );
                    ui.end_row();

                    ui.label("Shown for");
                    ui.add(
                        egui::Slider::new(&mut o.duration_ms, 500..=5000)
                            .custom_formatter(|v, _| format!("{:.1} s", v / 1000.0)),
                    );
                    ui.end_row();

                    ui.label("Distance from the edge");
                    ui.add(egui::Slider::new(&mut o.margin, 0..=300).suffix(" px"));
                    ui.end_row();

                    ui.label("Colours");
                    ui.vertical(|ui| {
                        for (label, value) in [
                            ("Background", &mut o.background),
                            ("Text", &mut o.foreground),
                            ("Level", &mut o.accent),
                        ] {
                            let mut c = osd::parse_hex(value).unwrap_or([128, 128, 128]);
                            ui.horizontal(|ui| {
                                ui.label(format!("{label:<10}"));
                                if crate::colour::rgb_edit(ui, label, &mut c) {
                                    *value = osd::to_hex(c);
                                }
                            });
                        }
                        if ui.button("Reset").clicked() {
                            let d = crate::prefs::Osd::default();
                            o.background = d.background;
                            o.foreground = d.foreground;
                            o.accent = d.accent;
                        }
                    });
                    ui.end_row();
                });
            if ui.button("Preview").clicked() {
                self.osd_preview = true;
            }
        });
        if o != before {
            self.store.update(|p| p.osd = o);
            // Show the change right away.
            self.osd_preview = true;
        }
        ui.label(
            RichText::new("Appears on the chosen screen without taking focus, and stays out of the way of clicks.")
                .small()
                .color(pal.muted),
        );
    }
}
