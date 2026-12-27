//! MixerCraft: control Windows volumes, and more, with a MIDI controller.

// A desktop program: no console window, in debug builds too. Problems go to the log file in
// the Logs folder (and, for a crash, a message box).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod actions;
mod app;
mod appicon;
mod channel;
mod colour;
mod diag;
mod dialogs;
mod icons;
#[macro_use]
mod logger;
mod markdown;
mod monitors;
mod online;
mod osd;
mod picker;
mod plugin_index;
mod plugin_log;
mod plugins;
mod prefs;
mod problem;
mod profiles;
mod screen_ui;
mod shortcuts;
mod style;
mod tray;
mod update;
mod widgets;
mod windows_list;

/// Find the program's folders, open the window and run the app.
fn main() -> eframe::Result {
    let paths = mixercraft_core::paths::Paths::discover();
    diag::init(&paths.logs);
    update::clean_up();
    // Before anything writes to Settings: a new installation is told apart from an old one.
    if let Some(folder) = std::env::current_exe()
        .ok()
        .as_deref()
        .and_then(|e| e.parent())
    {
        for problem in mixercraft_core::defaults::deliver(&folder.join("Defaults"), &paths) {
            diag::step(&format!("Couldn't copy a starter file. Details: {problem}"));
        }
    }
    // wgpu would otherwise also try Vulkan, whose implicit layers (overlays from OBS, Discord, Steam,
    // GPU vendors...) are a known source of startup crashes. DX12 is always present on Windows 10+.
    // Set WGPU_BACKEND yourself (vulkan, gl, dx12) to override.
    #[cfg(windows)]
    if std::env::var_os("WGPU_BACKEND").is_none() {
        // SAFETY: still single-threaded here, before any other thread exists.
        unsafe { std::env::set_var("WGPU_BACKEND", "dx12") };
    }

    diag::step("creating window");
    let start = prefs::peek_startup(&paths.settings);
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("MixerCraft")
        .with_inner_size(start.size.unwrap_or([1420.0, 650.0]))
        .with_min_inner_size([760.0, 480.0])
        .with_icon(appicon::egui_icon());
    if start.minimized {
        // With a tray icon the window starts hidden (the app opens it from the tray). Without
        // one the app minimises it on its first frame.
        if start.tray {
            viewport = viewport.with_visible(false);
        }
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let result = eframe::run_native(
        "MixerCraft",
        options,
        Box::new(move |cc| {
            diag::step("window and renderer ready; building app");
            Ok(Box::new(app::MixerCraft::new(cc, paths)))
        }),
    );
    diag::step("event loop exited");
    if let Err(e) = &result {
        crate::log_error!("The window couldn't be opened. Details: {e}");
    }
    result
}
