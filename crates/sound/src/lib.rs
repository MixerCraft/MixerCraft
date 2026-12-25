//! Soundboard playback and recording.
//!
//! [`SoundEngine`] is a handle to one background thread that owns the sound-card streams. Playing is
//! "send a command": the thread decodes the file (kept for next time), opens the playback device if it
//! isn't already open, and adds a voice to that device's mixer. Devices are closed again after a while
//! with nothing playing, so an idle MixerCraft costs nothing.

#[cfg(windows)]
mod app_capture;
mod decode;
mod device;
mod live;
mod mixer;

pub use decode::{Sound, load};
pub use device::Source;
pub use mixer::Progress;

use device::{Capture, Output, Recorder};
use live::{LiveFeed, Resampler, SharedFeed};
use mixer::Voice;
use mixercraft_core::action::{SoundMode, SoundSettings};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// What the engine tells the app.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Something went wrong that the person should hear about.
    Error(String),
    /// A recording was saved.
    Recorded { path: PathBuf, seconds: f32 },
}

/// The virtual microphone: the chosen mic and the soundboard, played into a virtual cable.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MicRoute {
    /// The cable's playback side by name (such as "CABLE Input"); empty = off.
    pub cable: String,
    /// The microphone to pass through; empty = the system default.
    pub mic: String,
    pub mic_on: bool,
    pub mic_gain: f32,
}

/// Requests to the sound thread.
enum Cmd {
    /// `held_down` is whether the button is still down (so "while held" doesn't start after release).
    Play {
        key: String,
        settings: SoundSettings,
    },
    Stop(String),
    StopAll,
    Record {
        key: String,
        path: PathBuf,
        source: Source,
    },
    StopRecord(String),
    Route(MicRoute),
}

/// Plays soundboard sounds and records, on its own thread.
pub struct SoundEngine {
    tx: Sender<Cmd>,
    events: Receiver<Event>,
    progress: Progress,
}

impl Default for SoundEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SoundEngine {
    /// Start the sound thread.
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let (etx, events) = mpsc::channel();
        let progress: Progress = Arc::new(Mutex::new(HashMap::new()));
        let worker = Worker {
            events: etx,
            progress: progress.clone(),
            cache: HashMap::new(),
            outputs: HashMap::new(),
            recorders: HashMap::new(),
            route: MicRoute::default(),
            mic: None,
        };
        if let Err(e) = std::thread::Builder::new()
            .name("MixerCraft-sound".into())
            .spawn(move || worker.run(rx))
        {
            log::error!("Sound: can't start the sound thread: {e}");
        }
        Self {
            tx,
            events,
            progress,
        }
    }

    /// Plays a sound. `key` names the playing voice (a button), so it can be stopped or restarted.
    pub fn play(&self, key: &str, settings: &SoundSettings) {
        let _ = self.tx.send(Cmd::Play {
            key: key.into(),
            settings: settings.clone(),
        });
    }

    /// Stop the sound started by `key`.
    pub fn stop(&self, key: &str) {
        let _ = self.tx.send(Cmd::Stop(key.into()));
    }

    /// Stop every sound.
    pub fn stop_all(&self) {
        let _ = self.tx.send(Cmd::StopAll);
    }

    /// Start recording `source` into `path`.
    pub fn record(&self, key: &str, path: PathBuf, source: Source) {
        let _ = self.tx.send(Cmd::Record {
            key: key.into(),
            path,
            source,
        });
    }

    /// Sets up (or takes down) the virtual microphone.
    pub fn set_route(&self, route: MicRoute) {
        let _ = self.tx.send(Cmd::Route(route));
    }

    /// Finish a recording.
    pub fn stop_record(&self, key: &str) {
        let _ = self.tx.send(Cmd::StopRecord(key.into()));
    }

    /// How far through the chosen part a playing sound is (0.0 to 1.0), or `None` when it isn't playing.
    pub fn progress(&self, key: &str) -> Option<f32> {
        self.progress.lock().ok()?.get(key).copied()
    }

    /// Whether `key`'s sound is playing.
    pub fn is_playing(&self, key: &str) -> bool {
        self.progress(key).is_some()
    }

    /// Whether anything is playing.
    pub fn any_playing(&self) -> bool {
        self.progress.lock().is_ok_and(|m| !m.is_empty())
    }

    /// Take the errors and results reported since last asked.
    pub fn events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

/// Decoded files kept for next time, up to this many samples in all.
const CACHE_SAMPLES: usize = 16_000_000;
/// A playback device with nothing playing is closed after this long.
const IDLE_CLOSE: Duration = Duration::from_secs(20);

/// The state owned by the sound thread.
struct Worker {
    events: Sender<Event>,
    progress: Progress,
    cache: HashMap<PathBuf, (Option<SystemTime>, Arc<Sound>)>,
    outputs: HashMap<String, (Output, Instant)>,
    recorders: HashMap<String, Recorder>,
    route: MicRoute,
    /// The running microphone pass-through.
    mic: Option<(Capture, SharedFeed)>,
}

impl Worker {
    /// The sound thread's loop.
    fn run(mut self, rx: Receiver<Cmd>) {
        loop {
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(cmd) => self.handle(cmd),
                Err(RecvTimeoutError::Timeout) => self.close_idle(),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        // The app is closing: finish any recording so the file is usable.
        for (_, r) in self.recorders.drain() {
            let _ = r.finish();
        }
    }

    /// Log a problem and report it to the app.
    fn error(&self, text: String) {
        log::warn!("Sound: {text}");
        let _ = self.events.send(Event::Error(text));
    }

    /// Carry out one request.
    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Play { key, settings } => {
                if let Err(e) = self.play(&key, &settings) {
                    self.error(e);
                }
            }
            Cmd::Stop(key) => {
                for (o, _) in self.outputs.values() {
                    if let Ok(mut m) = o.mixer.lock() {
                        m.stop(&key);
                    }
                }
            }
            Cmd::StopAll => {
                for (o, _) in self.outputs.values() {
                    if let Ok(mut m) = o.mixer.lock() {
                        m.stop_all();
                    }
                }
            }
            Cmd::Route(route) => {
                if let Err(e) = self.apply_route(route) {
                    self.error(format!("Virtual microphone: {e}"));
                }
            }
            Cmd::Record { key, path, source } => {
                if self.recorders.contains_key(&key) {
                    return;
                }
                match Recorder::start(&source, path) {
                    Ok(r) => {
                        self.recorders.insert(key, r);
                    }
                    Err(e) => self.error(e),
                }
            }
            Cmd::StopRecord(key) => {
                if let Some(r) = self.recorders.remove(&key) {
                    match r.finish() {
                        Ok((path, seconds)) => {
                            let _ = self.events.send(Event::Recorded { path, seconds });
                        }
                        Err(e) => self.error(e),
                    }
                }
            }
        }
    }

    /// Decode a sound, reusing the copy in memory if the file is unchanged.
    fn load(&mut self, path: &str) -> Result<Arc<Sound>, String> {
        let p = PathBuf::from(path);
        let modified = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        if let Some((m, s)) = self.cache.get(&p)
            && *m == modified
        {
            return Ok(s.clone());
        }
        let sound = Arc::new(load(&p).map_err(|e| {
            // Name the file on screen; give its whole path in the technical part.
            let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
            let (words, detail) = e.split_once(" (details: ").unwrap_or((&e, ")"));
            let gap = if detail == ")" { "" } else { ": " };
            format!("{name}: {words} (details: {}{gap}{detail}", p.display())
        })?);
        let total: usize = self.cache.values().map(|(_, s)| s.data.len()).sum();
        if total + sound.data.len() > CACHE_SAMPLES {
            self.cache.clear();
        }
        self.cache.insert(p, (modified, sound.clone()));
        Ok(sound)
    }

    /// Play a sound on each of its outputs.
    fn play(&mut self, key: &str, s: &SoundSettings) -> Result<(), String> {
        if s.path.trim().is_empty() {
            return Err("No sound file is chosen for this button yet".into());
        }
        // Press again to stop: if it is already playing, that is all this press does.
        if s.mode == SoundMode::PlayStop
            && self
                .outputs
                .values()
                .any(|(o, _)| o.mixer.lock().is_ok_and(|m| m.is_playing(key)))
        {
            for (o, _) in self.outputs.values() {
                if let Ok(mut m) = o.mixer.lock() {
                    m.stop(key);
                }
            }
            return Ok(());
        }
        let sound = self.load(&s.path)?;
        let mut targets: Vec<(String, bool)> =
            s.targets().into_iter().map(|d| (d, false)).collect();
        if s.to_mic && !self.route.cable.is_empty() {
            targets.retain(|t| t.0 != self.route.cable);
            targets.push((self.route.cable.clone(), true));
        }
        targets.dedup();
        if targets.is_empty() {
            return Err("This sound has nowhere to play: tick an output in its settings".into());
        }
        // One missing device shouldn't silence the others.
        let mut problem = None;
        for (name, strict) in &targets {
            if !self.outputs.contains_key(name) {
                match device::open_output(name, *strict, self.progress.clone()) {
                    Ok(out) => {
                        self.outputs.insert(name.clone(), (out, Instant::now()));
                    }
                    Err(e) => problem = Some(e),
                }
            }
        }
        // Restarting: the same button's earlier voice goes first, on whichever device it was on.
        for (o, _) in self.outputs.values() {
            if let Ok(mut m) = o.mixer.lock() {
                m.stop(key);
            }
        }
        for (name, _) in &targets {
            if let Some((out, used)) = self.outputs.get_mut(name) {
                *used = Instant::now();
                let voice = Voice::new(key, sound.clone(), s, out.rate);
                if let Ok(mut m) = out.mixer.lock() {
                    m.add(voice);
                }
            }
        }
        problem.map_or(Ok(()), Err)
    }

    /// Opens the cable and starts passing the microphone into it (or stops).
    fn apply_route(&mut self, route: MicRoute) -> Result<(), String> {
        self.mic = None;
        for (o, _) in self.outputs.values() {
            if let Ok(mut m) = o.mixer.lock() {
                m.live = None;
            }
        }
        self.route = route;
        let r = self.route.clone();
        if r.cable.is_empty() || !r.mic_on {
            return Ok(());
        }
        if !self.outputs.contains_key(&r.cable) {
            let out = device::open_output(&r.cable, true, self.progress.clone())?;
            self.outputs.insert(r.cable.clone(), (out, Instant::now()));
        }
        let Some((out, _)) = self.outputs.get(&r.cable) else {
            return Ok(());
        };
        let feed: SharedFeed = Arc::new(Mutex::new(LiveFeed::new(out.rate, r.mic_gain)));
        let format = Arc::new(Mutex::new(None::<(Resampler, u16)>));
        let (to, shared) = (Arc::clone(&feed), Arc::clone(&format));
        let capture = device::start_capture(
            &Source::Mic(r.mic.clone()),
            Box::new(move |data: &[f32]| {
                if let Ok(mut fmt) = shared.lock()
                    && let Some((resampler, channels)) = fmt.as_mut()
                    && let Ok(mut f) = to.lock()
                {
                    f.push(resampler, data, *channels);
                }
            }),
        )?;
        if let Ok(mut fmt) = format.lock() {
            *fmt = Some((Resampler::new(capture.rate, out.rate), capture.channels));
        }
        if let Ok(mut m) = out.mixer.lock() {
            m.live = Some(Arc::clone(&feed));
        }
        self.mic = Some((capture, feed));
        Ok(())
    }

    /// Close devices that have been quiet for a while.
    fn close_idle(&mut self) {
        self.outputs.retain(|_, (o, used)| {
            let busy = o
                .mixer
                .lock()
                .is_ok_and(|m| !m.is_empty() || m.live.is_some());
            if busy {
                *used = Instant::now();
            }
            busy || used.elapsed() < IDLE_CLOSE
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without a sound card nothing is heard, but the commands still run through the whole engine.
    #[test]
    fn play_stop_and_restart_through_the_engine() {
        let dir = std::env::temp_dir().join("MixerCraft-sound-test-engine");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("tone.wav");
        decode::write_test_wav(&file, 8_000, 1, 30.0);
        let engine = SoundEngine::new();
        let mut s = SoundSettings {
            path: file.to_string_lossy().into_owned(),
            mode: SoundMode::PlayStop,
            ..Default::default()
        };
        let wait = |want: bool| {
            for _ in 0..300 {
                std::thread::sleep(Duration::from_millis(10));
                if engine.is_playing("btn") == want {
                    return true;
                }
            }
            false
        };
        engine.play("btn", &s);
        assert!(wait(true), "it starts");
        assert!(engine.progress("btn").is_some());
        // Play / stop: the same button again stops it.
        engine.play("btn", &s);
        assert!(wait(false), "pressing again stops it");
        // Plain play: pressing again restarts, so it is still playing.
        s.mode = SoundMode::Play;
        engine.play("btn", &s);
        assert!(wait(true));
        engine.play("btn", &s);
        std::thread::sleep(Duration::from_millis(100));
        assert!(engine.is_playing("btn"));
        engine.stop("btn");
        assert!(wait(false));
        engine.play("btn", &s);
        assert!(wait(true));
        engine.stop_all();
        assert!(wait(false));
        engine.play(
            "missing",
            &SoundSettings {
                path: dir.join("missing.wav").to_string_lossy().into_owned(),
                ..Default::default()
            },
        );
        std::thread::sleep(Duration::from_millis(300));
        let events = engine.events();
        assert!(matches!(events.as_slice(), [Event::Error(_)]), "{events:?}");

        // Record from a source, then record over the same file.
        let take = dir.join("take.wav");
        for length in [500, 200] {
            engine.record("rec", take.clone(), Source::App("discord.exe".into()));
            std::thread::sleep(Duration::from_millis(length));
            engine.stop_record("rec");
            std::thread::sleep(Duration::from_millis(200));
            let events = engine.events();
            let [Event::Recorded { seconds, .. }] = events.as_slice() else {
                panic!("{events:?}");
            };
            let saved = load(&take).unwrap().seconds();
            assert!(
                (saved - seconds).abs() < 0.02 && saved > 0.05,
                "{saved} {seconds}"
            );
        }
        assert!(
            load(&take).unwrap().seconds() < 0.45,
            "the second take replaced the first"
        );

        // The virtual microphone, with a sound going to it and to two outputs at once.
        engine.set_route(MicRoute {
            cable: "CABLE Input".into(),
            mic_on: true,
            mic_gain: 1.0,
            ..Default::default()
        });
        s.outputs = Some(vec![String::new(), "Headset".into()]);
        engine.play("btn", &s);
        assert!(wait(true));
        engine.stop("btn");
        assert!(wait(false));
        assert!(engine.events().is_empty());
    }
}
