//! The log each plugin has: what its Log tab shows and what is written to `Logs\Plugin-<id>.log`.
//!
//! Every plugin gets the same one. Each can be switched off or set to a level of its own, with the
//! same levels as MixerCraft's log. Passwords typed into a plugin's settings are blanked out, so a
//! log can be passed on.

use crate::logger::{self, Level};
use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// How many lines the Log tab keeps.
const MAX_LINES: usize = 500;
/// A log file that reaches this size is moved to `.old` and started again.
const MAX_BYTES: u64 = 1_000_000;

/// What is written at each level, in plain words.
pub fn describe(level: Level) -> &'static str {
    match level {
        Level::Error => "Only things that went wrong.",
        Level::Warn => "Errors, plus things that looked wrong but the plugin carried on.",
        Level::Info => {
            "Warnings, plus starting, stopping, connecting and what the plugin reports. Recommended."
        }
        Level::Debug => {
            "Information, plus button presses, what the plugin offers and the technical details of errors. For tracking down a problem."
        }
        Level::Trace => {
            "Everything that passes between MixerCraft and the plugin, apart from level meters. Large: use it for a short while."
        }
    }
}

/// The level a plugin means by the word it logged with.
pub fn level_of(word: &str) -> Level {
    match word {
        "error" => Level::Error,
        "warn" | "warning" => Level::Warn,
        "debug" | "verbose" => Level::Debug,
        "trace" => Level::Trace,
        _ => Level::Info,
    }
}

/// One line on the Log tab.
pub struct Line {
    pub level: Level,
    pub text: String,
}

/// One plugin's log.
pub struct PluginLog {
    enabled: bool,
    level: Level,
    lines: VecDeque<Line>,
    /// Where it is written; `None` keeps it on screen only.
    path: Option<PathBuf>,
    file: Option<File>,
    size: u64,
    secrets: Vec<String>,
}

impl Default for PluginLog {
    fn default() -> Self {
        Self {
            enabled: true,
            level: Level::Info,
            lines: VecDeque::new(),
            path: None,
            file: None,
            size: 0,
            secrets: Vec::new(),
        }
    }
}

impl PluginLog {
    /// Where the log of the plugin `id` goes in the Logs folder. Characters a file name can't
    /// safely hold are replaced.
    pub fn file_for(logs: &Path, id: &str) -> PathBuf {
        let safe: String = id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || "._-".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        logs.join(format!("Plugin-{safe}.log"))
    }

    /// Apply the user's choices.
    pub fn configure(&mut self, path: PathBuf, enabled: bool, level: Level) {
        if self.path.as_ref() != Some(&path) || !enabled {
            self.file = None;
        }
        self.path = Some(path);
        self.enabled = enabled;
        self.level = level;
    }

    /// The values that must never be written down.
    pub fn set_secrets(&mut self, secrets: impl IntoIterator<Item = String>) {
        // Very short values would blank out ordinary words.
        self.secrets = secrets.into_iter().filter(|s| s.len() >= 4).collect();
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn lines(&self) -> &VecDeque<Line> {
        &self.lines
    }

    /// Whether a message at this level would be kept.
    pub fn wants(&self, level: Level) -> bool {
        self.enabled && level <= self.level
    }

    /// Keep a message, which may be several lines. The "at ..." lines of an error say where in the
    /// code it happened: they are detail, kept only from the Detailed level up.
    pub fn add(&mut self, level: Level, message: &str) {
        for text in message.lines() {
            let trace =
                text.starts_with(char::is_whitespace) && text.trim_start().starts_with("at ");
            if text.trim().is_empty() || !self.wants(if trace { Level::Debug } else { level }) {
                continue;
            }
            let mut text = text.to_string();
            for secret in &self.secrets {
                text = text.replace(secret.as_str(), "********");
            }
            self.write(level, &text);
            if self.lines.len() >= MAX_LINES {
                self.lines.pop_front();
            }
            self.lines.push_back(Line { level, text });
        }
    }

    /// Add one line to the file, opening it first if need be. A log that can't be written is
    /// still shown on screen.
    fn write(&mut self, level: Level, text: &str) {
        let Some(path) = &self.path else { return };
        if self.size >= MAX_BYTES {
            self.file = None;
        }
        if self.file.is_none() {
            if std::fs::metadata(path).is_ok_and(|m| m.len() >= MAX_BYTES) {
                let _ = std::fs::rename(path, path.with_extension("log.old"));
            }
            self.file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .ok();
            self.size = std::fs::metadata(path).map_or(0, |m| m.len());
        }
        if let Some(file) = &mut self.file {
            let line = format!("{} {:<5} {text}\n", logger::utc_now(), level.id());
            if file.write_all(line.as_bytes()).is_ok() {
                self.size += line.len() as u64;
            }
        }
    }

    /// The lines on screen as one piece of text, for copying.
    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(|l| format!("[{}] {}\n", l.level.id(), l.text))
            .collect()
    }

    /// Empty the log, on screen and on disk.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.file = None;
        self.size = 0;
        if let Some(path) = &self.path {
            let _ = std::fs::write(path, "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_log_keeps_what_its_level_asks_for_and_hides_passwords() {
        let dir = std::env::temp_dir().join(format!("mc-plugin-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = PluginLog::file_for(&dir, "../odd id");
        assert_eq!(path, dir.join("Plugin-.._odd_id.log"));

        let error = "Error: no, hunter2\n    at here (a.js:1)\n    at there (b.js:2)";
        let mut log = PluginLog::default();
        log.configure(path.clone(), true, Level::Info);
        log.set_secrets(["hunter2".to_string()]);
        log.add(Level::Error, error);
        log.add(Level::Debug, "a detail");
        assert_eq!(log.text(), "[error] Error: no, ********\n");

        log.configure(path.clone(), true, Level::Debug);
        log.add(Level::Error, error);
        assert_eq!(log.lines().len(), 4);

        log.configure(path.clone(), false, Level::Debug);
        log.add(Level::Error, "while off");
        assert_eq!(log.lines().len(), 4);
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(
            saved.contains("at there") && !saved.contains("hunter2"),
            "{saved}"
        );
        assert!(!saved.contains("while off"), "{saved}");

        log.clear();
        assert!(log.lines().is_empty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        let _ = std::fs::remove_dir_all(dir);
    }
}
