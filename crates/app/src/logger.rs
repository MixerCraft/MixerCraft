//! MixerCraft's logs, written to the `Logs` folder beside the program.
//!
//! * `MixerCraft.log`      what the program is doing, at the level chosen in Settings (can be switched off)
//! * `MixerCraft-MIDI.log` every MIDI message in and out (can be switched on; off by default)
//! * `MixerCraft-crash.log` a report when the program crashes (always written; it is only used then)
//!
//! A message below the chosen level costs one atomic load, so leaving the log off (or at a low level)
//! costs nothing. A log that grows past 1 MB is moved to `.old` the next time the program starts.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// How much detail the general log records.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Error = 1,
    Warn,
    Info,
    Debug,
    Trace,
}

impl Level {
    pub const ALL: [Self; 5] = [
        Self::Error,
        Self::Warn,
        Self::Info,
        Self::Debug,
        Self::Trace,
    ];

    /// The name shown in settings.
    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "Errors",
            Self::Warn => "Warnings",
            Self::Info => "Information",
            Self::Debug => "Detailed",
            Self::Trace => "Everything",
        }
    }

    /// What is written at this level, in plain words.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Error => "Only things that went wrong and stopped something from working.",
            Self::Warn => {
                "Errors, plus things that looked wrong but MixerCraft carried on: a MIDI device that wasn't there, a plugin that stopped."
            }
            Self::Info => {
                "Warnings, plus what MixerCraft is doing: starting up, loading a profile, connecting MIDI and audio devices, starting and stopping plugins, installing from the stores. Recommended."
            }
            Self::Debug => {
                "Information, plus the device lists it found, settings that changed and why it made its choices. For tracking down a problem."
            }
            Self::Trace => {
                "Everything, including each button action and volume change as it is sent to Windows. Large: use it for a short while."
            }
        }
    }

    /// The name saved in settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    /// Read a saved level name.
    pub fn from_id(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|l| l.id() == s)
            .unwrap_or(Self::Info)
    }

    /// The tag at the start of each log line.
    fn tag(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN ",
            Self::Info => "INFO ",
            Self::Debug => "DEBUG",
            Self::Trace => "TRACE",
        }
    }
}

/// The log files.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Which {
    General,
    Midi,
    Crash,
}

impl Which {
    /// The file's name in the Logs folder.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::General => "MixerCraft.log",
            Self::Midi => "MixerCraft-MIDI.log",
            Self::Crash => "MixerCraft-crash.log",
        }
    }
}

/// An open log file.
struct Sink {
    out: BufWriter<File>,
}

/// The logger's shared state.
struct State {
    dir: PathBuf,
    start: Instant,
    /// Lines from before the settings were read; kept so the start of the run isn't lost.
    early: VecDeque<(Level, String)>,
    configured: bool,
    general: Option<Sink>,
    midi: Option<Sink>,
}

/// The one logger.
static STATE: OnceLock<Mutex<State>> = OnceLock::new();
/// 0 = general log off, else the highest `Level` written.
static LEVEL: AtomicU8 = AtomicU8::new(Level::Info as u8);
/// Whether the MIDI log is being written.
static MIDI_ON: AtomicBool = AtomicBool::new(false);
/// Set when lines are buffered and not yet on disk.
static DIRTY: AtomicBool = AtomicBool::new(false);

/// Lock the logger, if it has been started.
fn state() -> Option<std::sync::MutexGuard<'static, State>> {
    STATE.get().and_then(|m| m.lock().ok())
}

/// Start the logger, writing into `dir`.
pub fn init(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let _ = STATE.set(Mutex::new(State {
        dir: dir.to_path_buf(),
        start: Instant::now(),
        early: VecDeque::new(),
        configured: false,
        general: None,
        midi: None,
    }));
}

/// Open a log file, starting it with a heading.
fn open(dir: &Path, which: Which, title: &str) -> Option<Sink> {
    let path = dir.join(which.file_name());
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    let f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .ok()?;
    let mut out = BufWriter::new(f);
    let _ = writeln!(
        out,
        "\n=== {title}, MixerCraft {} ({}) ===",
        env!("CARGO_PKG_VERSION"),
        utc_now()
    );
    let _ = out.flush();
    Some(Sink { out })
}

/// Apply the settings. Called once they are read, and again whenever they change.
pub fn configure(enabled: bool, level: Level, midi: bool) {
    LEVEL.store(if enabled { level as u8 } else { 0 }, Ordering::Relaxed);
    MIDI_ON.store(midi, Ordering::Relaxed);
    let Some(mut st) = state() else { return };
    let dir = st.dir.clone();
    if !enabled {
        st.general = None;
    } else if st.general.is_none() {
        st.general = open(&dir, Which::General, "Log started");
    }
    if !midi {
        st.midi = None;
    } else if st.midi.is_none() {
        st.midi = open(&dir, Which::Midi, "MIDI log started");
    }
    if !st.configured {
        st.configured = true;
        let early: Vec<_> = st.early.drain(..).collect();
        if enabled {
            for (l, m) in early.into_iter().filter(|(l, _)| *l as u8 <= level as u8) {
                write_line(&mut st, l, &m);
            }
        }
    }
}

/// Would a message at this level be written? (Lets callers skip building the text.)
pub fn wants(level: Level) -> bool {
    let cur = LEVEL.load(Ordering::Relaxed);
    if cur == 0
        && STATE
            .get()
            .is_some_and(|m| m.lock().is_ok_and(|s| !s.configured))
    {
        return level <= Level::Info; // not configured yet: keep the start of the run
    }
    (level as u8) <= cur
}

/// Whether MIDI messages should be logged.
pub fn midi_on() -> bool {
    MIDI_ON.load(Ordering::Relaxed)
}

/// Time since start, for the front of each line.
fn stamp(st: &State) -> String {
    let t = st.start.elapsed();
    format!("+{:>3}.{:03}s", t.as_secs(), t.subsec_millis())
}

/// Add one line to the general log.
fn write_line(st: &mut State, level: Level, msg: &str) {
    let line = format!("{} {} {msg}", stamp(st), level.tag());
    if let Some(s) = st.general.as_mut() {
        let _ = writeln!(s.out, "{line}");
        // Errors and warnings are rare and matter most if the program dies next.
        if level <= Level::Warn {
            let _ = s.out.flush();
        } else {
            DIRTY.store(true, Ordering::Relaxed);
        }
    }
}

/// Log a message at the given level.
pub fn write(level: Level, msg: &str) {
    let Some(mut st) = state() else { return };
    if !st.configured {
        if st.early.len() < 300 {
            st.early.push_back((level, msg.to_string()));
        }
        return;
    }
    if (level as u8) <= LEVEL.load(Ordering::Relaxed) {
        write_line(&mut st, level, msg);
    }
}

/// One MIDI message (only when the MIDI log is on).
pub fn midi(msg: &str) {
    if !midi_on() {
        return;
    }
    let Some(mut st) = state() else { return };
    let line = format!("{} {msg}", stamp(&st));
    if let Some(s) = st.midi.as_mut() {
        let _ = writeln!(s.out, "{line}");
        DIRTY.store(true, Ordering::Relaxed);
    }
}

/// Push buffered lines to disk (the app calls this once a frame; it is one atomic load when idle).
pub fn flush_if_dirty() {
    if !DIRTY.swap(false, Ordering::Relaxed) {
        return;
    }
    if let Some(mut st) = state() {
        let st = &mut *st;
        for s in [st.general.as_mut(), st.midi.as_mut()]
            .into_iter()
            .flatten()
        {
            let _ = s.out.flush();
        }
    }
}

/// A crash report. Always written, whatever the settings, because it is only ever used after a crash.
pub fn crash(report: &str) {
    let Some(st) = state() else { return };
    let path = st.dir.join(Which::Crash.file_name());
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "\n=== Crash, {} ===\n{report}", utc_now());
    }
    drop(st);
    write(Level::Error, &format!("The program crashed: {report}"));
    flush_if_dirty();
    if let Some(mut st) = state()
        && let Some(s) = st.general.as_mut()
    {
        let _ = s.out.flush();
    }
}

/// Where a log file is.
pub fn path(which: Which) -> Option<PathBuf> {
    state().map(|s| s.dir.join(which.file_name()))
}

/// The end of a log, for showing in Settings: at most `lines` lines from the last 64 KB.
pub fn tail(which: Which, lines: usize) -> String {
    flush_if_dirty();
    let Some(path) = path(which) else {
        return String::new();
    };
    let Ok(mut f) = File::open(path) else {
        return String::new();
    };
    let len = f.metadata().map_or(0, |m| m.len());
    let from = len.saturating_sub(64 * 1024);
    let mut buf = Vec::new();
    if f.seek(SeekFrom::Start(from)).is_err() || f.read_to_end(&mut buf).is_err() {
        return String::new();
    }
    let text = String::from_utf8_lossy(&buf);
    let all: Vec<&str> = text.lines().collect();
    let skip = all.len().saturating_sub(lines);
    all[skip..].join("\n")
}

/// Empty a log (and keep writing to it).
pub fn clear(which: Which) {
    let Some(mut st) = state() else { return };
    let path = st.dir.join(which.file_name());
    match which {
        Which::General => st.general = None,
        Which::Midi => st.midi = None,
        Which::Crash => {}
    }
    let _ = std::fs::write(&path, "");
    let dir = st.dir.clone();
    match which {
        Which::General if LEVEL.load(Ordering::Relaxed) != 0 => {
            st.general = open(&dir, which, "Log cleared and restarted")
        }
        Which::Midi if midi_on() => st.midi = open(&dir, which, "MIDI log cleared and restarted"),
        _ => {}
    }
}

/// The current date and time (UTC) as text.
pub fn utc_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[macro_export]
macro_rules! log_at {
    ($lvl:expr, $($a:tt)*) => {
        if $crate::logger::wants($lvl) {
            $crate::logger::write($lvl, &format!($($a)*));
        }
    };
}
#[macro_export]
macro_rules! log_error { ($($a:tt)*) => { $crate::log_at!($crate::logger::Level::Error, $($a)*) }; }
#[macro_export]
macro_rules! log_warn { ($($a:tt)*) => { $crate::log_at!($crate::logger::Level::Warn, $($a)*) }; }
#[macro_export]
macro_rules! log_info { ($($a:tt)*) => { $crate::log_at!($crate::logger::Level::Info, $($a)*) }; }
#[macro_export]
macro_rules! log_debug { ($($a:tt)*) => { $crate::log_at!($crate::logger::Level::Debug, $($a)*) }; }
#[macro_export]
macro_rules! log_trace { ($($a:tt)*) => { $crate::log_at!($crate::logger::Level::Trace, $($a)*) }; }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_round_trip_and_unknown_means_info() {
        for l in Level::ALL {
            assert_eq!(Level::from_id(l.id()), l);
        }
        assert_eq!(Level::from_id("nonsense"), Level::Info);
    }

    #[test]
    fn dates_are_formatted() {
        let s = utc_now();
        assert!(s.starts_with("20") && s.ends_with("UTC"), "{s}");
    }
}
