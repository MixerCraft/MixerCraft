//! The application: its state, start-up, and the frame-by-frame loop.
//!
//! Each page and area of behaviour lives in its own module beside this one.

use crate::dialogs::{self, Pending, Purpose};
use crate::icons::{IconCache, IconKind};
use crate::picker::{self, Entry, PickerStyle, Section};
use crate::plugins::{PluginEntry, RunState};
use crate::prefs::Prefs;
use crate::style::{Palette, Style};
use crate::tray::Tray;
use crate::{diag, profiles};
use craft_settings::{Location, SaveStatus, SettingsStore};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke};
use mixercraft_audio::{AudioBackend, DeviceInfo, Flow, MockBackend, Peaks, SessionInfo};
use mixercraft_core::action::{MuteHow, RecordFrom, RecordSettings, SoundSettings};
use mixercraft_core::gesture::{Gesture, GestureEvent, Gestures};
use mixercraft_core::midi::MidiKind;
use mixercraft_core::paths::Paths;
use mixercraft_core::profile::KnobRole;
use mixercraft_core::{
    Action, Command, Control, ControlKind, Engine, FeedbackSync, Group, KeyCombo, MediaKey,
    MidiMessage, Profile, ProfileStore, Relative, Target, next_in_cycle,
};
use mixercraft_midi::{MidiInputStream, MidiOutputPort};
use mixercraft_plugin_host::manifest::SettingKind;
use mixercraft_plugin_host::protocol::{StripButton, StripStyle};
use mixercraft_plugin_host::{ButtonKind, discover, legacy_plugin_dir};
use mixercraft_sound::Source;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The pages listed down the left side of the window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Mixer,
    Profiles,
    Store,
    Buttons,
    Plugins,
    Settings,
}

/// The tabs of the Profiles page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ProfileTab {
    Assign,
    Groups,
    Controls,
    /// Which lights each channel uses by default.
    Lights,
}

/// The tabs of the Plugins page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PluginTab {
    Info,
    Settings,
    /// One of the plugin's own screens (see `plugin_screen`).
    Screen,
    Log,
}

/// What state a MIDI port is in, shown to the user (a silent failure is what made "nothing happens").
#[derive(Clone, Debug, PartialEq)]
enum ConnState {
    /// No matching port; holds the name we were looking for ("" if none is chosen).
    NoDevice(String),
    Open(String),
    Failed(String, String),
}

/// One line of the MIDI monitor on the Diagnostics tab.
struct MonitorLine {
    text: String,
    /// What the message is bound to; empty = unmapped.
    mapped: Vec<String>,
    at: Instant,
}

/// The tabs of the Settings page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Logging,
    Soundboard,
    Diagnostics,
}

/// A plugin found in MIDI Mixer's own folder, offered by the import dialog.
struct MmPlugin {
    name: String,
    version: String,
    dir: PathBuf,
    /// Already in MixerCraft's Plugins folder, so it is skipped.
    have: bool,
    /// Ticked in the import dialog (everything new starts ticked).
    chosen: bool,
}

/// The whole application: everything it remembers while running.
pub struct MixerCraft {
    /// Pages visited before / after this one, for the mouse's back and forward buttons.
    nav_back: Vec<Page>,
    /// Pages gone back from, for the forward button.
    nav_fwd: Vec<Page>,
    /// The page shown last frame.
    nav_last: Page,
    /// What the controller's small screens currently show.
    scribble: mixercraft_core::scribble::ScribbleState,
    /// When the screens were last updated.
    scribble_at: Instant,
    /// Microphones kept open so their level meters move.
    watched_inputs: Vec<String>,
    /// Set when keeping a microphone open failed, so it is not retried every frame.
    watched_inputs_failed: bool,
    /// Whether the last listing from Windows audio failed (so it is logged once, not ten times a second).
    audio_failing: bool,
    /// Lets the MIDI thread wake the window when a message arrives.
    egui_ctx: Option<egui::Context>,
    /// The Settings tab in view.
    settings_tab: SettingsTab,
    /// Plugins found in MIDI Mixer, while the import window is open.
    mm_import: Option<Vec<MmPlugin>>,
    /// The Profiles / Plugins list on the left is folded away.
    list_collapsed: bool,
    /// The log file chosen on the Logs tab.
    log_view: crate::logger::Which,
    /// The log's contents as last read, and when.
    log_text: Option<(Instant, String)>,
    /// Name typed for a new custom theme.
    new_theme_name: String,
    /// Accent colour chosen for a new custom theme.
    new_theme_accent: Color32,
    /// Background tint chosen for a new custom theme.
    new_theme_neutral: Color32,
    /// Theme awaiting the "are you sure?" answer for deletion.
    confirm_theme_delete: Option<String>,
    /// What Windows reports about MIDI devices, filled in by a background thread.
    probe: std::sync::Arc<std::sync::Mutex<Option<diag::MidiProbe>>>,
    /// Why listing the MIDI ports failed.
    scan_error: Option<String>,
    /// Colours and themes.
    style: Style,
    /// Program icons already loaded.
    icons: IconCache,
    /// Keeps the controller's lights and motor faders up to date.
    feedback: FeedbackSync,
    /// The program that has the keyboard focus, for "focused app" channels.
    focused: Option<String>,
    /// Whether the MIDI input is open.
    midi_in_state: ConnState,
    /// Whether the MIDI output is open.
    midi_out_state: ConnState,
    /// Recent MIDI messages, for the Diagnostics tab.
    monitor: VecDeque<MonitorLine>,
    /// How many messages did something.
    mapped_count: u32,
    /// How many messages matched nothing.
    unmapped_count: u32,
    /// When the focused program was last looked up.
    last_focus: Instant,
    /// The most recent error and when it happened.
    last_error: Option<(String, Instant)>,
    /// The user's settings, saved automatically.
    store: SettingsStore<Prefs>,
    /// Where everything is kept.
    paths: Paths,
    /// The Profiles folder.
    profile_store: ProfileStore,
    /// Every profile in the Profiles folder.
    profiles: Vec<Profile>,
    /// A file dialog that is open, and what it is for.
    dialog: Option<Pending>,
    /// Profile id awaiting the "are you sure?" answer for deletion.
    confirm_delete: Option<String>,
    /// A plugin (by id) waiting for the user to confirm it should be deleted.
    confirm_plugin_delete: Option<String>,
    /// The button whose key combination is being recorded from the keyboard.
    recording_keys: Option<String>,
    /// State of the Store page.
    store_ui: store_page::StoreUi,
    /// Parsed plugin info pages, by their text.
    page_cache: std::collections::HashMap<String, Vec<crate::markdown::Block>>,
    /// The tray icon, when there is one.
    tray: Option<Tray>,
    /// Why the tray icon could not be made.
    tray_error: Option<String>,
    /// Minimise to the taskbar on the first frame (start minimised, no tray).
    start_minimize: bool,
    /// Until when a window that starts hidden or minimised is told so again (see `window_policy`).
    start_settling: Option<Instant>,
    /// The window is hidden in the tray.
    hidden: bool,
    /// Quit was chosen, so closing the window must really close it.
    quitting: bool,
    /// Ignore "minimised" briefly after restoring from the tray.
    ignore_minimize_until: Instant,
    /// The on-screen display's window.
    osd_win: Option<crate::osd::Window>,
    /// When the display should disappear.
    osd_until: Option<Instant>,
    /// The channel the display is showing.
    osd_group: usize,
    /// What the display was last drawn from, to avoid redrawing it.
    osd_key: String,
    /// A button whose device list should open on the next frame.
    open_cycle: Option<String>,
    /// What is open on the Buttons page.
    button_editor: button_editor::ButtonEditor,
    /// Buttons whose later steps are waiting for a "wait" step to finish.
    sequences: Vec<actions::Sequence>,
    /// Whether the list of apps has been read at least once.
    apps_read: bool,
    /// "<profile id>|<group index>" -> what the channel controlled, and which of those apps were
    /// running, at the last look.
    present: BTreeMap<String, (String, Vec<String>)>,
    /// The solos that are on: at most one for each kind of thing.
    solos: Vec<solo::Solo>,
    /// Monitors whose brightness can be set.
    monitors: crate::monitors::Monitors,
    /// The programs with a window, listed when the button editor needs them.
    windows: Vec<crate::windows_list::Program>,
    /// Whether the About panel is open.
    about_open: bool,
    /// A profile a button asked for. It is loaded between frames, not while the button is handled.
    next_profile: Option<String>,
    /// What the display is heading for / showing now (the bar glides, the number settles).
    osd_target: f32,
    /// Volume the display is showing, gliding towards the real one.
    osd_shown: f32,
    /// When the display was last animated.
    osd_last: Instant,
    /// Mute state known straight from the button press, until the audio system confirms it.
    osd_muted: Option<(bool, Instant)>,
    /// Show the display once with the first channel (the settings' Preview button).
    osd_preview: bool,
    /// Keys held right now while recording (virtual-key codes, in the order they went down).
    rec_down: Vec<u16>,
    /// The fullest combination held since the last time everything was released.
    rec_best: Vec<u16>,
    /// The audio system.
    audio: Box<dyn AudioBackend>,
    /// Which audio system is in use.
    audio_name: String,
    /// Apps that currently have sound.
    sessions: Vec<SessionInfo>,
    /// Playback and recording devices.
    devices: Vec<DeviceInfo>,
    /// The mapping between the controller and what it controls.
    engine: Engine,
    /// The open MIDI input.
    midi_in: Option<MidiInputStream>,
    /// The open MIDI output.
    midi_out: Option<MidiOutputPort>,
    /// MIDI inputs available.
    in_ports: Vec<String>,
    /// MIDI outputs available.
    out_ports: Vec<String>,
    /// Recent events shown in the status bar.
    activity: VecDeque<String>,
    /// When the latest MIDI message arrived.
    last_activity: Option<Instant>,
    /// A new window size waiting to be saved (width, height, when it was first seen).
    size_pending: Option<(u32, u32, Instant)>,
    strips: strips_view::StripsView,
    /// Soundboard playback and recording.
    sound: mixercraft_sound::SoundEngine,
    /// The virtual microphone set-up last given to the sound engine.
    routed: mixercraft_sound::MicRoute,
    /// Press-once / twice / hold detection for spare buttons.
    gestures: Gestures,
    /// Start time, the reference for gesture timing.
    clock: Instant,
    /// Which gesture's actions each button on the Buttons page is showing (None = the plain press).
    button_gesture: BTreeMap<String, Option<Gesture>>,
    /// The soundboard editor, while open.
    sound_edit: Option<sound_editor::SoundEditor>,
    /// Recordings in progress, by the key of the action that started them.
    rec_active: HashSet<String>,
    /// Installed plugins.
    plugins: Vec<PluginEntry>,
    /// The page in view.
    page: Page,
    /// The tab of the Profiles page in view.
    profile_tab: ProfileTab,
    /// The plugin selected on the Plugins page.
    plugin_sel: usize,
    /// The tab of the Plugins page in view.
    plugin_tab: PluginTab,
    /// Which screen of the selected plugin is showing.
    plugin_screen: String,
    /// The channel selected on the Profiles page.
    sel_group: usize,
    /// The control selected on the Profiles page.
    sel_control: usize,
    /// Control waiting for the next MIDI message to take its address.
    learning: Option<usize>,
    /// The settings window for a channel or button, if open, and the address field waiting for MIDI learn.
    config_win: Option<control_config::ConfigWin>,
    /// The address field waiting for MIDI learn.
    cfg_learn: Option<control_config::LearnSlot>,
    /// A profile open on the Profiles page that is not the loaded one.
    view: Option<profile_page::View>,
    /// Set when the loaded profile changed; it is saved shortly after the last edit.
    profile_dirty: Option<Instant>,
    /// Name typed for the profile.
    saved_as: String,
    /// When audio was last polled.
    last_audio: Instant,
    /// When the device list was last refreshed.
    last_devices: Instant,
    /// Where each channel's fader is (0..1), kept apart from the gain so the two never move each other.
    fader_pos: Vec<Option<f32>>,
    /// When the app last set a fader's volume; the real volume lags behind for a moment after.
    fader_set_at: Vec<Option<Instant>>,
    /// Left/right level of each channel, for the meters.
    meters: Vec<Peaks>,
    /// Latest level of each device.
    device_peaks: std::collections::HashMap<String, Peaks>,
    /// When MIDI ports were last scanned.
    last_scan: Instant,
    /// A short message at the bottom of the window, and when it appeared.
    toast: Option<(String, Instant)>,
    /// True until the first frame has run.
    first_frame: bool,
    /// New-version checks, downloads and the "Update available" window.
    updater: crate::update::Updater,
    /// The check for newer versions of installed plugins, and its window.
    plugin_updates: plugin_updates::PluginUpdates,
}

/// Open Windows audio, falling back to a stand-in (with its reason) where that is not possible.
fn make_audio() -> (Box<dyn AudioBackend>, String) {
    let mock = |why: &str| -> (Box<dyn AudioBackend>, String) {
        (Box::new(MockBackend::default()), format!("mock ({why})"))
    };
    if diag::safe_mode() {
        return mock("safe mode");
    }
    #[cfg(windows)]
    {
        // WASAPI lives on its own thread: COM stays off the window thread, and a stuck device can't freeze the UI.
        let made = mixercraft_audio::ThreadedBackend::spawn(|| {
            mixercraft_audio::wasapi::Wasapi::new().map(|w| Box::new(w) as Box<dyn AudioBackend>)
        });
        match made {
            Ok(b) => (Box::new(b), "WASAPI".into()),
            Err(e) => {
                crate::log_error!("Couldn't open Windows audio. Details: {e}");
                mock("Windows audio couldn't be opened")
            }
        }
    }
    #[cfg(not(windows))]
    mock("not Windows")
}

/// A channel target as text, for saving.
fn encode(t: &Target) -> String {
    match t {
        // A list of targets: "|" can't appear in an executable name, so it separates them.
        Target::Multi(list) => list.iter().map(encode).collect::<Vec<_>>().join("|"),
        Target::Unassigned => String::new(),
        Target::Master => "master".into(),
        Target::Focus => "focus".into(),
        Target::Session(s) => format!("session:{s}"),
        Target::Device(d) => format!("device:{d}"),
        Target::Monitor(m) => format!("monitor:{m}"),
        Target::Plugin {
            plugin_id,
            assignment_id,
        } => format!(
            "plugin:{plugin_id}/{}",
            // A plugin names its channels as it likes; "|" would read as a list.
            assignment_id.replace('%', "%25").replace('|', "%7C")
        ),
    }
}

/// Read back a saved channel target.
fn decode(s: &str) -> Target {
    if s.contains('|') {
        return Target::from_list(s.split('|').map(decode_one).collect());
    }
    decode_one(s)
}

/// Read back a single (not listed) target.
fn decode_one(s: &str) -> Target {
    if s == "master" {
        Target::Master
    } else if s == "focus" {
        Target::Focus
    } else if let Some(x) = s.strip_prefix("session:") {
        Target::Session(x.into())
    } else if let Some(x) = s.strip_prefix("device:") {
        Target::Device(x.into())
    } else if let Some(x) = s.strip_prefix("monitor:") {
        Target::Monitor(x.into())
    } else if let Some((p, a)) = s.strip_prefix("plugin:").and_then(|x| x.split_once('/')) {
        Target::Plugin {
            plugin_id: p.into(),
            assignment_id: a.replace("%7C", "|").replace("%25", "%"),
        }
    } else {
        Target::Unassigned
    }
}

#[cfg(test)]
mod target_text_tests {
    use super::{Target, decode, encode};

    #[test]
    fn a_plugin_channel_keeps_any_name() {
        let odd = |a: &str| Target::Plugin {
            plugin_id: "p".into(),
            assignment_id: a.into(),
        };
        for t in [
            odd("in:Cam | Main"),
            odd("100%7C/x"),
            Target::from_list(vec![odd("a|b"), Target::Master]),
        ] {
            assert_eq!(decode(&encode(&t)), t);
        }
        // Settings saved before read as they did.
        assert_eq!(decode("plugin:p/desk:bri"), odd("desk:bri"));
    }
}

mod about;
mod actions;
mod button_editor;
mod buttons_page;
mod channels;
mod control_config;
mod devices;
mod held;
mod mixer_page;
mod plugin_log_tab;
mod plugin_page;
mod plugin_store;
mod plugin_updates;
mod profile_page;
mod settings;
mod shell;
mod solo;
mod sound_editor;
mod store_page;
mod strips_view;
mod updates;
mod zoom;

impl MixerCraft {
    /// Load the settings, profiles and plugins and open the devices.
    pub fn new(_cc: &eframe::CreationContext<'_>, paths: Paths) -> Self {
        Self::build(paths)
    }

    /// Everything `new` does, without needing a window (so tests can build the app too).
    fn build(paths: Paths) -> Self {
        diag::step("opening settings");
        let (mut store, report) =
            SettingsStore::<Prefs>::open(Location::Dir(paths.settings.clone()));
        let mut toast = report.has_problems().then(|| {
            (
                "Settings had problems; a backup was kept (see the Settings folder).".to_string(),
                Instant::now(),
            )
        });
        let profile_store = ProfileStore::new(paths.profiles.clone());
        let (profiles, problems) = profile_store.load_all();
        if let Some(p) = problems.first() {
            toast = Some((
                crate::problem::report("Skipped a profile that couldn't be read", p),
                Instant::now(),
            ));
        }
        // The ArtCraft suite theme is not offered in the list; fall back if it is the saved choice.
        if store.get().appearance.theme == crate::style::HIDDEN_THEME {
            store.update(|p| p.appearance.theme = crate::style::DEFAULT_THEME.into());
        }
        let prefs = store.get().clone();
        if prefs.general.start_with_windows {
            shell::set_autostart(true);
        }
        crate::logger::configure(
            prefs.logging.enabled,
            crate::logger::Level::from_id(&prefs.logging.level),
            prefs.logging.midi,
        );

        diag::step("loading profile");
        let profile = profiles
            .iter()
            .find(|p| p.name == prefs.general.profile)
            .cloned()
            .or_else(|| profiles.first().cloned())
            .unwrap_or_else(profiles::blank);
        let mut engine = Engine::new(profile);
        engine.pickup = prefs.general.pickup;
        if let Some(t) = prefs.mixer.targets.get(&engine.profile().id) {
            for (i, s) in t.iter().enumerate().take(engine.profile().groups.len()) {
                engine.set_target(i, decode(s));
            }
        }

        diag::step("starting audio");
        let (audio, audio_name) = make_audio();
        diag::step(&format!("audio ready: {audio_name}"));
        let saved_as = engine.profile().name.clone();
        let mut style = Style::new(env!("CARGO_PKG_VERSION"), &paths.themes);
        style.set_appearance(&prefs.appearance);
        let mut app = Self {
            store,
            paths,
            profile_store,
            profiles,
            dialog: None,
            confirm_delete: None,
            confirm_plugin_delete: None,
            recording_keys: None,
            store_ui: store_page::StoreUi::default(),
            page_cache: std::collections::HashMap::new(),
            tray: None,
            tray_error: None,
            start_minimize: false,
            start_settling: None,
            hidden: false,
            quitting: false,
            ignore_minimize_until: Instant::now(),
            osd_win: None,
            osd_until: None,
            osd_group: 0,
            osd_key: String::new(),
            open_cycle: None,
            button_editor: Default::default(),
            sequences: Vec::new(),
            next_profile: None,
            apps_read: false,
            present: BTreeMap::new(),
            solos: Vec::new(),
            monitors: crate::monitors::Monitors::start(),
            about_open: false,
            windows: Vec::new(),
            osd_target: 0.0,
            osd_shown: 0.0,
            osd_last: Instant::now(),
            osd_muted: None,
            osd_preview: false,
            rec_down: Vec::new(),
            rec_best: Vec::new(),
            audio,
            audio_name,
            sessions: Vec::new(),
            devices: Vec::new(),
            engine,
            midi_in: None,
            midi_out: None,
            in_ports: Vec::new(),
            out_ports: Vec::new(),
            activity: VecDeque::new(),
            last_activity: None,
            size_pending: None,
            strips: Default::default(),
            sound: mixercraft_sound::SoundEngine::new(),
            routed: mixercraft_sound::MicRoute::default(),
            gestures: Gestures::default(),
            clock: Instant::now(),
            button_gesture: BTreeMap::new(),
            sound_edit: None,
            rec_active: HashSet::new(),
            plugins: Vec::new(),
            page: Page::Mixer,
            profile_tab: ProfileTab::Assign,
            plugin_sel: 0,
            plugin_tab: PluginTab::Info,
            plugin_screen: String::new(),
            sel_group: 0,
            sel_control: 0,
            learning: None,
            config_win: None,
            cfg_learn: None,
            view: None,
            profile_dirty: None,
            saved_as,
            // In the past, so the first frame reads the apps rather than waiting for the next turn.
            last_audio: Instant::now() - Duration::from_secs(10),
            last_devices: Instant::now() - Duration::from_secs(10),
            fader_pos: Vec::new(),
            fader_set_at: Vec::new(),
            meters: Vec::new(),
            device_peaks: std::collections::HashMap::new(),
            last_scan: Instant::now() - Duration::from_secs(10),
            probe: Default::default(),
            scan_error: None,
            style,
            new_theme_name: String::new(),
            new_theme_accent: Color32::from_rgb(0xff, 0x88, 0x00),
            new_theme_neutral: Color32::from_rgb(0x26, 0x26, 0x2a),
            confirm_theme_delete: None,
            nav_back: Vec::new(),
            nav_fwd: Vec::new(),
            nav_last: Page::Mixer,
            scribble: Default::default(),
            scribble_at: Instant::now(),
            watched_inputs: Vec::new(),
            watched_inputs_failed: false,
            audio_failing: false,
            egui_ctx: None,
            settings_tab: SettingsTab::General,
            mm_import: None,
            list_collapsed: false,
            log_view: crate::logger::Which::General,
            log_text: None,
            icons: IconCache::default(),
            feedback: FeedbackSync::default(),
            focused: None,
            midi_in_state: ConnState::NoDevice(String::new()),
            midi_out_state: ConnState::NoDevice(String::new()),
            monitor: VecDeque::new(),
            mapped_count: 0,
            unmapped_count: 0,
            last_focus: Instant::now() - Duration::from_secs(10),
            last_error: None,
            toast,
            first_frame: true,
            updater: crate::update::Updater::new(),
            plugin_updates: Default::default(),
        };
        // Started hidden (see main): remember it, so the tray's Open brings the window back.
        let start = crate::prefs::peek_startup(&app.paths.settings);
        app.hidden = start.minimized && start.tray;
        app.start_minimize = start.minimized && !start.tray;
        app.start_settling = start
            .minimized
            .then(|| Instant::now() + shell::START_SETTLE);
        if !diag::safe_mode() {
            diag::step("loading plugins");
            app.reload_plugins();
            for i in 0..app.plugins.len() {
                if prefs
                    .plugins
                    .enabled
                    .iter()
                    .any(|id| id == app.plugins[i].id())
                {
                    app.start_plugin(i);
                }
            }
            diag::probe_midi_async(app.probe.clone());
        }
        app.push_configs();
        app.fold_press_once();
        diag::step("app built");
        app
    }

    /// Show a short message at the bottom of the window.
    fn notify(&mut self, msg: String) {
        self.toast = Some((msg, Instant::now()));
    }

    // ---------- per-frame work ----------

    /// Keeps the window size so it opens the same next time (saved once it has stopped changing).
    fn remember_window_size(&mut self, ctx: &egui::Context) {
        let (rect, max, min) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.inner_rect,
                v.maximized.unwrap_or(false) || v.fullscreen.unwrap_or(false),
                v.minimized.unwrap_or(false),
            )
        });
        let Some(r) = rect else { return };
        // The strips-only window is not the size to open at next time.
        if self.strips.on || max || min || r.width() < 400.0 || r.height() < 300.0 {
            return;
        }
        let (w, h) = (r.width().round() as u32, r.height().round() as u32);
        let g = &self.store.get().general;
        if (g.window_width, g.window_height) == (w, h) {
            self.size_pending = None;
            return;
        }
        match self.size_pending {
            Some((pw, ph, since)) if (pw, ph) == (w, h) => {
                if since.elapsed() >= Duration::from_millis(800) {
                    self.size_pending = None;
                    self.store.update(|p| {
                        p.general.window_width = w;
                        p.general.window_height = h;
                    });
                } else {
                    ctx.request_repaint_after(Duration::from_millis(850));
                }
            }
            _ => {
                self.size_pending = Some((w, h, Instant::now()));
                ctx.request_repaint_after(Duration::from_millis(850));
            }
        }
    }

    /// The mouse's back and forward buttons (and Alt+Left / Alt+Right) walk through the pages visited.
    fn navigate_history(&mut self, ctx: &egui::Context) {
        use egui::{Key, PointerButton};
        let (back, forward) = ctx.input(|i| {
            (
                i.pointer.button_pressed(PointerButton::Extra1)
                    || (i.modifiers.alt && i.key_pressed(Key::ArrowLeft)),
                i.pointer.button_pressed(PointerButton::Extra2)
                    || (i.modifiers.alt && i.key_pressed(Key::ArrowRight)),
            )
        });
        if back && let Some(p) = self.nav_back.pop() {
            self.nav_fwd.push(self.page);
            self.page = p;
        } else if forward && let Some(p) = self.nav_fwd.pop() {
            self.nav_back.push(self.page);
            self.page = p;
        } else if self.page != self.nav_last {
            // Went somewhere new by clicking: what was "forward" is gone.
            self.nav_back.push(self.nav_last);
            self.nav_back.truncate(60);
            self.nav_fwd.clear();
        }
        self.nav_last = self.page;
    }
}

impl MixerCraft {
    /// Per-frame work: files, MIDI, audio, plugins, settings.
    fn logic_pass(&mut self, ctx: &egui::Context) {
        if self.first_frame {
            diag::step("first frame");
        }
        if self.egui_ctx.is_none() {
            self.egui_ctx = Some(ctx.clone());
        }
        self.navigate_history(ctx);
        self.remember_window_size(ctx);
        self.style.update(ctx);
        self.icons.new_frame();
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        for p in dropped {
            self.install_dropped(&p);
        }
        self.poll_dialog();
        self.poll_key_recording(ctx);
        self.poll_online(ctx);
        self.window_policy(ctx);
        self.scan_ports();
        self.poll_audio();
        self.monitors.poll();
        self.pump_midi();
        self.pump_gestures(ctx);
        self.pump_sequences(ctx);
        self.sync_route();
        self.poll_sound();
        self.poll_updates(ctx);
        self.poll_plugin_updates(ctx);
        let mut notes = Vec::new();
        for p in &mut self.plugins {
            notes.extend(p.poll());
        }
        if let Some(n) = notes.pop() {
            self.notify(n);
        }
        self.sync_engine();
        if std::mem::take(&mut self.osd_preview) {
            self.osd_group = 0;
            let v = self.engine.view(0).0;
            self.osd_trigger(0, Some(v), None);
        }
        self.osd_tick();
        self.save_profile_if_due();
        crate::logger::flush_if_dirty();

        let tick = self.store.tick(Instant::now());
        if let SaveStatus::Failed(e) = &tick.status {
            self.toast = Some((
                crate::problem::report("Couldn't save settings", e),
                Instant::now(),
            ));
        }
        if let Some(deadline) = tick.next_deadline {
            ctx.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
        }
        // While the on-screen display is up, run at ~120 fps so it follows the fader smoothly.
        // Quiet most of the time: MIDI wakes the window by itself, meters ask for frames while they
        // move, and mouse use repaints as usual. The rest only needs to look at audio and plugins
        // a few times a second, and less still while the window is minimised.
        let minimized = ctx.input(|i| i.viewport().minimized).unwrap_or(false);
        ctx.request_repaint_after(Duration::from_millis(if self.osd_until.is_some() {
            8
        } else if minimized {
            250
        } else {
            100
        }));
        if self.first_frame {
            diag::step("first logic pass done");
        }
    }

    /// The pop-ups and dialogs that can be open over any view.
    fn dialogs(&mut self, ui: &mut egui::Ui) {
        self.confirm_delete_modal(ui);
        self.confirm_plugin_delete_modal(ui);
        self.control_config_window(ui);
        self.sound_editor_window(ui);
        self.midi_mixer_import_window(ui);
        self.update_window(ui);
        self.about_window(ui);
        self.plugin_update_window(ui);
    }

    /// Draw the whole window.
    fn draw(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        // Leaving the mixer (the mouse's back button, say) brings the whole window back.
        if self.strips.on && self.page != self.strips_page() {
            self.show_full_window(ui.ctx());
        }
        if self.strips.on {
            self.strips_only_page(ui);
            self.dialogs(ui);
            return;
        }
        egui::Panel::left("rail")
            .exact_size(92.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(pal.sunken)
                    .inner_margin(egui::Margin::symmetric(8, 8))
                    .stroke(Stroke::new(1.0, pal.divider)),
            )
            .show(ui, |ui| self.rail(ui));
        egui::Panel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(pal.sunken)
                    .inner_margin(egui::Margin::symmetric(14, 6))
                    .stroke(Stroke::new(1.0, pal.divider)),
            )
            .show(ui, |ui| self.status_bar(ui));
        if matches!(self.page, Page::Plugins | Page::Profiles) {
            if self.list_collapsed {
                egui::Panel::left("list_folded")
                    .exact_size(34.0)
                    .resizable(false)
                    .frame(
                        egui::Frame::new()
                            .fill(pal.panel)
                            .inner_margin(egui::Margin::symmetric(4, 8))
                            .stroke(Stroke::new(1.0, pal.divider)),
                    )
                    .show(ui, |ui| {
                        if ui
                            .add_sized([26.0, 26.0], egui::Button::new("›"))
                            .on_hover_text("Show the list again")
                            .clicked()
                        {
                            self.list_collapsed = false;
                        }
                    });
            } else {
                egui::Panel::left("list")
                    .default_size(240.0)
                    .show(ui, |ui| self.list_pane(ui));
            }
        }
        // A little room above the status bar, so that nothing runs into its outline.
        let mut page = egui::Frame::central_panel(ui.style());
        page.inner_margin.bottom = 14;
        egui::CentralPanel::default()
            .frame(page)
            .show(ui, |ui| match self.page {
                Page::Mixer => self.mixer_page(ui),
                // These pages have a width they need: narrower than that, they scroll sideways.
                Page::Profiles => side_scroll(ui, "profiles", 760.0, |ui| self.profile_page(ui)),
                Page::Store => self.store_page(ui),
                Page::Buttons => self.buttons_page(ui),
                Page::Plugins => side_scroll(ui, "plugins", 600.0, |ui| self.plugins_page(ui)),
                Page::Settings => self.settings_page(ui),
            });
        self.dialogs(ui);
        if self.first_frame {
            self.first_frame = false;
            diag::step("first frame drawn");
        }
    }
}

impl eframe::App for MixerCraft {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.logic_pass(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self) {
        diag::step("exiting");
        // Nothing should be left muted by a solo nobody can undo.
        if let Err(e) = self.end_solo() {
            crate::log_warn!("Couldn't unmute after a solo. Details: {e}");
        }
        self.save_profile_if_due_now();
        let _ = self.store.flush();
        for p in &mut self.plugins {
            p.stop();
        }
    }
}

// ---------- widgets ----------

/// A small status light.
fn dot(ui: &mut egui::Ui, on: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter().circle_filled(
        rect.center(),
        4.5,
        if on {
            Color32::from_rgb(80, 190, 110)
        } else {
            Color32::from_gray(110)
        },
    );
}

/// Inner width of a mixer channel; the card adds its margin and outline around this.
/// A button key with an optional `#row` suffix: which of the button's actions is meant.
fn split_row(key: &str) -> (&str, usize) {
    match key.rsplit_once('#') {
        Some((base, n)) => n.parse().map_or((key, 0), |row| (base, row)),
        None => (key, 0),
    }
}

/// Inner width of a mixer channel.
const STRIP_W: f32 = 112.0;
/// Padding inside a mixer channel's card.
const STRIP_MARGIN: f32 = 8.0;
/// Width of a whole card, margin and outline included.
const STRIP_OUTER_W: f32 = STRIP_W + STRIP_MARGIN * 2.0 + 2.0;

/// A small coloured label.
fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.label(
        RichText::new(format!(" {text} "))
            .small()
            .color(Color32::WHITE)
            .background_color(color),
    );
}

/// A dropdown of checkboxes for picking several control ids. Returns true if the selection changed.
fn multi_select(
    ui: &mut egui::Ui,
    id: &str,
    options: &[(String, String)],
    selected: &mut Vec<String>,
) -> bool {
    let text = if selected.is_empty() {
        "Select…".to_string()
    } else {
        selected
            .iter()
            .map(|s| {
                options
                    .iter()
                    .find(|(i, _)| i == s)
                    .map_or("(missing)", |(_, n)| n.as_str())
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut changed = false;
    ui.scope(|ui| {
        egui::ComboBox::from_id_salt(id)
            .icon(crate::widgets::chevron)
            .width(230.0)
            .selected_text(text)
            .show_ui(ui, |ui| {
                if options.is_empty() {
                    ui.label(RichText::new("No suitable controls").weak());
                }
                for (cid, name) in options {
                    let mut on = selected.contains(cid);
                    if ui.checkbox(&mut on, name).changed() {
                        if on {
                            selected.push(cid.clone());
                        } else {
                            selected.retain(|x| x != cid);
                        }
                        changed = true;
                    }
                }
            });
    });
    changed
}

/// The name of a MIDI message type as profiles write it.
fn command_name(k: MidiKind) -> &'static str {
    match k {
        MidiKind::ControlChange => "CC",
        MidiKind::Note => "NoteOn",
        MidiKind::PitchBend => "Pitch",
        MidiKind::ChannelPressure => "Aftertouch",
    }
}

/// The label and colour that identify a kind of control.
fn kind_tag(k: &ControlKind) -> (&'static str, Color32) {
    match k {
        ControlKind::Fader(_) => ("fader", Color32::from_rgb(60, 190, 150)),
        ControlKind::Button(_) => ("button", Color32::from_rgb(90, 140, 240)),
        ControlKind::Indicator(_) => ("indicator", Color32::from_rgb(230, 170, 40)),
    }
}

impl MixerCraft {
    /// The navigation bar down the left side.
    fn rail(&mut self, ui: &mut egui::Ui) {
        use crate::channel::Glyph;
        let pal = self.style.palette.clone();
        ui.add_space(6.0);
        let mut go = None;
        let mut item = |ui: &mut egui::Ui, page: Page, label: &str, glyph: Glyph, current: Page| {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(76.0, 54.0), egui::Sense::click());
            let on = current == page;
            let p = ui.painter();
            if on {
                p.rect_filled(rect, 10.0, pal.accent.gamma_multiply(0.16));
                p.rect_filled(
                    Rect::from_center_size(
                        Pos2::new(rect.left() + 1.5, rect.center().y),
                        egui::vec2(3.0, 22.0),
                    ),
                    1.5,
                    pal.accent,
                );
            } else if resp.hovered() {
                p.rect_filled(rect, 10.0, pal.hover.gamma_multiply(0.6));
            }
            let ink = if on {
                pal.accent_text
            } else if resp.hovered() {
                pal.text
            } else {
                pal.muted
            };
            crate::channel::glyph(p, glyph, rect.center() - egui::vec2(0.0, 8.0), ink);
            p.text(
                rect.center() + egui::vec2(0.0, 15.0),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(11.5),
                ink,
            );
            if resp.clicked() {
                go = Some(page);
            }
        };
        let current = self.page;
        for (page, label, glyph) in [
            (Page::Mixer, "Mixer", Glyph::Mixer),
            (Page::Buttons, "Buttons", Glyph::Buttons),
            (Page::Plugins, "Plugins", Glyph::Plugins),
            (Page::Profiles, "Profiles", Glyph::Profiles),
            (Page::Store, "Store", Glyph::Store),
        ] {
            item(ui, page, label, glyph, current);
            ui.add_space(2.0);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(6.0);
            item(ui, Page::Settings, "Settings", Glyph::Settings, current);
            ui.add_space(4.0);
            let recent = self
                .last_activity
                .is_some_and(|t| t.elapsed() < Duration::from_millis(150));
            let (colour, text) = match &self.midi_in_state {
                ConnState::Open(_) => (pal.good, if recent { "MIDI •" } else { "MIDI" }),
                ConnState::Failed(..) => (pal.bad, "MIDI error"),
                ConnState::NoDevice(_) if self.store.get().general.without_midi => {
                    (pal.faint, "MIDI off")
                }
                ConnState::NoDevice(_) => (pal.warn, "no MIDI"),
            };
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                if recent {
                    ui.painter()
                        .circle_filled(rect.center(), 7.0, colour.gamma_multiply(0.3));
                }
                ui.painter().circle_filled(rect.center(), 4.0, colour);
                ui.label(RichText::new(text).small().color(pal.muted));
            });
        });
        if let Some(p) = go {
            self.page = p;
        }
    }

    /// The line along the bottom: profile, version, MIDI and audio state.
    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let pal = self.style.palette.clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            // The version takes the right-hand corner first; the rest fills what is left.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // As tall as the size slider from the start, so everything sits on one line.
                ui.set_min_height(20.0);
                let version = format!("v{}", crate::update::CURRENT);
                if strips_view::status_word(ui, &version, pal.muted, 0.0)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("About MixerCraft")
                    .clicked()
                {
                    self.about_open = true;
                }
                ui.add_space(10.0);
                if self.page == Page::Mixer {
                    self.zoom_control(ui);
                    ui.add_space(10.0);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("Profile  {}", self.engine.profile().name))
                            .small()
                            .color(pal.muted),
                    );
                    ui.add_space(10.0);
                    let without = self.store.get().general.without_midi;
                    let (text, color) = match &self.midi_in_state {
                        ConnState::Open(n) => (format!("MIDI in: {n}"), pal.good),
                        ConnState::NoDevice(_) if without => ("MIDI off".to_string(), pal.muted),
                        ConnState::NoDevice(w) if w.is_empty() => {
                            ("MIDI in: none selected".to_string(), pal.warn)
                        }
                        ConnState::NoDevice(w) => (format!("MIDI in: “{w}” not found"), pal.warn),
                        ConnState::Failed(n, _) => {
                            (format!("MIDI in: couldn't open “{n}”"), pal.bad)
                        }
                    };
                    ui.label(RichText::new(text).small().color(color));
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(format!(
                            "Audio: {} · {} apps",
                            self.audio_name,
                            self.sessions.len()
                        ))
                        .small(),
                    );
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(
                            self.activity
                                .front()
                                .map_or("no MIDI activity".to_string(), |a| format!("last: {a}")),
                        )
                        .small()
                        .color(pal.faint),
                    );
                    if let Some((msg, _)) = self
                        .toast
                        .as_ref()
                        .filter(|(_, at)| at.elapsed() < Duration::from_secs(8))
                    {
                        ui.add_space(10.0);
                        ui.add(
                            egui::Label::new(RichText::new(msg).small().color(pal.warn)).truncate(),
                        );
                    }
                });
            });
        });
    }

    // ---------- button actions ----------

    // ---------- gestures ----------

    // ---------- profiles page ----------

    // ---------- plugins page ----------
}

/// A single, ordinary press.
const PRESS_ONCE: Gesture = Gesture::new(1, false);

/// The line under a record action saying how to start and stop it.
fn record_help(gesture: Option<Gesture>, has_gestures: bool) -> String {
    match gesture {
        Some(g) if g.hold => format!(
            "{}: records while you keep holding, and stops when you let go.",
            g.label()
        ),
        Some(g) => format!(
            "{} to start recording. {} again to stop.",
            g.label(),
            g.label()
        ),
        None => {
            let press = if has_gestures { "Press once" } else { "Press" };
            format!(
                "{press} to start recording. {press} again to stop. To record only while held, add a Hold press."
            )
        }
    }
}

/// The form of an action for a press that isn't being held.
fn momentary(action: &Action) -> Action {
    match action {
        Action::Sound(s) if s.mode == mixercraft_core::action::SoundMode::WhileHeld => {
            Action::Sound(SoundSettings {
                mode: mixercraft_core::action::SoundMode::Play,
                ..s.clone()
            })
        }
        other => other.clone(),
    }
}

/// A page that scrolls sideways when the window is narrower than `min_width`, instead of being cut off.
fn side_scroll(ui: &mut egui::Ui, id: &str, min_width: f32, add: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width().max(min_width);
    egui::ScrollArea::horizontal()
        .id_salt(("side_scroll", id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(width);
            add(ui);
        });
}

/// Small grey explanatory text, the same everywhere in Settings.
fn note(ui: &mut egui::Ui, pal: &Palette, text: &str) {
    ui.label(RichText::new(text).small().color(pal.muted));
}

/// A titled panel for a group of settings.
fn card(ui: &mut egui::Ui, pal: &Palette, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(pal.raised)
        .stroke(Stroke::new(1.0, pal.divider))
        .corner_radius(10.0)
        .inner_margin(14.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong().size(15.0));
            ui.add_space(4.0);
            add(ui);
        });
    ui.add_space(10.0);
}

/// A drop-down for choosing a MIDI port, or leaving it automatic.
fn port_combo(
    ui: &mut egui::Ui,
    id: &str,
    ports: &[String],
    current: &str,
    wanted: Option<&str>,
    mut set: impl FnMut(String),
) {
    let auto = format!("Auto ({})", wanted.unwrap_or("any"));
    let shown = if current.is_empty() {
        auto.clone()
    } else {
        current.to_string()
    };
    egui::ComboBox::from_id_salt(id)
        .icon(crate::widgets::chevron)
        .width(220.0)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if ui.selectable_label(current.is_empty(), &auto).clicked() {
                set(String::new());
            }
            for p in ports {
                if ui.selectable_label(p == current, p).clicked() {
                    set(p.clone());
                }
            }
        });
}

/// A duration as "2h 5m" or similar.
fn fmt_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}h {}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{}m {}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

/// Copy a folder and everything in it.
fn copy_dir_all(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dst = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir_all(&e.path(), &dst)?;
        } else {
            std::fs::copy(e.path(), dst)?;
        }
    }
    Ok(())
}

/// Open a file in whatever Windows opens it with.
fn open_file(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

/// Open the folder a file is in, with the file picked out.
fn show_in_folder(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer wants the quotes round the path only, not round the whole option.
        let _ = std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

/// Open a folder in Explorer.
fn open_folder(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

#[cfg(test)]
mod smoke;
