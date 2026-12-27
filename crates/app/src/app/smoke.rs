//! Headless smoke tests: build the real app against a temporary folder and draw every page, so a panic in
//! any screen shows up here instead of on someone's desktop.

use super::*;

fn temp_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("MixerCraft-smoke-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    // What a user might have installed: two profiles and a plugin, all made up for these tests.
    let profiles = root.join("Profiles");
    std::fs::create_dir_all(&profiles).expect("make Profiles");
    for name in ["Behringer X-TOUCH MINI", "Akai LPD8"] {
        std::fs::write(profiles.join(format!("{name}.json")), profile_named(name))
            .expect("write a profile");
    }
    let plugin = root.join("Plugins").join(DEMO);
    std::fs::create_dir_all(&plugin).expect("make the plugin");
    std::fs::write(
        plugin.join("plugin.json"),
        format!(
            r#"{{"id":"{DEMO}","name":"Demo","version":"1.0.0","author":"me","main":"index.js"}}"#
        ),
    )
    .expect("write plugin.json");
    std::fs::write(plugin.join("index.js"), "").expect("write index.js");
    root
}

/// The stand-in plugin every test app has.
const DEMO: &str = "com.example.demo";

/// The importer's sample profile under another name.
fn profile_named(name: &str) -> String {
    let sample = include_str!("../../../core/tests/fixtures/x-touch-mini.json");
    let mut profile: serde_json::Value = serde_json::from_str(sample).expect("sample profile");
    profile["name"] = name.into();
    profile.to_string()
}

fn app(tag: &str) -> (MixerCraft, PathBuf) {
    let root = temp_root(tag);
    let paths = Paths::under(root.clone());
    paths.ensure();
    (MixerCraft::build(paths), root)
}

/// Run `n` full frames (per-frame logic plus drawing) in a 1100x700 window.
fn frames(app: &mut MixerCraft, ctx: &egui::Context, n: usize) {
    for _ in 0..n {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100.0, 700.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            app.logic_pass(ui.ctx());
            app.draw(ui);
        });
        // A real renderer would upload these textures; headless, just acknowledge them.
        out.textures_delta.clear();
        // ...and tessellate the shapes, as the renderer does: this is where malformed shapes (NaN sizes,
        // degenerate polygons) trip egui's assertions.
        let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
    }
}

#[test]
fn the_app_builds_with_profiles_and_a_plugin_installed() {
    let (app, root) = app("build");
    assert_eq!(app.profiles.len(), 2);
    assert!(app.plugins.iter().any(|p| p.id() == DEMO));
    assert!(!app.engine.profile().groups.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn every_page_and_tab_draws_without_panicking() {
    let (mut app, root) = app("pages");
    let ctx = egui::Context::default();
    for page in [
        Page::Mixer,
        Page::Profiles,
        Page::Store,
        Page::Buttons,
        Page::Plugins,
        Page::Settings,
    ] {
        app.page = page;
        frames(&mut app, &ctx, 3);
    }
    app.page = Page::Profiles;
    for tab in [
        ProfileTab::Assign,
        ProfileTab::Groups,
        ProfileTab::Controls,
        ProfileTab::Lights,
    ] {
        app.profile_tab = tab;
        frames(&mut app, &ctx, 3);
    }
    app.page = Page::Plugins;
    for tab in [PluginTab::Info, PluginTab::Settings, PluginTab::Log] {
        app.plugin_tab = tab;
        frames(&mut app, &ctx, 3);
    }
    // Settings tabs, the folded list, the MIDI Mixer import dialog and each log view.
    app.page = Page::Settings;
    for tab in [
        SettingsTab::General,
        SettingsTab::Logging,
        SettingsTab::Diagnostics,
    ] {
        app.settings_tab = tab;
        for view in [
            crate::logger::Which::General,
            crate::logger::Which::Midi,
            crate::logger::Which::Crash,
        ] {
            app.log_view = view;
            frames(&mut app, &ctx, 2);
        }
    }
    app.mm_import = Some(vec![
        MmPlugin {
            name: "Old one".into(),
            version: "1.0.0".into(),
            dir: root.clone(),
            have: true,
            chosen: false,
        },
        MmPlugin {
            name: "New one".into(),
            version: "2.0.0".into(),
            dir: root.clone(),
            have: false,
            chosen: true,
        },
    ]);
    frames(&mut app, &ctx, 2);
    assert!(app.mm_import.is_some(), "the dialog stays until answered");
    app.mm_import = None;
    for page in [Page::Plugins, Page::Profiles] {
        app.page = page;
        app.list_collapsed = true;
        frames(&mut app, &ctx, 2);
        app.list_collapsed = false;
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn every_profile_draws_on_every_profile_page() {
    let (mut app, root) = app("each");
    let ctx = egui::Context::default();
    for p in app.profiles.clone() {
        app.switch_profile(p);
        for page in [Page::Mixer, Page::Profiles, Page::Buttons] {
            app.page = page;
            for tab in [
                ProfileTab::Assign,
                ProfileTab::Groups,
                ProfileTab::Controls,
                ProfileTab::Lights,
            ] {
                app.profile_tab = tab;
                frames(&mut app, &ctx, 2);
            }
        }
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn deleting_a_profile_asks_first_and_then_removes_its_file() {
    let (mut app, root) = app("delete");
    let ctx = egui::Context::default();
    app.page = Page::Profiles;
    let victim = app.engine.profile().clone();
    let file = root.join("Profiles").join(format!(
        "{}.json",
        mixercraft_core::safe_file_name(&victim.name)
    ));
    app.confirm_delete = Some(victim.id.clone());
    frames(&mut app, &ctx, 3); // the confirmation dialog draws
    assert!(file.exists(), "nothing is deleted until confirmed");
    app.delete_profile(&victim.id);
    assert!(!file.exists());
    assert_eq!(app.profiles.len(), 1);
    assert_ne!(
        app.engine.profile().id,
        victim.id,
        "another profile is loaded instead"
    );
    frames(&mut app, &ctx, 3);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn copy_rename_and_new_profiles_are_saved_as_files() {
    let (mut app, root) = app("copy");
    let loaded = app.engine.profile().id.clone();
    app.copy_profile();
    assert_eq!(
        app.engine.profile().id,
        loaded,
        "a copy is shown, not loaded"
    );
    assert!(!app.shown().preset);
    let copy_name = app.shown().name.clone();
    assert!(
        root.join("Profiles")
            .join(format!("{copy_name}.json"))
            .exists()
    );
    app.rename_shown("My Renamed Mixer".into());
    app.save_profile_if_due_now();
    assert!(root.join("Profiles/My Renamed Mixer.json").exists());
    assert!(
        !root
            .join("Profiles")
            .join(format!("{copy_name}.json"))
            .exists(),
        "the old file is gone after a rename"
    );
    app.new_profile();
    assert_eq!(app.engine.profile().name, "New profile");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 3);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn appearance_changes_and_custom_themes_work() {
    let (mut app, root) = app("theme");
    let ctx = egui::Context::default();
    app.page = Page::Settings;
    frames(&mut app, &ctx, 2);
    for mode in ["light", "dark", "system"] {
        let mut a = app.store.get().appearance.clone();
        a.mode = mode.into();
        app.style.set_appearance(&a);
        app.store.update(|p| p.appearance = a);
        frames(&mut app, &ctx, 2);
    }
    let id = app
        .style
        .create_custom(
            "My Orange",
            egui::Color32::from_rgb(255, 136, 0),
            egui::Color32::from_rgb(38, 38, 42),
        )
        .expect("create theme");
    let mut a = app.store.get().appearance.clone();
    a.theme = id.clone();
    app.style.set_appearance(&a);
    frames(&mut app, &ctx, 2);
    assert!(app.style.library().iter().any(|t| t.id == id && t.custom));
    app.style.delete_custom(&id).expect("delete theme");
    frames(&mut app, &ctx, 2);
    let _ = std::fs::remove_dir_all(root);
}

/// Windows desktops are scaled (125%, 150%...) and windows get resized: fractional layout sizes and narrow
/// windows are where egui's layout assertions tend to fire.
#[test]
fn pages_draw_at_every_scale_and_window_size() {
    let (mut app, root) = app("scales");
    for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 3.0] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(ppp);
        for (w, h) in [
            (1100.0_f32, 700.0_f32),
            (760.0, 480.0),
            (1920.0, 1080.0),
            (400.0, 300.0),
        ] {
            for page in [
                Page::Mixer,
                Page::Profiles,
                Page::Buttons,
                Page::Plugins,
                Page::Settings,
            ] {
                app.page = page;
                for tab in [
                    ProfileTab::Assign,
                    ProfileTab::Groups,
                    ProfileTab::Controls,
                    ProfileTab::Lights,
                ] {
                    app.profile_tab = tab;
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(w, h),
                        )),
                        ..Default::default()
                    };
                    let mut out = ctx.run_ui(input, |ui| {
                        app.logic_pass(ui.ctx());
                        app.draw(ui);
                    });
                    out.textures_delta.clear();
                    let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(root);
}

/// A fresh install where the Profiles and Plugins folders are missing or empty must still start and draw every page.
#[test]
fn an_install_with_no_profiles_or_plugins_still_works() {
    let root = std::env::temp_dir().join(format!("MixerCraft-smoke-empty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let paths = Paths::under(root.clone());
    paths.ensure();
    let mut app = MixerCraft::build(paths);
    assert!(app.profiles.is_empty() && app.plugins.is_empty());
    let ctx = egui::Context::default();
    for page in [
        Page::Mixer,
        Page::Profiles,
        Page::Buttons,
        Page::Plugins,
        Page::Settings,
    ] {
        app.page = page;
        for tab in [
            ProfileTab::Assign,
            ProfileTab::Groups,
            ProfileTab::Controls,
            ProfileTab::Lights,
        ] {
            app.profile_tab = tab;
            frames(&mut app, &ctx, 2);
        }
    }
    app.new_profile();
    app.page = Page::Profiles;
    for tab in [
        ProfileTab::Assign,
        ProfileTab::Groups,
        ProfileTab::Controls,
        ProfileTab::Lights,
    ] {
        app.profile_tab = tab;
        frames(&mut app, &ctx, 2);
    }
    let _ = std::fs::remove_dir_all(root);
}

/// Windows tells the app whether the system is in light or dark mode; headless there is no answer. The theme
/// code takes a different path when there is one, so try every combination with the app's own mode setting.
#[test]
fn every_system_theme_and_mode_combination_works() {
    let (mut app, root) = app("systheme");
    for system in [None, Some(egui::Theme::Light), Some(egui::Theme::Dark)] {
        for mode in ["system", "light", "dark"] {
            for follow in [false, true] {
                let mut a = app.store.get().appearance.clone();
                (a.mode, a.follow_suite) = (mode.into(), follow);
                app.style.set_appearance(&a);
                let ctx = egui::Context::default();
                for _ in 0..3 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1100.0, 700.0),
                        )),
                        system_theme: system,
                        ..Default::default()
                    };
                    let mut out = ctx.run_ui(input, |ui| {
                        app.logic_pass(ui.ctx());
                        app.draw(ui);
                    });
                    out.textures_delta.clear();
                    let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(root);
}

/// One frame with extra raw input; returns what egui produced (commands included).
fn frame_with(
    app: &mut MixerCraft,
    ctx: &egui::Context,
    tweak: impl FnOnce(&mut egui::RawInput),
) -> egui::FullOutput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1100.0, 700.0),
        )),
        ..Default::default()
    };
    tweak(&mut input);
    let mut out = ctx.run_ui(input, |ui| {
        app.logic_pass(ui.ctx());
        app.draw(ui);
    });
    out.textures_delta.clear();
    let _ = ctx.tessellate(out.shapes.clone(), out.pixels_per_point);
    out
}

fn session_volume(app: &mut MixerCraft, id: &str) -> f32 {
    app.audio
        .sessions()
        .unwrap()
        .into_iter()
        .find(|s| s.id == id)
        .unwrap()
        .volume
}

#[test]
fn one_fader_can_drive_several_apps_and_devices() {
    let (mut app, root) = app("multi");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let target = Target::from_list(vec![
        Target::Session("spotify.exe".into()),
        Target::Session("discord.exe".into()),
        Target::Device("headset".into()),
    ]);
    app.engine.set_target(0, target.clone());
    app.save_targets();
    // The choice survives a restart, in the settings file's text form.
    let saved = encode(&target);
    assert_eq!(
        saved,
        "session:spotify.exe|session:discord.exe|device:headset"
    );
    assert_eq!(decode(&saved), target);
    assert_eq!(
        decode("session:spotify.exe"),
        Target::Session("spotify.exe".into())
    );

    app.apply(Command::SetVolume {
        group: 0,
        target: target.clone(),
        volume: 0.25,
    });
    assert!((session_volume(&mut app, "spotify.exe") - 0.25).abs() < 1e-3);
    assert!((session_volume(&mut app, "discord.exe") - 0.25).abs() < 1e-3);
    assert!(
        (app.audio
            .devices()
            .unwrap()
            .iter()
            .find(|d| d.id == "headset")
            .unwrap()
            .volume
            - 0.25)
            .abs()
            < 1e-3
    );
    // Other apps are untouched.
    assert!((session_volume(&mut app, "chrome.exe") - 0.4).abs() < 1e-3);

    frames(&mut app, &ctx, 3);
    app.apply(Command::ToggleMute {
        group: 0,
        target: target.clone(),
    });
    let sessions = app.audio.sessions().unwrap();
    assert!(
        sessions
            .iter()
            .filter(|s| s.id != "chrome.exe")
            .all(|s| s.id == "spotify.exe" && s.muted
                || s.id == "discord.exe" && s.muted
                || s.id == "chrome.exe")
    );
    assert!(
        app.audio
            .devices()
            .unwrap()
            .iter()
            .find(|d| d.id == "headset")
            .unwrap()
            .muted
    );
    app.last_audio = Instant::now() - Duration::from_secs(1);
    app.last_devices = Instant::now() - Duration::from_secs(1);
    frames(&mut app, &ctx, 3);
    assert!(
        app.engine.view(0).1,
        "shown as muted once everything in it is muted"
    );
    // Pressing again unmutes all of them.
    app.apply(Command::ToggleMute { group: 0, target });
    assert!(app.audio.sessions().unwrap().iter().all(|s| !s.muted));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn gain_scales_the_fader_range() {
    let (mut app, root) = app("gain");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    app.engine
        .set_target(0, Target::Session("spotify.exe".into()));
    app.set_gain(0, 0.5);
    app.apply(Command::SetVolume {
        group: 0,
        target: Target::Session("spotify.exe".into()),
        volume: 1.0,
    });
    assert!((session_volume(&mut app, "spotify.exe") - 0.5).abs() < 1e-3);
    frames(&mut app, &ctx, 3);
    // The fader reads back where the user left it, not where Windows ended up.
    assert!(
        (app.engine.view(0).0 - 1.0).abs() < 1e-2,
        "{}",
        app.engine.view(0).0
    );
    app.set_gain(0, 1.0);
    assert!(
        app.store.get().mixer.gain.is_empty(),
        "full gain isn't stored"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn gain_and_fader_are_independent_and_devices_have_meters() {
    let (mut app, root) = app("independent");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let t = Target::Session("spotify.exe".into());
    app.engine.set_target(0, t.clone());
    app.apply(Command::SetVolume {
        group: 0,
        target: t.clone(),
        volume: 0.8,
    });
    frames(&mut app, &ctx, 3);
    // Turning the gain down changes what is sent, not where the fader is.
    app.set_gain(0, 0.5);
    frames(&mut app, &ctx, 3);
    assert!(
        (app.engine.view(0).0 - 0.8).abs() < 0.02,
        "{}",
        app.engine.view(0).0
    );
    assert!((session_volume(&mut app, "spotify.exe") - 0.4).abs() < 0.02);
    // And moving the fader leaves the gain alone.
    app.apply(Command::SetVolume {
        group: 0,
        target: t.clone(),
        volume: 0.6,
    });
    assert!((app.gain_of(0) - 0.5).abs() < 1e-6);
    assert!((session_volume(&mut app, "spotify.exe") - 0.3).abs() < 0.02);
    // A change made elsewhere (Windows' own mixer) moves the fader, divided by the gain.
    std::thread::sleep(std::time::Duration::from_millis(600));
    app.audio.set_session_volume("spotify.exe", 0.2).unwrap();
    app.last_audio = Instant::now() - Duration::from_secs(1);
    frames(&mut app, &ctx, 3);
    assert!(
        (app.engine.view(0).0 - 0.4).abs() < 0.03,
        "{}",
        app.engine.view(0).0
    );

    // Master and inputs have left/right meters too.
    for target in [Target::Master, Target::Device("mic".into())] {
        app.engine.set_target(1, target);
        let mut seen = false;
        for _ in 0..30 {
            app.last_audio = Instant::now() - Duration::from_secs(1);
            frames(&mut app, &ctx, 1);
            seen |= app.meters[1].sides.iter().all(|l| *l > 0.0);
        }
        assert!(seen, "no level for {:?}", app.engine.target(1));
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_locked_channel_cannot_be_reassigned_and_names_and_locks_are_remembered() {
    let (mut app, root) = app("lock");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    app.engine
        .set_target(1, Target::Session("discord.exe".into()));
    app.set_locked(1, true);
    app.set_label(1, "Chat");
    assert!(app.is_locked(1) && !app.is_locked(0));
    assert_eq!(app.label_of(1), "Chat");
    app.apply(Command::ToggleAssign { group: 1 });
    assert_eq!(
        *app.engine.target(1),
        Target::Session("discord.exe".into()),
        "locked: unassign refused"
    );
    app.page = Page::Mixer;
    frames(&mut app, &ctx, 3); // a locked strip draws
    app.set_locked(1, false);
    app.apply(Command::ToggleAssign { group: 1 });
    assert_eq!(*app.engine.target(1), Target::Unassigned);
    app.set_label(1, "  ");
    assert_ne!(app.label_of(1), "  ");
    assert!(app.store.get().mixer.labels.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_mixer_scrolls_sideways_or_wraps_and_draws_many_channels_either_way() {
    let (mut app, root) = app("rows");
    let ctx = egui::Context::default();
    // The profile with the most channels, a lot of them assigned.
    let biggest = app
        .profiles
        .iter()
        .max_by_key(|p| p.groups.len())
        .cloned()
        .unwrap();
    app.switch_profile(biggest);
    for g in 0..app.engine.profile().groups.len() {
        app.engine.set_target(
            g,
            if g % 2 == 0 {
                Target::Session("spotify.exe".into())
            } else {
                Target::Multi(vec![Target::Master, Target::Focus])
            },
        );
    }
    app.page = Page::Mixer;
    for wrap in [false, true] {
        app.store.update(|p| p.general.wrap_mixer = wrap);
        for _ in 0..2 {
            frames(&mut app, &ctx, 3);
        }
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn key_recording_keeps_listening_and_sees_every_kind_of_key() {
    let (mut app, root) = app("keys");
    let key = app
        .button_key(app.engine.profile().generic_buttons()[0])
        .unwrap();
    app.recording_keys = Some(key.clone());
    let saved = |app: &MixerCraft| {
        app.store
            .get()
            .mixer
            .buttons
            .get(&key)
            .cloned()
            .unwrap_or_default()
    };
    // Ctrl down, Shift down, M down; all released: one combination.
    for held in [
        vec![0xA2],
        vec![0xA2, 0xA0],
        vec![0xA2, 0xA0, 0x4D],
        vec![0xA2, 0xA0],
        vec![],
    ] {
        app.record_step(&key, held);
    }
    assert_eq!(saved(&app), "keys:ctrl+shift+m");
    assert!(
        app.recording_keys.is_some(),
        "still recording until Stop is clicked"
    );
    // Tab alone, then F5, then Alt+F4, then Shift alone, each replacing the last.
    for (held, want) in [(0x09, "keys:tab"), (0x74, "keys:f5")] {
        app.record_step(&key, vec![held]);
        app.record_step(&key, vec![]);
        assert_eq!(saved(&app), want);
    }
    for held in [vec![0xA4], vec![0xA4, 0x73], vec![]] {
        app.record_step(&key, held);
    }
    assert_eq!(saved(&app), "keys:alt+f4");
    for held in [vec![0xA1], vec![]] {
        app.record_step(&key, held);
    }
    assert_eq!(saved(&app), "keys:shift");
    // Letting go of one key of a chord first doesn't lose the chord.
    for held in [vec![0xA2, 0x41], vec![0xA2], vec![]] {
        app.record_step(&key, held);
    }
    assert_eq!(saved(&app), "keys:ctrl+a");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn cycle_buttons_only_switch_between_the_chosen_devices() {
    let (mut app, root) = app("cycle");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    // Output devices: speakers (default), headset. Two inputs would be needed to rotate; pick outputs.
    app.perform(&Action::CycleOutput(vec![
        "speakers".into(),
        "headset".into(),
    ]));
    let is_default = |app: &mut MixerCraft, id: &str| {
        app.audio
            .devices()
            .unwrap()
            .iter()
            .any(|d| d.id == id && d.is_default)
    };
    assert!(is_default(&mut app, "headset"));
    app.perform(&Action::CycleOutput(vec![
        "speakers".into(),
        "headset".into(),
    ]));
    assert!(is_default(&mut app, "speakers"));
    // One chosen device is not enough to switch between.
    let before = app.last_error.clone();
    app.perform(&Action::CycleOutput(vec!["headset".into()]));
    assert!(app.last_error.is_some() || before.is_none());
    assert!(is_default(&mut app, "speakers"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn one_button_can_do_several_things_in_order() {
    let (mut app, root) = app("multi-action");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let ci = *app
        .engine
        .profile()
        .generic_buttons()
        .first()
        .expect("a spare button");
    let key = app.button_key(ci).unwrap();
    // Old-style single action first.
    app.set_button_action(&key, &Action::SetDefaultDevice("headset".into()));
    assert_eq!(app.button_actions(&key).len(), 1);
    // A second output device is refused: a button holds one action of each kind.
    app.set_button_action(
        &format!("{key}#1"),
        &Action::SetDefaultDevice("speakers".into()),
    );
    assert_eq!(app.button_actions(&key).len(), 1, "no second output device");
    assert!(app.toast.is_some());
    // An input device, a media key and a program are other kinds, so they go on the same button.
    app.set_button_action(&format!("{key}#1"), &Action::SetDefaultDevice("mic".into()));
    app.set_button_action(&format!("{key}#2"), &Action::Media(MediaKey::Next));
    app.set_button_action(&format!("{key}#3"), &Action::None);
    let list = app.button_actions(&key);
    assert_eq!(list.len(), 4);
    // ...but not a second input device or media key, nor a cycle of the same direction.
    app.set_button_action(&format!("{key}#3"), &Action::CycleInput(vec![]));
    app.set_button_action(&format!("{key}#3"), &Action::CycleOutput(vec![]));
    app.set_button_action(&format!("{key}#3"), &Action::Media(MediaKey::Stop));
    assert_eq!(app.button_actions(&key), list);
    // Changing a row to another of the same kind is fine (it replaces itself).
    app.set_button_action(&key, &Action::SetDefaultDevice("speakers".into()));
    app.set_button_action(&key, &Action::SetDefaultDevice("headset".into()));
    assert!(app.store.get().mixer.buttons[&key].starts_with("multi:"));
    let default_is = |app: &mut MixerCraft, id: &str| {
        app.audio
            .devices()
            .unwrap()
            .iter()
            .any(|d| d.id == id && d.is_default)
    };
    // Pressing it does all of them: the output and the input device change.
    app.apply(Command::Generic { control: ci });
    assert!(default_is(&mut app, "headset"));
    assert!(default_is(&mut app, "mic"));
    // The list offered for a row leaves out kinds the other rows use, and keeps outputs and inputs apart.
    let taken = app.taken_slots(&list, 3);
    let offered: Vec<String> = app
        .action_sections(&taken)
        .into_iter()
        .map(|s| s.title)
        .collect();
    assert!(
        !offered
            .iter()
            .any(|t| t == "Media and system" || t == "Switch speakers" || t == "Switch microphone"),
        "{offered:?}"
    );
    let all: Vec<String> = app
        .action_sections(&[])
        .into_iter()
        .map(|s| s.title)
        .collect();
    assert!(
        all.iter().any(|t| t == "Switch speakers") && all.iter().any(|t| t == "Switch microphone"),
        "{all:?}"
    );
    // It counts as set up while any row is.
    assert!(app.button_actions(&key).iter().any(Action::is_ready));
    // Removing down to nothing clears the setting.
    app.set_button_actions(&key, &[]);
    assert!(!app.store.get().mixer.buttons.contains_key(&key));
    // The page draws with several rows.
    app.set_button_actions(&key, &list);
    app.page = Page::Buttons;
    frames(&mut app, &ctx, 3);
    let _ = std::fs::remove_dir_all(root);
}

/// A tiny mono 16-bit WAV (a quiet tone), for the soundboard tests.
fn write_wav(path: &Path, seconds: u32) {
    let rate = 8_000_u32;
    let samples: Vec<u8> = (0..rate * seconds)
        .flat_map(|i| (((i as f32 * 0.1).sin() * 8000.0) as i16).to_le_bytes())
        .collect();
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend((36 + samples.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16_u32.to_le_bytes());
    b.extend(1_u16.to_le_bytes());
    b.extend(1_u16.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * 2).to_le_bytes());
    b.extend(2_u16.to_le_bytes());
    b.extend(16_u16.to_le_bytes());
    b.extend(b"data");
    b.extend((samples.len() as u32).to_le_bytes());
    b.extend(samples);
    std::fs::write(path, b).unwrap();
}

#[test]
fn buttons_take_any_gestures_and_a_held_sound_stops_on_release() {
    use mixercraft_core::action::SoundMode;
    use mixercraft_core::gesture::Phase;
    let (mut app, root) = app("gestures");
    let ctx = egui::Context::default();
    let ci = *app
        .engine
        .profile()
        .generic_buttons()
        .first()
        .expect("a spare button");
    let key = app.button_key(ci).unwrap();
    let wav = root.join("Sounds").join("beep.wav");
    write_wav(&wav, 20);

    // Gestures are the user's to define, in any combination.
    let hold = Gesture::new(1, true);
    let triple = Gesture::new(3, false);
    app.add_button_gesture(&key, hold);
    app.add_button_gesture(&key, triple);
    app.add_button_gesture(&key, hold);
    assert_eq!(app.button_gestures(&key), vec![hold, triple]);
    assert!(!app.button_has_action(&key));
    let sound = Action::Sound(SoundSettings {
        path: wav.to_string_lossy().into_owned(),
        mode: SoundMode::WhileHeld,
        ..Default::default()
    });
    app.set_button_action(&format!("{key}{}", hold.suffix()), &sound);
    assert!(app.button_has_action(&key), "a gesture's action counts");

    let voice = format!("{key}{}#0", hold.suffix());
    let wait = |app: &MixerCraft, want: bool| {
        (0..300).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            app.sound.is_playing(&voice) == want
        })
    };
    let event = |phase| {
        vec![GestureEvent {
            control: ci,
            gesture: hold,
            phase,
        }]
    };
    app.run_gesture_events(event(Phase::Start));
    assert!(wait(&app, true), "holding starts the sound");
    app.run_gesture_events(event(Phase::End));
    assert!(wait(&app, false), "letting go stops it");

    // A recording started by a held gesture is tracked and ended on release.
    let rec = Action::Record(RecordSettings::default());
    app.set_button_action(&format!("{key}{}", triple.suffix()), &rec);
    app.perform_keyed(&rec, "k");
    assert!(app.rec_active.contains("k"));
    app.end_action(&rec, "k");
    assert!(!app.rec_active.contains("k"));

    // The Buttons page and the sound editor draw.
    app.page = Page::Buttons;
    app.button_gesture.insert(key.clone(), Some(hold));
    app.open_sound_editor(
        format!("{key}{}#0", hold.suffix()),
        SoundSettings {
            path: wav.to_string_lossy().into_owned(),
            ..Default::default()
        },
    );
    frames(&mut app, &ctx, 3);
    // Saving puts the settings on the button.
    app.sound_edit.as_mut().unwrap().s.speed = 1.5;
    let ed = app.sound_edit.take().unwrap();
    app.set_button_action(&ed.key, &Action::Sound(ed.s.clone()));
    assert!(matches!(
        &app.button_actions(&format!("{key}{}", hold.suffix()))[0],
        Action::Sound(s) if (s.speed - 1.5).abs() < 1e-6
    ));

    // A record button's recording can be picked before it exists, and the settings tab draws.
    assert!(app.recordings().iter().any(|r| r.0 == "Recording"));
    app.open_sound_editor(
        "x".into(),
        SoundSettings {
            path: app
                .recording_path("Recording")
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        },
    );
    frames(&mut app, &ctx, 2);
    app.sound_edit = None;
    app.store.update(|p| p.sound.cable = "CABLE Input".into());
    app.page = Page::Settings;
    app.settings_tab = SettingsTab::Soundboard;
    frames(&mut app, &ctx, 2);
    assert_eq!(app.routed.cable, "CABLE Input");

    // Removing a gesture takes its actions with it.
    app.remove_button_gesture(&key, hold);
    assert_eq!(app.button_gestures(&key), vec![triple]);
    assert!(
        app.button_actions(&format!("{key}{}", hold.suffix()))
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_double_press_does_not_also_do_the_single_press() {
    let (mut app, root) = app("doublepress");
    let ci = *app
        .engine
        .profile()
        .generic_buttons()
        .first()
        .expect("a spare button");
    let key = app.button_key(ci).unwrap();
    app.set_button_actions(&key, &[Action::SetDefaultDevice("headset".into())]);
    let (double, triple) = (Gesture::new(2, false), Gesture::new(3, false));
    app.add_button_gesture(&key, double);
    app.add_button_gesture(&key, triple);
    app.set_button_actions(
        &format!("{key}{}", double.suffix()),
        &[Action::SetDefaultDevice("mic".into())],
    );
    app.set_button_actions(
        &format!("{key}{}", triple.suffix()),
        &[Action::SetDefaultDevice("speakers".into())],
    );
    let default_is = |app: &mut MixerCraft, id: &str| {
        app.audio
            .devices()
            .unwrap()
            .iter()
            .any(|d| d.id == id && d.is_default)
    };
    app.audio.set_default_device("speakers").unwrap();
    let press = |app: &mut MixerCraft, times: usize| {
        for _ in 0..times {
            app.apply(Command::GenericEdge {
                control: ci,
                down: true,
            });
            // The engine also reports the plain press; it must not act by itself.
            app.apply(Command::Generic { control: ci });
            app.apply(Command::GenericEdge {
                control: ci,
                down: false,
            });
        }
    };
    let settle = |app: &mut MixerCraft| {
        std::thread::sleep(Duration::from_millis(400));
        let events = app.gestures.tick(app.now_ms());
        app.run_gesture_events(events);
    };
    press(&mut app, 2);
    assert!(
        !default_is(&mut app, "headset"),
        "nothing yet for one press"
    );
    settle(&mut app);
    assert!(default_is(&mut app, "mic"), "the double press ran");
    assert!(!default_is(&mut app, "headset"), "the single press did not");
    press(&mut app, 3);
    assert!(
        default_is(&mut app, "speakers"),
        "three presses act at once"
    );
    app.audio.set_default_device("speakers").unwrap();
    press(&mut app, 1);
    assert!(!default_is(&mut app, "headset"));
    settle(&mut app);
    assert!(
        default_is(&mut app, "headset"),
        "one press, once it is clear"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn closing_or_minimising_goes_to_the_tray_only_when_asked() {
    let (mut app, root) = app("tray");
    let ctx = egui::Context::default();
    let close = |i: &mut egui::RawInput| {
        let vp = i.viewports.entry(egui::ViewportId::ROOT).or_default();
        vp.events.push(egui::ViewportEvent::Close);
    };
    let commands = |out: &egui::FullOutput| -> Vec<egui::ViewportCommand> {
        out.viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.commands.clone())
            .unwrap_or_default()
    };
    // Default: closing is allowed to close.
    let out = frame_with(&mut app, &ctx, close);
    assert!(!commands(&out).contains(&egui::ViewportCommand::CancelClose));
    assert!(!app.hidden);
    // With the option on, closing is cancelled and the window is hidden.
    app.store.update(|p| p.general.tray_on_close = true);
    let out = frame_with(&mut app, &ctx, close);
    let cmds = commands(&out);
    assert!(
        cmds.contains(&egui::ViewportCommand::CancelClose),
        "{cmds:?}"
    );
    assert!(cmds.contains(&egui::ViewportCommand::Visible(false)));
    assert!(app.hidden);
    // Opening it again from the tray shows it.
    app.show_window(&ctx);
    assert!(!app.hidden);
    // Quit from the tray really closes, even with the option on.
    app.quitting = true;
    let out = frame_with(&mut app, &ctx, close);
    assert!(!commands(&out).contains(&egui::ViewportCommand::CancelClose));
    app.quitting = false;
    // Minimising: only hides when that option is on.
    let minimise = |i: &mut egui::RawInput| {
        i.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .minimized = Some(true);
    };
    app.ignore_minimize_until = Instant::now();
    frame_with(&mut app, &ctx, minimise);
    assert!(!app.hidden, "minimise option is off");
    app.store.update(|p| p.general.tray_on_minimize = true);
    frame_with(&mut app, &ctx, minimise);
    assert!(app.hidden);
    // Turning both options off brings the window back.
    app.store.update(|p| {
        p.general.tray_on_minimize = false;
        p.general.tray_on_close = false;
    });
    frame_with(&mut app, &ctx, |_| {});
    assert!(!app.hidden && app.tray.is_none());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_on_screen_display_appears_for_a_change_and_goes_away() {
    let (mut app, root) = app("osd");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    app.osd_trigger(0, Some(0.5), None);
    assert!(app.osd_until.is_none(), "off by default");
    app.store.update(|p| {
        p.osd.enabled = true;
        p.osd.duration_ms = 600;
    });
    app.engine
        .set_target(0, Target::Session("spotify.exe".into()));
    app.osd_trigger(0, Some(0.5), None);
    assert!(app.osd_until.is_some());
    frames(&mut app, &ctx, 2);
    assert!(!app.osd_key.is_empty(), "it was drawn");
    assert!(app.osd_key.contains("Spotify") || app.osd_key.contains("spotify"));
    app.osd_until = Some(Instant::now() - Duration::from_millis(1));
    frames(&mut app, &ctx, 1);
    assert!(app.osd_until.is_none() && app.osd_key.is_empty());
    // The settings page draws with it on, and the preview button path works.
    app.page = Page::Settings;
    app.osd_preview = true;
    frames(&mut app, &ctx, 3);
    assert!(app.osd_until.is_some());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_store_page_shows_the_catalogue_and_installs_from_a_download() {
    let (mut app, root) = app("store");
    let ctx = egui::Context::default();
    let entries =
        crate::online::parse_index(include_bytes!("../../tests-data/store-index.json")).unwrap();
    app.store_ui.catalog = Some(crate::online::Catalog {
        base: crate::online::SITE_BASE.into(),
        entries: entries.clone(),
        cached: true,
    });
    app.store_ui.state = store_page::CatalogState::Ready;
    app.page = Page::Store;
    frames(&mut app, &ctx, 3);
    app.store_ui.search = "lpd8".into();
    frames(&mut app, &ctx, 2);
    app.store_ui.search.clear();
    app.store_ui.maker = "Akai".into();
    frames(&mut app, &ctx, 2);

    // Remove a profile, then "download" it again from the store.
    let entry = entries
        .iter()
        .find(|e| e.name == "Akai LPD8")
        .unwrap()
        .clone();
    let text = profile_named("Akai LPD8");
    let id = app
        .profiles
        .iter()
        .find(|p| p.name == "Akai LPD8")
        .unwrap()
        .id
        .clone();
    app.delete_profile(&id);
    assert!(!app.profiles.iter().any(|p| p.name == "Akai LPD8"));
    app.store_ui.inbox.push(crate::online::Msg::Profile {
        entry: Box::new(entry.clone()),
        replace: false,
        result: Ok(text),
    });
    frames(&mut app, &ctx, 2);
    assert!(
        app.profiles.iter().any(|p| p.name == "Akai LPD8"),
        "installed"
    );
    assert!(app.store.get().store.installed.contains_key("Akai LPD8"));
    // A failed download is reported, not fatal.
    app.store_ui.inbox.push(crate::online::Msg::Profile {
        entry: Box::new(entry),
        replace: false,
        result: Err("offline".into()),
    });
    frames(&mut app, &ctx, 2);
    assert!(app.toast.as_ref().is_some_and(|t| t.0.contains("Couldn't")));
    // A failed catalogue shows a message and keeps the old list.
    app.store_ui
        .inbox
        .push(crate::online::Msg::Catalog(Err("no network".into())));
    frames(&mut app, &ctx, 2);
    assert!(app.store_ui.catalog.is_some());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn with_no_profile_installed_the_mixer_offers_the_store_import_and_new() {
    let (mut app, root) = app("noprofile");
    let ctx = egui::Context::default();
    for p in app.profiles.clone() {
        app.profile_store.delete(&p.name).unwrap();
    }
    app.refresh_profiles();
    assert!(app.profiles.is_empty());
    app.page = Page::Mixer;
    frames(&mut app, &ctx, 3);
    // "Create a new profile" from the prompt.
    app.new_profile();
    assert_eq!(app.profiles.len(), 1);
    frames(&mut app, &ctx, 2);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_artcraft_theme_is_not_offered_and_old_settings_move_off_it() {
    let (app, root) = app("themes");
    assert!(app.style.library().iter().all(|t| t.id != "craft.artcraft"));
    assert!(app.style.library().iter().any(|t| t.id == "craft.pro"));
    assert!(app.style.library().len() >= 10, "the other themes remain");
    assert_eq!(app.store.get().appearance.theme, "craft.pro");
    let _ = std::fs::remove_dir_all(&root);
    // A settings file from an older version that had ArtCraft selected.
    let root = temp_root("themes-old");
    let paths = Paths::under(root.clone());
    paths.ensure();
    std::fs::write(
        paths.settings.join("config.toml"),
        "schema_version = 1\n[appearance]\ntheme = \"craft.artcraft\"\nmode = \"dark\"\n",
    )
    .unwrap();
    let old = MixerCraft::build(paths);
    assert_eq!(old.store.get().appearance.theme, "craft.pro");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn start_options_are_read_before_the_window_exists() {
    let root = temp_root("startup");
    let dir = root.join("Settings");
    std::fs::create_dir_all(&dir).unwrap();
    let none = crate::prefs::peek_startup(&dir);
    assert!(!none.minimized && !none.tray);
    std::fs::write(
        dir.join("config.toml"),
        "[general]\nstart_minimized = true\ntray_on_close = true\n",
    )
    .unwrap();
    let s = crate::prefs::peek_startup(&dir);
    assert!(s.minimized && s.tray);
    std::fs::write(dir.join("config.toml"), "not toml [[[").unwrap();
    assert!(!crate::prefs::peek_startup(&dir).minimized);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_window_that_starts_minimised_is_told_again_after_it_is_first_drawn() {
    for (tray, wanted) in [
        (true, egui::ViewportCommand::Visible(false)),
        (false, egui::ViewportCommand::Minimized(true)),
    ] {
        let root = temp_root(if tray { "start-tray" } else { "start-taskbar" });
        let paths = Paths::under(root.clone());
        paths.ensure();
        std::fs::write(
            paths.settings.join("config.toml"),
            format!("[general]\nstart_minimized = true\ntray_on_close = {tray}\n"),
        )
        .unwrap();
        let mut app = MixerCraft::build(paths);
        let ctx = egui::Context::default();
        // The second frame matters: the window is shown after the first one is painted.
        for frame in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.window_policy(ui.ctx());
            });
            out.textures_delta.clear();
            let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(commands.contains(&wanted), "frame {frame}: {commands:?}");
        }
        // Opening it from the tray ends that.
        app.show_window(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.window_policy(ui.ctx());
        });
        out.textures_delta.clear();
        assert!(
            !out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&wanted)
        );
        let _ = std::fs::remove_dir_all(root);
    }
}

// ---------- plugin store ----------

use crate::app::store_page::CatalogState;
use crate::online::Msg;
use crate::plugin_index::{self as pi, INDEX_FORMAT, PluginCatalog, PluginInfo};
use sha2::{Digest, Sha256};

/// Build a real `.mc` in memory the way an author's tooling would.
fn package(id: &str, version: &str) -> Vec<u8> {
    let tmp = std::env::temp_dir().join(format!(
        "MixerCraft-pack-{id}-{version}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let src = tmp.join("p");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        src.join("plugin.json"),
        format!(
            r#"{{"id":"{id}","name":"Demo","version":"{version}","author":"t","main":"index.js"}}"#
        ),
    )
    .unwrap();
    std::fs::write(src.join("index.js"), "// demo").unwrap();
    let mc = tmp.join("p.mc");
    mixercraft_plugin_host::package::pack_mc(&src, &mc).unwrap();
    let bytes = std::fs::read(&mc).unwrap();
    let _ = std::fs::remove_dir_all(&tmp);
    bytes
}

fn info_for(bytes: &[u8], id: &str, version: &str) -> PluginInfo {
    PluginInfo {
        id: id.into(),
        name: "Demo".into(),
        version: version.into(),
        file: "plugins/Demo.mc".into(),
        sha256: Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        size: bytes.len() as u64,
        ..PluginInfo::default()
    }
}

#[test]
fn a_download_installs_replaces_and_is_checked_for_identity() {
    let (mut app, root) = app("plugin-store");
    let bytes = package("test.demo", "1.0.0");
    let info = info_for(&bytes, "test.demo", "1.0.0");
    app.finish_plugin_install(&info, Ok(bytes));
    assert!(app.plugins.iter().any(|p| p.id() == "test.demo"));
    assert!(app.paths.plugins.join("test.demo/index.js").is_file());
    assert!(
        !app.paths.plugins.join(".download.mc").exists(),
        "no temp file left"
    );

    // An update replaces it.
    let v2 = package("test.demo", "1.1.0");
    app.finish_plugin_install(&info_for(&v2, "test.demo", "1.1.0"), Ok(v2));
    let p = app.plugins.iter().find(|p| p.id() == "test.demo").unwrap();
    assert_eq!(p.installed.manifest.version, "1.1.0");

    // A package that is not the plugin the store listed is refused and removed.
    let other = package("test.other", "1.0.0");
    app.finish_plugin_install(&info_for(&other, "test.demo", "9.9.9"), Ok(other));
    assert!(!app.paths.plugins.join("test.other").exists());
    // A failed download changes nothing.
    let before = app.plugins.len();
    app.finish_plugin_install(&info, Err("offline".into()));
    assert_eq!(app.plugins.len(), before);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_plugin_tab_draws_in_every_state() {
    let (mut app, root) = app("plugin-store-ui");
    let ctx = egui::Context::default();
    let bytes = package("test.demo", "1.0.0");
    let good = info_for(&bytes, "test.demo", "2.0.0");
    let json = serde_json::json!({
        "format": INDEX_FORMAT, "version": 1,
        "plugins": [{
            "id": good.id, "name": "Demo", "version": "2.0.0", "author": "me",
            "description": "A very long description. ".repeat(40),
            "tags": ["voice", "chat"], "file": good.file, "sha256": good.sha256,
            "screens": true, "homepage": "https://example.com"
        },{
            "id": "needs.new", "name": "Future", "version": "1.0.0", "file": "plugins/F.mc",
            "sha256": good.sha256, "minVersion": "99.0.0"
        }]
    });
    let plugins = pi::parse_index(json.to_string().as_bytes()).unwrap();
    assert_eq!(plugins.len(), 2);
    app.store_ui.plugins.catalog = Some(PluginCatalog {
        base: pi::SITE_BASE.into(),
        plugins,
        cached: false,
    });
    app.store_ui.plugins.state = CatalogState::Ready;
    app.store_ui.tab = crate::app::store_page::StoreTab::Plugins;
    app.page = Page::Store;
    frames(&mut app, &ctx, 3);
    // Busy, failed and searching.
    app.store_ui.plugins.busy.insert("test.demo".into());
    app.store_ui.plugins.state = CatalogState::Failed("offline".into());
    app.store_ui.plugins.search = "zzz".into();
    frames(&mut app, &ctx, 2);
    app.store_ui.plugins.search = "voice".into();
    app.store_ui.plugins.busy.clear();
    frames(&mut app, &ctx, 2);
    // The catalogue message is applied by the same path the worker uses.
    app.store_ui
        .inbox
        .push(Msg::PluginCatalog(Err("nope".into())));
    frames(&mut app, &ctx, 2);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn channel_and_button_settings_open_draw_save_and_apply() {
    use super::control_config::{Draft, LearnSlot};
    use mixercraft_core::config::{ButtonMode, Curve};
    use mixercraft_core::{LightMode, MidiAddress, MidiKind};
    let (mut app, root) = app("channel-settings");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    // A channel that has a fader and a mute button.
    app.open_channel_config(0);
    let win = app.config_win.as_ref().expect("the window opens");
    assert!(win.tabs.len() >= 2, "fader and at least a button tab");
    assert_eq!(win.tabs[0].label, "Fader");
    // It draws on every tab, including a custom curve with outputs, and while waiting to learn.
    for i in 0..app.config_win.as_ref().unwrap().tabs.len() {
        app.config_win.as_mut().unwrap().current = i;
        if let Draft::Fader(f) = &mut app.config_win.as_mut().unwrap().tabs[i].draft {
            f.curve = Curve::Custom(vec![[0.0, 0.0], [0.5, 0.2], [1.0, 1.0]]);
            f.feedback = Some(MidiAddress {
                kind: MidiKind::PitchBend,
                channel: 1,
                number: 0,
            });
            f.outputs.push(Default::default());
        }
        app.cfg_learn = Some(LearnSlot::FaderOutput(0));
        frames(&mut app, &ctx, 2);
    }
    // Edit and save: the fader gets an exponential curve, the mute button a toggle light.
    let mute_tab = app
        .config_win
        .as_ref()
        .unwrap()
        .tabs
        .iter()
        .position(|t| t.label == "Mute button")
        .unwrap();
    let (fader_id, mute_id) = {
        let w = app.config_win.as_mut().unwrap();
        if let Draft::Fader(f) = &mut w.tabs[0].draft {
            f.curve = Curve::Exponential;
            f.feedback = None;
            f.outputs.clear();
        }
        if let Draft::Button(b) = &mut w.tabs[mute_tab].draft {
            b.light = LightMode::Toggle;
            b.mode = ButtonMode::Latching;
        }
        (
            w.tabs[0].control_id.clone(),
            w.tabs[mute_tab].control_id.clone(),
        )
    };
    app.save_config_win();
    assert!(app.config_win.is_none());
    let pid = app.engine.profile().id.clone();
    let prefs = app.store.get();
    assert!(
        prefs
            .mixer
            .fader_config
            .contains_key(&format!("{pid}|{fader_id}"))
    );
    assert!(
        prefs
            .mixer
            .button_config
            .contains_key(&format!("{pid}|{mute_id}"))
    );
    // Reopening shows what was saved; the engine uses it.
    app.open_channel_config(0);
    let w = app.config_win.as_ref().unwrap();
    assert!(matches!(&w.tabs[0].draft, Draft::Fader(f) if f.curve == Curve::Exponential));
    assert!(matches!(&w.tabs[mute_tab].draft, Draft::Button(b) if b.light == LightMode::Toggle));
    app.config_win = None;
    // Settings survive a profile switch back and forth (they belong to the profile).
    let profile = app.engine.profile().clone();
    app.switch_profile(profile);
    app.open_channel_config(0);
    assert!(
        matches!(&app.config_win.as_ref().unwrap().tabs[0].draft, Draft::Fader(f) if f.curve == Curve::Exponential)
    );
    app.config_win = None;
    // A spare button's own settings, from the Buttons page.
    let ci = *app.engine.profile().generic_buttons().first().unwrap();
    app.open_button_config(ci);
    assert_eq!(app.config_win.as_ref().unwrap().tabs.len(), 1);
    frames(&mut app, &ctx, 2);
    // A default draft stores nothing.
    app.save_config_win();
    let id = app.engine.profile().controls[ci].id.clone();
    assert!(
        !app.store
            .get()
            .mixer
            .button_config
            .contains_key(&format!("{pid}|{id}"))
    );
    // The Buttons page and mixer draw with their cogs.
    app.page = Page::Buttons;
    frames(&mut app, &ctx, 2);
    app.page = Page::Mixer;
    frames(&mut app, &ctx, 2);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn back_and_forward_walk_through_the_pages_visited() {
    let (mut app, root) = app("history");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    for page in [Page::Profiles, Page::Plugins, Page::Settings] {
        app.page = page;
        frames(&mut app, &ctx, 2);
    }
    // Alt+Left is the keyboard's back, the same as the mouse's back button.
    let key = |code: egui::Key| {
        let modifiers = egui::Modifiers::ALT;
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100.0, 700.0),
            )),
            events: vec![
                egui::Event::ModifiersChanged(modifiers),
                egui::Event::Key {
                    key: code,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                },
            ],
            ..Default::default()
        }
    };
    let press = |app: &mut MixerCraft, ctx: &egui::Context, code| {
        let _ = ctx.run_ui(key(code), |ui| app.logic_pass(ui.ctx()));
    };
    press(&mut app, &ctx, egui::Key::ArrowLeft);
    assert!(app.page == Page::Plugins, "back to the previous page");
    press(&mut app, &ctx, egui::Key::ArrowLeft);
    assert!(app.page == Page::Profiles);
    press(&mut app, &ctx, egui::Key::ArrowRight);
    assert!(app.page == Page::Plugins, "and forward again");
    // Going somewhere new forgets what was ahead.
    app.page = Page::Buttons;
    frames(&mut app, &ctx, 2);
    press(&mut app, &ctx, egui::Key::ArrowRight);
    assert!(app.page == Page::Buttons, "nothing ahead any more");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_viewed_profile_is_edited_and_saved_without_loading_it() {
    let (mut app, root) = app("view");
    let loaded = app.engine.profile().clone();
    let other = app
        .profiles
        .iter()
        .find(|p| p.id != loaded.id)
        .cloned()
        .unwrap();
    assert!(other.preset);
    app.view_profile(other.clone());
    app.page = Page::Profiles;
    let ctx = egui::Context::default();
    for tab in [
        ProfileTab::Assign,
        ProfileTab::Groups,
        ProfileTab::Controls,
        ProfileTab::Lights,
    ] {
        app.profile_tab = tab;
        frames(&mut app, &ctx, 3);
    }
    let count = other.groups.len();
    app.edit_shown(|p| p.groups.push(Default::default()));
    app.save_profile_if_due_now();
    assert_eq!(
        app.engine.profile(),
        &loaded,
        "the loaded profile is untouched"
    );
    let saved = app.profiles.iter().find(|p| p.id == other.id).unwrap();
    assert_eq!(saved.groups.len(), count + 1);
    assert!(saved.preset, "editing keeps the preset flag");
    app.view_profile(loaded);
    assert!(app.view.is_none());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn plugin_updates_are_offered_skipped_and_installed() {
    let (mut app, root) = app("plugin-updates");
    let ctx = egui::Context::default();
    let v1 = package("test.demo", "1.0.0");
    app.finish_plugin_install(&info_for(&v1, "test.demo", "1.0.0"), Ok(v1));
    let v2 = package("test.demo", "1.1.0");
    let draw = |app: &mut MixerCraft| {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| app.plugin_update_window(ui));
        out.textures_delta.clear();
    };
    let newer = info_for(&v2, "test.demo", "1.1.0");
    let answer = |app: &mut MixerCraft, info: &PluginInfo, asked: bool| {
        app.store_ui.plugins.catalog = Some(PluginCatalog {
            base: pi::SITE_BASE.into(),
            plugins: vec![info.clone()],
            cached: false,
        });
        app.store_ui.plugins.state = CatalogState::Loading;
        app.check_plugin_updates(&ctx, asked);
        app.plugin_check_finished(None);
    };

    answer(&mut app, &newer, false);
    assert!(app.plugin_updates.show, "a newer version is offered");
    assert_eq!(app.plugin_updates.listed, ["test.demo"]);
    draw(&mut app);

    // A skipped version stays quiet at start-up, but a check by hand still shows it.
    app.plugin_updates.show = false;
    app.store.update(|p| {
        p.updates
            .skipped_plugins
            .insert("test.demo".into(), "1.1.0".into());
    });
    answer(&mut app, &newer, false);
    assert!(!app.plugin_updates.show);
    answer(&mut app, &newer, true);
    assert!(app.plugin_updates.show);

    // One that needs a newer MixerCraft is not pushed at start-up.
    let too_new = PluginInfo {
        version: "1.2.0".into(),
        min_version: Some("999.0.0".into()),
        ..newer.clone()
    };
    app.plugin_updates.show = false;
    answer(&mut app, &too_new, false);
    assert!(!app.plugin_updates.show);
    assert!(app.plugin_updates_found()[0].needs.is_some());

    // A failed download is remembered for the window; installing clears the offer.
    app.finish_plugin_install(&newer, Err("offline".into()));
    assert!(app.plugin_updates.failed.contains_key("test.demo"));
    answer(&mut app, &newer, true);
    app.finish_plugin_install(&newer, Ok(v2));
    assert!(app.plugin_updates_found().is_empty());
    draw(&mut app);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_stopped_plugin_can_be_deleted() {
    let (mut app, root) = app("delete-plugin");
    let id = DEMO;
    let dir = app.plugin_mut(id).expect("installed").installed.dir.clone();
    app.set_plugin_enabled(id, true);
    app.confirm_plugin_delete = Some(id.into());
    frames(&mut app, &egui::Context::default(), 2);
    app.delete_plugin(id);
    assert!(!dir.exists());
    assert!(app.plugins.iter().all(|p| p.id() != id));
    assert!(app.store.get().plugins.enabled.iter().all(|x| x != id));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_light_channel_has_knobs_in_place_of_gain() {
    let (mut app, root) = app("light-strip");
    // A stand-in light plugin: tagged "light", with the usual channel endings.
    let dir = app.paths.plugins.join("com.example.lamp");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("plugin.json"),
        r#"{"id":"com.example.lamp","name":"Lamp","version":"1.0.0","author":"me","main":"index.js",
            "mixercraft":{"tags":["Light"]}}"#,
    )
    .unwrap();
    std::fs::write(dir.join("index.js"), "").unwrap();
    app.reload_plugins();
    let lamp = app.plugin_mut("com.example.lamp").unwrap();
    for part in ["bri", "tmp", "hue"] {
        let a = lamp.assignments.entry(format!("desk:{part}")).or_default();
        a.name = format!("Lamp: {part}");
        a.volume = 0.4;
        a.throttle_ms = 50;
    }
    let target = |id: &str| Target::Plugin {
        plugin_id: "com.example.lamp".into(),
        assignment_id: id.into(),
    };
    app.set_gain(0, 0.5);
    app.engine.set_target(0, target("desk:bri"));
    assert!(app.is_light(0));
    assert_eq!(app.gain_of(0), 1.0, "a light's brightness is not scaled");
    assert_eq!(app.knob_value(0, KnobRole::Gain), None);
    assert_eq!(app.knob_value(0, KnobRole::Temperature), Some(0.4));
    assert_eq!(app.knob_value(0, KnobRole::Saturation), None);
    app.set_knob(0, KnobRole::Hue, 0.75);
    assert_eq!(app.knob_value(0, KnobRole::Hue), Some(0.75));
    frames(&mut app, &egui::Context::default(), 3);
    // Mixed with a sound source it is an ordinary channel again.
    app.engine.set_target(
        0,
        Target::from_list(vec![target("desk:bri"), Target::Session("a.exe".into())]),
    );
    assert!(!app.is_light(0));
    assert_eq!(app.gain_of(0), 0.5);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_plugin_channel_has_the_strip_parts_its_plugin_chose() {
    use mixercraft_plugin_host::protocol::{StripButton, StripStyle};
    let (mut app, root) = app("strip-style");
    let id = DEMO;
    let plugin = app.plugin_mut(id).expect("installed");
    plugin.strips.insert(
        "switch".into(),
        StripStyle::default().with(&serde_json::json!({ "button": "power" })),
    );
    let target = |channel: &str| Target::Plugin {
        plugin_id: id.into(),
        assignment_id: channel.into(),
    };
    app.engine.set_target(0, target("switch"));
    let style = app.strip_style(0);
    assert!(!style.meter && !style.solo && style.button == StripButton::Power);
    // Shared with a sound channel, it has a level and Solo again, and a mute button.
    app.engine.set_target(
        0,
        Target::from_list(vec![target("switch"), target("inputVolume")]),
    );
    assert_eq!(app.strip_style(0), StripStyle::default());
    frames(&mut app, &egui::Context::default(), 2);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_missing_controller_can_be_waved_away_but_a_busy_one_cannot() {
    let (mut app, _root) = app("without-midi");
    let ctx = egui::Context::default();
    app.midi_in_state = ConnState::NoDevice("X-TOUCH MINI".into());
    app.in_ports.clear();
    let (_, hint) = app.midi_problem().expect("warns at first");
    assert!(hint.contains("limited functionality") && !hint.contains("Ports found"));
    app.store.update(|p| p.general.without_midi = true);
    assert!(app.midi_problem().is_none());
    frames(&mut app, &ctx, 2);
    app.midi_in_state = ConnState::Failed("X-TOUCH MINI".into(), "in use".into());
    assert!(app.midi_problem().is_some(), "still warns");
}

/// The first spare button of the loaded profile: its control index and settings key.
fn spare(app: &MixerCraft) -> (usize, String) {
    let control = app.engine.profile().generic_buttons()[0];
    (control, app.button_key(control).unwrap())
}

#[test]
fn a_button_mutes_and_sets_levels_of_anything() {
    let (mut app, root) = app("mute-level");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let (control, key) = spare(&app);
    app.set_button_actions(
        &key,
        &[
            Action::Mute {
                target: "session:discord.exe".into(),
                how: MuteHow::Toggle,
            },
            Action::SetLevel {
                target: "session:spotify.exe".into(),
                percent: 30,
            },
        ],
    );
    let discord = |app: &mut MixerCraft| {
        let s = app.audio.sessions().unwrap();
        s.iter().find(|s| s.id == "discord.exe").unwrap().muted
    };
    app.apply(Command::Generic { control });
    frames(&mut app, &ctx, 2);
    assert!(discord(&mut app));
    let spotify = app.audio.sessions().unwrap();
    let spotify = spotify.iter().find(|s| s.id == "spotify.exe").unwrap();
    assert!((spotify.volume - 0.3).abs() < 0.001, "{}", spotify.volume);
    // Toggling again lets it be heard.
    app.apply(Command::Generic { control });
    frames(&mut app, &ctx, 2);
    assert!(!discord(&mut app));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_mute_button_pressed_twice_quickly_ends_up_unmuted() {
    let (mut app, root) = app("mute-twice");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let (control, key) = spare(&app);
    let device = app.devices.iter().find(|d| !d.muted).unwrap().id.clone();
    for target in ["session:discord.exe".into(), format!("device:{device}")] {
        app.set_button_actions(
            &key,
            &[Action::Mute {
                target: target.clone(),
                how: MuteHow::Toggle,
            }],
        );
        let target = crate::app::decode(&target);
        // No frames in between: nothing has been read back from the audio system yet.
        app.apply(Command::Generic { control });
        assert!(app.muted_of(&target));
        app.apply(Command::Generic { control });
        assert!(!app.muted_of(&target));
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_wait_holds_back_the_steps_after_it() {
    let (mut app, root) = app("wait");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let (control, key) = spare(&app);
    let mute = |how| Action::Mute {
        target: "session:discord.exe".into(),
        how,
    };
    app.set_button_actions(
        &key,
        &[
            mute(MuteHow::Mute),
            Action::Wait(100),
            mute(MuteHow::Unmute),
        ],
    );
    let discord = |app: &mut MixerCraft| {
        let s = app.audio.sessions().unwrap();
        s.iter().find(|s| s.id == "discord.exe").unwrap().muted
    };
    app.apply(Command::Generic { control });
    frames(&mut app, &ctx, 1);
    assert!(discord(&mut app), "the second unmute must wait");
    std::thread::sleep(Duration::from_millis(150));
    frames(&mut app, &ctx, 2);
    assert!(!discord(&mut app));
    assert!(app.sequences.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_button_can_switch_profile() {
    let (mut app, root) = app("to-profile");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let (control, key) = spare(&app);
    let now = app.engine.profile().name.clone();
    let other = app
        .profiles
        .iter()
        .find(|p| p.name != now)
        .unwrap()
        .name
        .clone();
    app.set_button_actions(&key, &[Action::SwitchProfile(other.clone())]);
    app.apply(Command::Generic { control });
    frames(&mut app, &ctx, 2);
    assert_eq!(app.engine.profile().name, other);
    // A profile that has gone says so, and nothing changes.
    let (control, key) = spare(&app);
    app.set_button_actions(&key, &[Action::SwitchProfile("No such profile".into())]);
    app.apply(Command::Generic { control });
    frames(&mut app, &ctx, 2);
    assert_eq!(app.engine.profile().name, other);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_button_editor_draws_every_step_and_every_kind_of_choice() {
    let (mut app, root) = app("editor");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let (_, key) = spare(&app);
    app.set_button_actions(
        &key,
        &[
            Action::Mute {
                target: "master".into(),
                how: MuteHow::Toggle,
            },
            Action::SetLevel {
                target: String::new(),
                percent: 50,
            },
            Action::Wait(1000),
            Action::Keys("ctrl+m".into()),
            Action::CycleOutput(Vec::new()),
        ],
    );
    app.page = Page::Buttons;
    frames(&mut app, &ctx, 3);
    app.open_button(key.clone());
    frames(&mut app, &ctx, 3);
    let kinds = app.action_sections(&[]).len();
    for category in 0..kinds {
        app.button_editor.choosing = Some(0);
        app.button_editor.category = category;
        frames(&mut app, &ctx, 2);
    }
    // Choosing another target for a volume step keeps the level that was set.
    app.set_button_action(
        &format!("{key}#1"),
        &Action::SetLevel {
            target: "master".into(),
            percent: 80,
        },
    );
    app.choose_step(
        &key,
        1,
        Action::SetLevel {
            target: "focus".into(),
            percent: 50,
        },
    );
    assert_eq!(
        app.button_actions(&key)[1],
        Action::SetLevel {
            target: "focus".into(),
            percent: 80
        }
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn renaming_a_profile_keeps_button_settings_and_steps_pointing_at_it() {
    let (mut app, root) = app("rename-follow");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let (_, key) = spare(&app);
    let old = app.engine.profile().name.clone();
    app.set_button_actions(&key, &[Action::SwitchProfile(old.clone())]);
    app.store
        .update(|p| _ = p.mixer.button_names.insert(key.clone(), "Home".into()));
    app.rename_shown("Renamed layout".into());
    let (_, new_key) = spare(&app);
    assert_ne!(new_key, key);
    assert_eq!(
        app.button_actions(&new_key),
        [Action::SwitchProfile("Renamed layout".into())]
    );
    assert_eq!(app.store.get().mixer.button_names[&new_key], "Home");
    let _ = std::fs::remove_dir_all(root);
}

/// Run frames until the monitor thread has reported.
fn wait_for_monitors(app: &mut MixerCraft, ctx: &egui::Context) {
    for _ in 0..200 {
        frames(app, ctx, 1);
        if !app.monitors.all().is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no monitor was reported");
}

#[cfg(not(windows))]
#[test]
fn a_monitor_is_a_fader_target_and_mute_turns_it_down_and_back() {
    let (mut app, root) = app("monitor");
    let ctx = egui::Context::default();
    wait_for_monitors(&mut app, &ctx);
    let target = Target::Monitor("display1".into());
    assert_eq!(decode(&encode(&target)), target);
    app.engine.set_target(0, target.clone());
    app.apply(Command::SetVolume {
        group: 0,
        target: target.clone(),
        volume: 0.4,
    });
    let brightness = |app: &MixerCraft| app.monitors.get("display1").unwrap().brightness;
    assert!((brightness(&app) - 0.4).abs() < 0.001);
    app.apply(Command::ToggleMute {
        group: 0,
        target: target.clone(),
    });
    assert!(brightness(&app) == 0.0 && app.muted_of(&target));
    app.apply(Command::ToggleMute { group: 0, target });
    assert!((brightness(&app) - 0.4).abs() < 0.001);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn solo_mutes_the_other_apps_and_puts_them_back_as_they_were() {
    let (mut app, root) = app("solo");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let (control, key) = spare(&app);
    app.audio.set_session_mute("chrome.exe", true).unwrap();
    frames(&mut app, &ctx, 1);
    std::thread::sleep(Duration::from_millis(120));
    frames(&mut app, &ctx, 1);
    app.set_button_actions(
        &key,
        &[Action::Solo {
            target: "session:spotify.exe".into(),
        }],
    );
    let muted = |app: &mut MixerCraft, id: &str| {
        let s = app.audio.sessions().unwrap();
        s.iter().find(|s| s.id == id).unwrap().muted
    };
    app.apply(Command::Generic { control });
    assert!(!muted(&mut app, "spotify.exe"));
    assert!(muted(&mut app, "discord.exe") && muted(&mut app, "chrome.exe"));
    std::thread::sleep(Duration::from_millis(120));
    frames(&mut app, &ctx, 1);
    app.apply(Command::Generic { control });
    assert!(!muted(&mut app, "discord.exe"));
    // It was muted before the solo, so it stays muted.
    assert!(muted(&mut app, "chrome.exe"));
    assert!(app.solos.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn every_new_step_and_the_about_panel_draw() {
    let (mut app, root) = app("about");
    let ctx = egui::Context::default();
    wait_for_monitors(&mut app, &ctx);
    let (_, key) = spare(&app);
    app.set_button_actions(
        &key,
        &[
            Action::Solo {
                target: "session:discord.exe".into(),
            },
            Action::ShowWindow("obs64.exe".into()),
            Action::SetLevel {
                target: "monitor:display1".into(),
                percent: 20,
            },
        ],
    );
    app.page = Page::Buttons;
    app.open_button(key.clone());
    frames(&mut app, &ctx, 3);
    let titles: Vec<String> = app
        .action_sections(&[])
        .into_iter()
        .map(|s| s.title)
        .collect();
    for wanted in ["Solo", "Switch to window"] {
        assert!(titles.iter().any(|t| t == wanted), "{titles:?}");
    }
    for category in 0..titles.len() {
        app.button_editor.choosing = Some(0);
        app.button_editor.category = category;
        frames(&mut app, &ctx, 1);
    }
    app.about_open = true;
    frames(&mut app, &ctx, 3);
    assert!(app.about_open, "it stays open until it is closed");
    let _ = std::fs::remove_dir_all(root);
}

/// Swap in a different pretend audio system and let the app read it.
fn hear(app: &mut MixerCraft, ctx: &egui::Context, audio: MockBackend) {
    app.audio = Box::new(audio);
    app.last_audio = Instant::now() - Duration::from_secs(1);
    frames(app, ctx, 2);
}

fn session(app: &mut MixerCraft, id: &str) -> (f32, bool) {
    let all = app.audio.sessions().unwrap();
    let s = all.iter().find(|s| s.id == id).unwrap();
    (s.volume, s.muted)
}

#[test]
fn a_closed_app_can_be_adjusted_and_gets_the_settings_when_it_starts() {
    let (mut app, root) = app("closed-app");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let target = Target::Session("discord.exe".into());
    app.engine.set_target(0, target.clone());
    hear(&mut app, &ctx, MockBackend::without("discord.exe"));
    assert!(!app.engine.is_active(0));
    app.apply(Command::SetVolume {
        group: 0,
        target: target.clone(),
        volume: 0.3,
    });
    app.apply(Command::ToggleMute { group: 0, target });
    frames(&mut app, &ctx, 3);
    let (volume, muted, ..) = app.engine.view(0);
    assert!((volume - 0.3).abs() < 0.01 && muted, "{volume} {muted}");
    assert!(app.last_error.is_none(), "a closed app is not an error");
    // The controller's ring still shows the level: something on channel one is lit.
    let lit = |app: &MixerCraft| {
        let lights = app.engine.feedback();
        lights.iter().filter(|f| f.0.raw() > 0).count()
    };
    let with_level = lit(&app);
    app.engine.set_held(0, false);
    assert!(lit(&app) < with_level, "the closed app's lights were on");
    // It starts, loud and unmuted, and is brought into line.
    hear(&mut app, &ctx, MockBackend::default());
    let (volume, muted) = session(&mut app, "discord.exe");
    assert!((volume - 0.3).abs() < 0.01 && muted, "{volume} {muted}");
    // Closing it again leaves the channel showing how it was.
    hear(&mut app, &ctx, MockBackend::without("discord.exe"));
    let (volume, muted, ..) = app.engine.view(0);
    assert!((volume - 0.3).abs() < 0.01 && muted, "{volume} {muted}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_app_already_running_is_left_as_it_is() {
    let (mut app, root) = app("running-app");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    app.engine
        .set_target(0, Target::Session("discord.exe".into()));
    app.hold(0, |h| h.position = 0.1);
    frames(&mut app, &ctx, 2);
    assert_eq!(session(&mut app, "discord.exe"), (1.0, false));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_channel_can_be_soloed_from_its_strip() {
    let (mut app, root) = app("strip-solo");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    app.engine
        .set_target(0, Target::Session("spotify.exe".into()));
    app.engine
        .set_target(1, Target::Session("discord.exe".into()));
    hear(&mut app, &ctx, MockBackend::without("chrome.exe"));
    app.toggle_channel_solo(0).unwrap();
    frames(&mut app, &ctx, 2);
    assert!(app.is_soloed(0) && !app.is_soloed(1));
    assert!(app.is_silenced_by_solo(1) && session(&mut app, "discord.exe").1);
    // An app that starts now is quiet too.
    app.audio = Box::new(MockBackend::default());
    app.sessions = app.audio.sessions().unwrap();
    app.mute_new_apps_during_solo();
    assert!(session(&mut app, "chrome.exe").1);
    app.toggle_channel_solo(0).unwrap();
    assert!(!app.is_soloed(0) && !session(&mut app, "chrome.exe").1);
    // What the solo muted was never remembered as the user's choice.
    assert!(!app.held(1).is_some_and(|h| h.muted));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_monitor_channel_has_no_gain_and_is_dimmed_rather_than_muted() {
    let (mut app, root) = app("monitor-strip");
    let ctx = egui::Context::default();
    wait_for_monitors(&mut app, &ctx);
    app.engine.set_target(0, Target::Monitor("display1".into()));
    frames(&mut app, &ctx, 2);
    assert!(app.is_monitor(0));
    assert_eq!(app.knob_value(0, KnobRole::Gain), None);
    let step = Action::Mute {
        target: "monitor:display1".into(),
        how: MuteHow::Toggle,
    };
    assert!(app.action_entry(&step).label.starts_with("Dim / restore"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_step_lists_keep_sound_screens_and_plugins_apart() {
    let (mut app, root) = app("step-lists");
    let ctx = egui::Context::default();
    wait_for_monitors(&mut app, &ctx);
    let id = DEMO;
    let plugin = app.plugin_mut(id).expect("installed");
    for (channel, name) in [
        ("switch", "Lamp"),
        ("voice", "Voice"),
        ("other", "Other voice"),
    ] {
        let mut assignment = crate::plugins::PluginAssignment::default();
        assignment.name = name.into();
        plugin.assignments.insert(channel.into(), assignment);
    }
    plugin.strips.insert(
        "switch".into(),
        mixercraft_plugin_host::protocol::StripStyle::default()
            .with(&serde_json::json!({ "button": "power" })),
    );
    // A plugin channel on a fader is not "missing": it is listed once, under its plugin.
    let lamp = Target::Plugin {
        plugin_id: id.into(),
        assignment_id: "switch".into(),
    };
    app.engine.set_target(0, lamp.clone());
    let listed = app
        .picker_sections()
        .iter()
        .flat_map(|s| &s.entries)
        .filter(|e| e.key == lamp)
        .count();
    assert_eq!(listed, 1);

    let sections = app.action_sections(&[]);
    let section = |title: &str| sections.iter().find(|s| s.title == title).expect(title);
    for title in ["Mute", "Set volume", "Solo"] {
        for e in &section(title).entries {
            assert!(
                !e.key.contains("monitor:") && !e.key.contains("plugin:"),
                "{title}: {}",
                e.key
            );
        }
    }
    let screens = section("Screens");
    assert!(screens.entries.iter().all(|e| e.key.contains("monitor:")));
    let name = app
        .plugins
        .iter()
        .find(|p| p.id() == id)
        .map(|p| p.installed.manifest.name.clone())
        .expect("installed");
    let own = section(&name);
    let labels: Vec<&str> = own.entries.iter().map(|e| e.label.as_str()).collect();
    let has = |start: &str, end: &str| {
        labels
            .iter()
            .any(|l| l.starts_with(start) && l.ends_with(end))
    };
    // Sound channels can be muted; something with a power switch cannot, but has a level.
    assert!(has("Mute / unmute", "Voice"), "{labels:?}");
    assert!(
        !has("", "mute: Lamp") && !has("Turn on", "Lamp"),
        "{labels:?}"
    );
    assert!(has("Set volume", "Voice"), "{labels:?}");
    assert!(has("Solo", "Voice") && !has("Solo", "Lamp"), "{labels:?}");
    assert!(has("Set level", "Lamp"), "{labels:?}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn buttons_can_be_put_in_any_order() {
    let (mut app, root) = app("button-order");
    let ctx = egui::Context::default();
    app.page = Page::Buttons;
    app.button_editor.reordering = true;
    frames(&mut app, &ctx, 3);
    let id = app.engine.profile().id.clone();
    let own = app.engine.profile().generic_buttons();
    let ids: Vec<String> = own
        .iter()
        .map(|i| app.engine.profile().controls[*i].id.clone())
        .collect();
    assert!(ids.len() > 2);
    // The last to the front, then back to the end.
    app.move_button(ids.len() - 1, 0);
    let order = app.store.get().mixer.button_order[&id].clone();
    assert_eq!(order[0], ids[ids.len() - 1]);
    assert_eq!(order[1..], ids[..ids.len() - 1]);
    app.move_button(0, ids.len());
    assert_eq!(app.store.get().mixer.button_order[&id], ids);
    frames(&mut app, &ctx, 3);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_button_can_have_several_steps_from_one_plugin() {
    let (app, root) = app("plugin-steps");
    let step = |button: &str| Action::Plugin {
        plugin_id: DEMO.into(),
        button_id: button.into(),
        amount: None,
    };
    let steps = [step("mute"), step("deafen")];
    assert!(app.taken_slots(&steps, 2).is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_strips_resize_and_have_a_window_of_their_own() {
    let (mut app, root) = app("strips");
    let ctx = egui::Context::default();
    app.page = Page::Mixer;
    frames(&mut app, &ctx, 3);

    app.set_mixer_zoom(500.0);
    assert_eq!(app.mixer_scale(), 2.0, "the size is kept within its limits");
    app.set_mixer_zoom(150.0);
    frames(&mut app, &ctx, 3);
    assert_eq!(app.store.get().general.mixer_zoom, 150);

    for wrap in [false, true] {
        app.store.update(|p| p.general.wrap_mixer = wrap);
        app.show_strips_only(&ctx);
        frames(&mut app, &ctx, 4);
        assert!(app.strips.on);
        assert!(
            app.strips.strip_h > 300.0,
            "the window is sized to the strips"
        );
        app.show_full_window(&ctx);
        frames(&mut app, &ctx, 2);
        assert!(!app.strips.on);
        assert_eq!(app.mixer_scale(), 1.5, "the size is the same in both views");
    }

    // Going to another page brings the whole window back.
    app.show_strips_only(&ctx);
    app.page = Page::Settings;
    frames(&mut app, &ctx, 2);
    assert!(!app.strips.on);
    let _ = std::fs::remove_dir_all(root);
}

/// Run frames in a window of `size`, resizing it whenever the program asks; returns the last size.
fn follow(app: &mut MixerCraft, ctx: &egui::Context, mut size: egui::Vec2) -> egui::Vec2 {
    for _ in 0..8 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            app.logic_pass(ui.ctx());
            app.draw(ui);
        });
        out.textures_delta.clear();
        for view in out.viewport_output.values() {
            for command in &view.commands {
                if let egui::ViewportCommand::InnerSize(asked) = command {
                    size = *asked;
                }
            }
        }
    }
    size
}

#[test]
fn the_strips_window_opens_with_nothing_to_scroll_up_and_down() {
    let (mut app, root) = app("strips-fit");
    let ctx = egui::Context::default();
    app.page = Page::Mixer;
    for wrap in [false, true] {
        for percent in [60.0, 100.0, 160.0] {
            app.store.update(|p| p.general.wrap_mixer = wrap);
            app.set_mixer_zoom(percent);
            let full = egui::vec2(1100.0, 700.0);
            follow(&mut app, &ctx, full);
            app.show_strips_only(&ctx);
            let size = follow(&mut app, &ctx, full);
            let (content, space) = app.strips.drawn;
            assert!(
                content <= space + 0.5,
                "wrap {wrap} at {percent}%: {content} in {space}, window {size:?}"
            );
            assert!(space - content < 40.0, "no big gap under the strips");
            app.show_full_window(&ctx);
        }
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_pin_applies_to_the_strips_window_only() {
    let (mut app, root) = app("pin");
    let ctx = egui::Context::default();
    app.store.update(|p| p.general.strips_on_top = true);
    let level = |app: &mut MixerCraft, strips: bool| {
        let mut out = ctx.run_ui(Default::default(), |ui| {
            if strips {
                app.show_strips_only(ui.ctx());
            } else {
                app.show_full_window(ui.ctx());
            }
        });
        out.textures_delta.clear();
        out.viewport_output
            .values()
            .flat_map(|v| &v.commands)
            .find_map(|c| match c {
                egui::ViewportCommand::WindowLevel(level) => Some(*level),
                _ => None,
            })
    };
    assert_eq!(level(&mut app, true), Some(egui::WindowLevel::AlwaysOnTop));
    assert_eq!(level(&mut app, false), Some(egui::WindowLevel::Normal));
    assert_eq!(
        level(&mut app, true),
        Some(egui::WindowLevel::AlwaysOnTop),
        "it comes back as it was left"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn ctrl_and_the_wheel_resize_the_strips_in_the_full_window() {
    let (mut app, root) = app("wheel");
    let ctx = egui::Context::default();
    app.page = Page::Mixer;
    // One frame with the pointer at `at` and the wheel turned by `notches` with Ctrl held.
    let turn = |app: &mut MixerCraft, at: egui::Pos2, notches: f32| {
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let mut events = vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::PointerMoved(at),
        ];
        if notches != 0.0 {
            events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, notches),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers,
            });
        }
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100.0, 700.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            app.logic_pass(ui.ctx());
            app.draw(ui);
        });
        out.textures_delta.clear();
    };
    // Over a strip, at the usual size and again once enlarged.
    let over = egui::pos2(300.0, 300.0);
    for _ in 0..2 {
        turn(&mut app, over, 0.0);
        turn(&mut app, over, 0.0);
        let before = app.mixer_scale();
        turn(&mut app, over, 3.0);
        for _ in 0..10 {
            turn(&mut app, over, 0.0);
        }
        assert!(app.mixer_scale() > before, "bigger than {before}");
    }
    let bigger = app.mixer_scale();
    turn(&mut app, over, -3.0);
    for _ in 0..10 {
        turn(&mut app, over, 0.0);
    }
    assert!(app.mixer_scale() < bigger, "and smaller again");
    // Not over the strips (the menu down the left): nothing happens.
    let menu = egui::pos2(40.0, 300.0);
    turn(&mut app, menu, 0.0);
    turn(&mut app, menu, 0.0);
    let before = app.mixer_scale();
    turn(&mut app, menu, 3.0);
    for _ in 0..10 {
        turn(&mut app, menu, 0.0);
    }
    assert_eq!(app.mixer_scale(), before);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn whatever_is_set_while_an_app_is_closed_shows_on_the_controller_and_is_applied() {
    let (mut app, root) = app("closed-lights");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    let target = Target::Session("discord.exe".into());
    app.engine.set_target(0, target.clone());
    hear(&mut app, &ctx, MockBackend::without("discord.exe"));
    // What the controller's lights are told, channel by channel.
    let lights = |app: &MixerCraft| -> Vec<u16> {
        app.engine.feedback().iter().map(|f| f.0.raw()).collect()
    };
    let fader = |app: &mut MixerCraft, ctx: &egui::Context, volume| {
        app.apply(Command::SetVolume {
            group: 0,
            target: Target::Session("discord.exe".into()),
            volume,
        });
        frames(app, ctx, 2);
    };
    // The lights follow every change, not just what was there when the app closed.
    fader(&mut app, &ctx, 0.2);
    let low = lights(&app);
    fader(&mut app, &ctx, 0.9);
    assert_ne!(lights(&app), low, "the ring moved with the fader");

    // A spare button's steps are remembered the same way.
    let step = |app: &mut MixerCraft, ctx: &egui::Context, action| {
        app.perform(&action);
        frames(app, ctx, 2);
    };
    let name = encode(&target);
    let before = lights(&app);
    step(
        &mut app,
        &ctx,
        Action::SetLevel {
            target: name.clone(),
            percent: 40,
        },
    );
    step(
        &mut app,
        &ctx,
        Action::Mute {
            target: name,
            how: MuteHow::Toggle,
        },
    );
    assert!(app.last_error.is_none(), "{:?}", app.last_error);
    assert_ne!(lights(&app), before);
    let (volume, muted, ..) = app.engine.view(0);
    assert!((volume - 0.4).abs() < 0.01 && muted, "{volume} {muted}");

    hear(&mut app, &ctx, MockBackend::default());
    let (volume, muted) = session(&mut app, "discord.exe");
    assert!((volume - 0.4).abs() < 0.01 && muted, "{volume} {muted}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn every_plugin_has_a_log_of_its_own_that_starts_at_information() {
    let (mut app, root) = app("plugin-log");
    let ctx = egui::Context::default();
    app.page = Page::Plugins;
    app.plugin_tab = PluginTab::Log;
    for i in 0..app.plugins.len() {
        app.plugin_sel = i;
        let path = app.plugins[i].log.path().map(Path::to_path_buf).unwrap();
        assert!(path.starts_with(&app.paths.logs), "{}", path.display());
        app.plugins[i].record(crate::logger::Level::Info, "hello");
        app.plugins[i].record(crate::logger::Level::Debug, "a detail");
        app.plugins[i].record(crate::logger::Level::Error, "Error: no\n    at x (y.js:1)");
        frames(&mut app, &ctx, 3);
        let shown: Vec<&str> = app.plugins[i]
            .log
            .lines()
            .iter()
            .map(|l| l.text.as_str())
            .collect();
        assert_eq!(shown, ["hello", "Error: no"]);
        assert!(std::fs::read_to_string(&path).unwrap().contains("hello"));
    }
    // A choice made on the tab is remembered and used.
    let id = app.plugins[0].id().to_string();
    app.store.update(|p| {
        let choice = crate::prefs::PluginLogPrefs {
            enabled: false,
            level: "trace".into(),
        };
        p.plugins.logs.insert(id, choice);
    });
    app.apply_plugin_log(0);
    app.plugins[0].record(crate::logger::Level::Error, "not kept");
    assert!(!app.plugins[0].log.text().contains("not kept"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_mono_source_has_one_meter_and_a_mix_has_two() {
    use mixercraft_audio::Peaks;
    let mono = Peaks::mono(0.5);
    assert!(mono.with(Peaks::mono(0.8)).mono);
    assert_eq!(mono.with(Peaks::mono(0.8)).loudest(), 0.8);
    assert!(!mono.with(Peaks::stereo(0.1, 0.9)).mono);
    assert!(
        !Peaks::default().mono,
        "a channel with nothing on it keeps both"
    );
}

#[test]
fn a_plugins_strips_pop_out_into_their_own_window() {
    let (mut app, root) = app("plugin-popout");
    let dir = app.paths.plugins.join("com.example.voice");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("plugin.json"),
        r#"{"id":"com.example.voice","name":"Voice","version":"1.0.0","author":"me","main":"index.js"}"#,
    )
    .unwrap();
    std::fs::write(dir.join("index.js"), "").unwrap();
    app.reload_plugins();
    let people = |n: usize| {
        let strips: Vec<_> = (0..n)
            .map(
                |i| serde_json::json!({"type":"strip","channel":format!("user:{i}"),"label":"Ann"}),
            )
            .collect();
        serde_json::json!({"type":"column","children":[
            {"type":"section","id":"people","title":"In the room",
             "children":[{"type":"row","children":strips}]}]})
    };
    let voice = app.plugin_mut("com.example.voice").unwrap();
    for i in 0..5 {
        let a = voice.assignments.entry(format!("user:{i}")).or_default();
        a.lamp = Some(i == 0);
    }
    voice.screens.insert(
        "main".into(),
        crate::screen_ui::ScreenState::new("Voice".into(), people(2)),
    );
    let ctx = egui::Context::default();
    let full = egui::vec2(1100.0, 700.0);
    follow(&mut app, &ctx, full);
    let which = strips_view::PluginStrips {
        plugin: "com.example.voice".into(),
        screen: "main".into(),
        group: "people".into(),
    };
    app.show_plugin_strips(&ctx, which);
    let two = follow(&mut app, &ctx, full);
    assert!(app.strips.on && app.page == Page::Plugins);
    let (content, space) = app.strips.drawn;
    assert!(
        content <= space + 0.5,
        "nothing to scroll: {content} in {space}"
    );

    // Three more people arrive: the window widens to hold them.
    app.plugin_mut("com.example.voice")
        .unwrap()
        .screens
        .get_mut("main")
        .unwrap()
        .replace("Voice".into(), people(5));
    let five = follow(&mut app, &ctx, two);
    assert!(five.x > two.x + 200.0, "{two:?} then {five:?}");

    // Wrapping stacks them in a narrower, taller window, and back again.
    app.set_wrap(true);
    let stacked = follow(&mut app, &ctx, five);
    assert!(
        stacked.x < five.x && stacked.y > five.y,
        "{five:?} then {stacked:?}"
    );
    let (content, space) = app.strips.drawn;
    assert!(content <= space + 0.5, "all rows fit: {content} in {space}");
    app.set_wrap(false);
    let five = follow(&mut app, &ctx, stacked);
    assert!(five.x > stacked.x && five.y < stacked.y);

    // Ctrl and the mouse wheel over the strips makes them bigger.
    let before = app.mixer_scale();
    for _ in 0..3 {
        let mut out = frame_with(&mut app, &ctx, |input| {
            input
                .events
                .push(egui::Event::PointerMoved(egui::pos2(100.0, 200.0)));
            input.events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, 1.0),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::COMMAND,
                source: egui::MouseWheelSource::Wheel,
            });
        });
        out.textures_delta.clear();
    }
    assert!(
        app.mixer_scale() > before,
        "{before} then {}",
        app.mixer_scale()
    );
    app.set_mixer_zoom(100.0);
    follow(&mut app, &ctx, five);

    // The mixer's strips are sized for themselves, not for the plugin's.
    app.show_full_window(&ctx);
    app.page = Page::Mixer;
    follow(&mut app, &ctx, full);
    app.show_strips_only(&ctx);
    let mixer = follow(&mut app, &ctx, full);
    assert!(app.strips.plugin.is_none() && mixer.x > five.x);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_wheel_moves_the_control_under_the_pointer_and_nothing_else() {
    // At the usual size and drawn bigger, as the strips are when zoomed.
    for scale in [1.0, 1.6] {
        let ctx = egui::Context::default();
        let pal = crate::style::Palette::fallback();
        let (mut fader, mut knob, mut scrolled) = (0.5_f32, 0.5_f32, 0.0_f32);
        let mut places = [egui::Pos2::ZERO; 2];
        // Draw a fader and a knob on a page tall enough to scroll, then turn the wheel at `at`.
        let mut frame = |at: Option<egui::Pos2>, places: &mut [egui::Pos2; 2]| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 500.0),
                )),
                ..Default::default()
            };
            if let Some(at) = at {
                input.events.push(egui::Event::PointerMoved(at));
                input.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, -1.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: Default::default(),
                    source: egui::MouseWheelSource::Wheel,
                });
            }
            let mut out = ctx.run_ui(input, |ui| {
                let page = egui::ScrollArea::vertical().auto_shrink([false, false]);
                let shown = page.show(ui, |ui| {
                    zoom::scaled(ui, "wheel_test", scale, |ui| {
                        let origin = ui.next_widget_position();
                        let on_screen = |p: egui::Pos2| origin + (p - origin) * scale;
                        ui.horizontal(|ui| {
                            let id = ui.make_persistent_id("fader");
                            places[0] =
                                on_screen(ui.next_widget_position() + egui::vec2(10.0, 60.0));
                            if let Some(v) = crate::channel::fader(ui, id, fader, true, None, &pal)
                            {
                                fader = v;
                            }
                            let look = crate::channel::Knob {
                                size: 34.0,
                                min: 0.0,
                                default: None,
                                tint: pal.accent,
                                hover: "",
                                reading: None,
                            };
                            places[1] =
                                on_screen(ui.next_widget_position() + egui::vec2(17.0, 17.0));
                            let id = ui.make_persistent_id("knob");
                            if let Some(v) = crate::channel::knob(ui, id, knob, look, &pal) {
                                knob = v;
                            }
                        });
                    });
                    ui.allocate_space(egui::vec2(10.0, 2000.0));
                });
                scrolled = shown.state.clamped_offset().y;
            });
            out.textures_delta.clear();
            (fader, knob, scrolled)
        };
        for _ in 0..3 {
            frame(None, &mut places);
        }
        let [over_fader, over_knob] = places;
        frame(Some(over_fader), &mut places);
        let mut now = (0.0, 0.0, 0.0);
        for _ in 0..30 {
            now = frame(None, &mut places);
        }
        assert!(
            now.0 < 0.5 && now.1 == 0.5,
            "only the fader, at {scale}: {now:?}"
        );
        assert_eq!(now.2, 0.0, "the page stays put, at {scale}");

        let moved = now.0;
        frame(Some(over_knob), &mut places);
        for _ in 0..30 {
            now = frame(None, &mut places);
        }
        assert!(
            now.1 < 0.5 && now.0 == moved,
            "only the knob, at {scale}: {now:?}"
        );
        assert_eq!(now.2, 0.0, "the page stays put, at {scale}");

        // Away from both, the wheel scrolls the page as usual.
        let (fader_was, knob_was) = (now.0, now.1);
        frame(Some(egui::pos2(500.0, 100.0)), &mut places);
        for _ in 0..30 {
            now = frame(None, &mut places);
        }
        assert!(now.2 > 0.0, "the page scrolls, at {scale}");
        assert_eq!((now.0, now.1), (fader_was, knob_was));
    }
}

#[test]
fn a_small_knobs_reading_stays_up_while_it_is_turned() {
    let ctx = egui::Context::default();
    let pal = crate::style::Palette::fallback();
    let mut value = 0.5_f32;
    let mut at = egui::Pos2::ZERO;
    // One frame of a lone knob; returns whether its reading is on screen.
    let mut frame = |events: Vec<egui::Event>, at: &mut egui::Pos2| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 300.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            ui.add_space(100.0);
            *at = ui.next_widget_position() + egui::vec2(15.0, 15.0);
            let reading = |v: f32| format!("Reading {:.0}", v * 100.0);
            let look = crate::channel::Knob {
                size: 30.0,
                min: 0.0,
                default: None,
                tint: pal.accent,
                hover: "",
                reading: Some(&reading),
            };
            let id = ui.make_persistent_id("small knob");
            if let Some(v) = crate::channel::knob(ui, id, value, look, &pal) {
                value = v;
            }
        });
        out.textures_delta.clear();
        let words = format!("Reading {:.0}", value * 100.0);
        out.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.text() == words,
            _ => false,
        })
    };
    frame(vec![], &mut at);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let start = at;
    frame(vec![egui::Event::PointerMoved(start)], &mut at);
    frame(vec![button(start, true)], &mut at);
    // Dragged well away from the knob, the reading follows along.
    let mut shown = false;
    for step in 1..=6 {
        let to = start - egui::vec2(0.0, 12.0 * step as f32);
        shown = frame(vec![egui::Event::PointerMoved(to)], &mut at);
    }
    assert!(shown, "the reading is up during a drag");
    frame(vec![button(start - egui::vec2(0.0, 72.0), false)], &mut at);
    // And while the wheel turns it.
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -1.0),
        phase: egui::TouchPhase::Move,
        modifiers: Default::default(),
        source: egui::MouseWheelSource::Wheel,
    };
    frame(vec![egui::Event::PointerMoved(start)], &mut at);
    frame(vec![wheel], &mut at);
    for _ in 0..5 {
        shown = frame(vec![], &mut at);
    }
    assert!(shown, "the reading is up while scrolling");
    assert!(
        value > 0.5,
        "dragged up, then nudged down a little: {value}"
    );
}

#[test]
fn pages_with_nothing_installed_offer_the_store() {
    let (mut app, root) = app("nothing-installed");
    let ctx = egui::Context::default();
    app.profiles.clear();
    app.plugins.clear();
    for page in [Page::Mixer, Page::Buttons, Page::Plugins] {
        app.page = page;
        frames(&mut app, &ctx, 3);
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_second_solo_moves_or_adds_as_chosen() {
    use crate::prefs::SoloMode;
    let (mut app, root) = app("solo-modes");
    let ctx = egui::Context::default();
    frames(&mut app, &ctx, 2);
    for (group, id) in ["spotify.exe", "discord.exe", "chrome.exe"]
        .iter()
        .enumerate()
    {
        app.engine.set_target(group, Target::Session((*id).into()));
    }
    let heard = |app: &mut MixerCraft| {
        ["spotify.exe", "discord.exe", "chrome.exe"].map(|id| !session(app, id).1)
    };
    // One of them is muted before any solo, and stays so afterwards.
    app.audio.set_session_mute("chrome.exe", true).unwrap();
    app.sessions = app.audio.sessions().unwrap();

    // Move: the second takes over; pressing it again puts everything back.
    app.toggle_channel_solo(0).unwrap();
    assert_eq!(heard(&mut app), [true, false, false]);
    app.toggle_channel_solo(1).unwrap();
    assert_eq!(heard(&mut app), [false, true, false]);
    assert!(app.is_soloed(1) && !app.is_soloed(0));
    app.toggle_channel_solo(1).unwrap();
    assert_eq!(heard(&mut app), [true, true, false]);

    // Add: each is heard as well, and each can be dropped on its own.
    app.store.update(|p| p.mixer.solo_mode = SoloMode::Add);
    app.toggle_channel_solo(0).unwrap();
    app.toggle_channel_solo(2).unwrap();
    assert_eq!(heard(&mut app), [true, false, true]);
    app.toggle_channel_solo(0).unwrap();
    assert_eq!(heard(&mut app), [false, false, true]);
    app.toggle_channel_solo(2).unwrap();
    assert_eq!(heard(&mut app), [true, true, false]);
    assert!(app.solos.is_empty());

    // A plugin's channels are pressed once each, however quickly the solo moves.
    app.store.update(|p| p.mixer.solo_mode = SoloMode::Move);
    let plugin = app.plugin_mut(DEMO).expect("installed");
    for name in ["a", "b", "c"] {
        let mut channel = crate::plugins::PluginAssignment::default();
        channel.name = name.into();
        plugin.assignments.insert(name.into(), channel);
    }
    app.toggle_plugin_solo(DEMO, "a").unwrap();
    app.toggle_plugin_solo(DEMO, "b").unwrap();
    let muted: Vec<bool> = app
        .plugin_mut(DEMO)
        .unwrap()
        .assignments
        .values()
        .map(|a| a.muted)
        .collect();
    assert_eq!(muted, [true, false, true]);
    app.end_solo().unwrap();
    assert!(
        app.plugin_mut(DEMO)
            .unwrap()
            .assignments
            .values()
            .all(|a| !a.muted)
    );
    let _ = std::fs::remove_dir_all(root);
}
