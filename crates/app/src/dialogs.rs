//! Native open/save dialogs, run on a worker thread so the window keeps drawing while one is open.
//! The caller polls the returned receiver; `None` means the user cancelled.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

/// What a dialog was opened for, so the answer can be routed when it arrives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    ImportProfile,
    ExportProfile,
    InstallPlugin,
    /// Choose the file or program for a "Run file" action on the given button.
    PickRunFile(String),
    /// Choose the sound file for the soundboard editor that is open.
    PickSound,
}

/// A file dialog that is open: what it is for, and where its answer will arrive.
pub type Pending = (Purpose, Receiver<Option<PathBuf>>);

/// Ask the user for a file to open, without freezing the window.
#[cfg(windows)]
pub fn open_file(purpose: Purpose, filter_name: &str, extensions: &[&str]) -> Pending {
    let (tx, rx) = mpsc::channel();
    let (name, exts): (String, Vec<String>) = (
        filter_name.to_string(),
        extensions.iter().map(|e| e.to_string()).collect(),
    );
    std::thread::spawn(move || {
        let mut d = rfd::FileDialog::new();
        if !exts.is_empty() {
            d = d.add_filter(name, &exts);
        }
        let _ = tx.send(d.pick_file());
    });
    (purpose, rx)
}

/// Ask the user where to save a file.
#[cfg(windows)]
pub fn save_file(
    purpose: Purpose,
    default_name: &str,
    filter_name: &str,
    extensions: &[&str],
) -> Pending {
    let (tx, rx) = mpsc::channel();
    let (file, name, exts): (String, String, Vec<String>) = (
        default_name.to_string(),
        filter_name.to_string(),
        extensions.iter().map(|e| e.to_string()).collect(),
    );
    std::thread::spawn(move || {
        let _ = tx.send(
            rfd::FileDialog::new()
                .set_file_name(file)
                .add_filter(name, &exts)
                .save_file(),
        );
    });
    (purpose, rx)
}

/// File dialogs exist only on Windows; elsewhere the answer is "cancelled".
#[cfg(not(windows))]
pub fn open_file(purpose: Purpose, _filter_name: &str, _extensions: &[&str]) -> Pending {
    let (tx, rx) = mpsc::channel();
    let _ = tx.send(None);
    (purpose, rx)
}

/// File dialogs exist only on Windows; elsewhere the answer is "cancelled".
#[cfg(not(windows))]
pub fn save_file(
    purpose: Purpose,
    _default_name: &str,
    _filter_name: &str,
    _extensions: &[&str],
) -> Pending {
    let (tx, rx) = mpsc::channel();
    let _ = tx.send(None);
    (purpose, rx)
}
