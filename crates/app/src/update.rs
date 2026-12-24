//! Checking for, downloading and installing new versions of MixerCraft.
//!
//! Releases come from the project's GitHub releases page. The network and file work is done by
//! ArtCraft's `craft-update` crate:
//!
//! 1. The release list is read and compared with the running version.
//! 2. If the user agrees, the release ZIP is downloaded and checked against its SHA-256.
//! 3. The running `MixerCraft.exe` is renamed out of the way (Windows allows renaming a running
//!    program, but not overwriting it) and the ZIP is unpacked over the program folder. If anything
//!    fails, the previous files are put back.
//! 4. The new program is started and this one closes.
//!
//! Network work runs on a background thread. [`Updater::poll`] collects its results each frame.

use craft_update::http::{Fetched, Http, Stop, Transfer};
use craft_update::{Asset, Release, parse_github_release_list};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// The GitHub repository (`owner/name`) that releases are published to.
pub const REPO: &str = "MixerCraft/MixerCraft";

/// The version of the running program.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// How often a program left running looks again.
const RECHECK: Duration = Duration::from_secs(24 * 60 * 60);

/// Suffix given to the old program file while the new one takes its place.
const OLD_SUFFIX: &str = "exe.old";

/// Where an update check or installation has got to.
pub enum State {
    /// Nothing has been asked for yet.
    Idle,
    /// Asking GitHub for the latest release.
    Checking,
    /// The running version is the newest.
    UpToDate,
    /// A newer release exists.
    Available(Release),
    /// The release is being downloaded.
    Downloading {
        release: Release,
        done: u64,
        total: u64,
    },
    /// Downloaded and verified; the app should now call [`install`].
    Downloaded { release: Release, zip: PathBuf },
    /// The check or the download failed.
    Failed {
        /// The release being downloaded, if the failure happened after the check.
        release: Option<Release>,
        why: String,
    },
}

/// Messages from the background thread.
enum Message {
    Checked(Result<Option<Release>, String>),
    Progress(u64, u64),
    Downloaded(Result<PathBuf, String>),
}

/// Keeps track of update checks and downloads.
pub struct Updater {
    pub state: State,
    /// Whether the "Update available" window should be shown.
    pub show: bool,
    /// Set for a check the user started, so a skipped version is offered again.
    asked: bool,
    last_check: Option<Instant>,
    tx: Sender<Message>,
    rx: Receiver<Message>,
}

impl Updater {
    /// Nothing checked yet.
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            state: State::Idle,
            show: false,
            asked: false,
            last_check: None,
            tx,
            rx,
        }
    }

    /// Whether an automatic check is due (at start, then daily).
    pub fn due(&self) -> bool {
        self.last_check.is_none_or(|t| t.elapsed() >= RECHECK)
    }

    /// Look for a newer release. `asked` is true when the user pressed "Check now".
    pub fn check(&mut self, ctx: &egui::Context, asked: bool) {
        if matches!(self.state, State::Checking | State::Downloading { .. }) {
            return;
        }
        self.asked = asked;
        self.last_check = Some(Instant::now());
        self.state = State::Checking;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Message::Checked(latest_release()));
            ctx.request_repaint();
        });
    }

    /// Download the offered release.
    pub fn download(&mut self, ctx: &egui::Context) {
        let release = match &self.state {
            State::Available(r) => r.clone(),
            State::Failed {
                release: Some(r), ..
            } => r.clone(),
            _ => return,
        };
        let Some(asset) = windows_zip(&release).cloned() else {
            return;
        };
        self.state = State::Downloading {
            release,
            done: 0,
            total: asset.size,
        };
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = fetch(&asset, |done, total| {
                let _ = tx.send(Message::Progress(done, total));
                ctx.request_repaint();
            });
            let _ = tx.send(Message::Downloaded(result));
            ctx.request_repaint();
        });
    }

    /// Take in whatever the background thread has finished. `skipped` is the version the user
    /// asked not to be told about again.
    pub fn poll(&mut self, skipped: &str) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Message::Checked(Ok(Some(release))) => {
                    self.show = self.asked || release.version_label() != skipped;
                    self.state = State::Available(release);
                }
                Message::Checked(Ok(None)) => self.state = State::UpToDate,
                Message::Checked(Err(why)) => {
                    crate::log_warn!("Update check failed: {why}");
                    self.state = State::Failed { release: None, why };
                }
                Message::Progress(d, t) => {
                    if let State::Downloading { done, total, .. } = &mut self.state {
                        (*done, *total) = (d, t);
                    }
                }
                Message::Downloaded(result) => {
                    let State::Downloading { release, .. } =
                        std::mem::replace(&mut self.state, State::Idle)
                    else {
                        continue;
                    };
                    self.state = match result {
                        Ok(zip) => State::Downloaded { release, zip },
                        Err(why) => State::Failed {
                            release: Some(release),
                            why,
                        },
                    };
                }
            }
        }
    }
}

/// A web client that identifies itself as MixerCraft.
fn http() -> Result<Http, String> {
    Http::new(&format!("MixerCraft/{CURRENT}"))
}

/// The newest release, if it is newer than this program and has a Windows download.
fn latest_release() -> Result<Option<Release>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases?per_page=30");
    let text = match http()?.get_api(&url, None)? {
        Fetched::Body { text, .. } => text,
        Fetched::NotFound => return Err("The releases page could not be found.".into()),
        Fetched::RateLimited { .. } => {
            return Err("GitHub's request limit was reached. Try again later.".into());
        }
        Fetched::NotModified => return Ok(None),
    };
    offered(&text, CURRENT)
}

/// Picks the release to offer from GitHub's release list. Pre-releases count while the
/// running version is below 1.0.
fn offered(json: &str, current: &str) -> Result<Option<Release>, String> {
    let running = craft_update::parse_version(current).ok_or("Unreadable program version.")?;
    let latest = parse_github_release_list(json, REPO, running.major == 0)?;
    Ok(latest.filter(|r| {
        r.version
            .as_ref()
            .is_some_and(|v| craft_update::is_newer(v, &running))
            && windows_zip(r).is_some()
    }))
}

/// The release file to install: `MixerCraft-<version>-windows-x64.zip`.
fn windows_zip(release: &Release) -> Option<&Asset> {
    release
        .assets
        .iter()
        .find(|a| a.name.starts_with("MixerCraft-") && a.name.ends_with("-windows-x64.zip"))
}

/// A private working folder for downloads and unpacking.
fn work_dir() -> PathBuf {
    std::env::temp_dir().join("MixerCraft-update")
}

/// Download `asset`, refusing it unless its SHA-256 matches the one GitHub publishes.
fn fetch(asset: &Asset, mut progress: impl FnMut(u64, u64)) -> Result<PathBuf, String> {
    let sha = asset
        .sha256
        .as_deref()
        .ok_or("This release has no checksum, so it was not downloaded.")?;
    let dest = work_dir().join(&asset.name);
    http()?.download(
        &asset.url,
        &dest,
        asset.size,
        sha,
        &Stop::default(),
        &mut |t| {
            let (Transfer::Bytes { done, total } | Transfer::Reconnecting { done, total }) = t;
            progress(done, total);
        },
    )?;
    Ok(dest)
}

/// Unpack `zip` over the folder this program runs from and return the new program's path.
///
/// Plugins must be stopped first, because a running `node.exe` cannot be replaced. The user's
/// own changes are kept: existing profiles are not overwritten, and a bundled plugin that was
/// removed is not put back.
#[cfg(windows)]
pub fn install(zip: &Path) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let folder = exe
        .parent()
        .ok_or("The program folder could not be found.")?;
    install_into(zip, folder, &exe)?;
    Ok(exe)
}

/// Replace the program in `folder` with the contents of `zip`.
#[cfg(windows)]
fn install_into(zip: &Path, folder: &Path, exe: &Path) -> Result<(), String> {
    let kept = read_files(&folder.join("Profiles"));
    let bundled_plugin = folder.join("Plugins").join("com.mixercraft.discord");
    let plugin_removed = folder.join("Plugins").is_dir() && !bundled_plugin.exists();

    let old = exe.with_extension(OLD_SUFFIX);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| {
        format!("MixerCraft's folder can't be changed ({e}). Download the new version instead.")
    })?;

    let name = exe.file_name().ok_or("The program has no file name.")?;
    let result = craft_update::portable::unpack_over(
        zip,
        &work_dir().join("staging"),
        folder,
        name,
        &|_| Ok(()),
    );
    if let Err(why) = result {
        let _ = std::fs::rename(&old, exe);
        return Err(why);
    }

    for (path, bytes) in kept {
        if let Err(e) = std::fs::write(&path, bytes) {
            crate::log_warn!("Could not restore {}: {e}", path.display());
        }
    }
    if plugin_removed {
        let _ = std::fs::remove_dir_all(&bundled_plugin);
    }
    let _ = std::fs::remove_file(zip);
    Ok(())
}

/// Updates are installed on Windows only; other platforms use the download page.
#[cfg(not(windows))]
pub fn install(_zip: &Path) -> Result<PathBuf, String> {
    Err("Installing updates is only supported on Windows.".into())
}

/// The contents of every file directly inside `dir`.
#[cfg(windows)]
fn read_files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read(e.path()).ok().map(|b| (e.path(), b)))
        .collect()
}

/// Delete the previous program file left behind by an update. Called at start.
pub fn clean_up() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let old = exe.with_extension(OLD_SUFFIX);
    if old.exists() {
        // The old program may still be closing, so keep trying for a short while.
        std::thread::spawn(move || {
            for _ in 0..20 {
                if std::fs::remove_file(&old).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use std::io::Write;

    fn release_list(tag: &str, prerelease: bool) -> String {
        let name = format!("MixerCraft-{}-windows-x64.zip", &tag[1..]);
        let url = format!("https://github.com/{REPO}/releases/download/{tag}/{name}");
        let sha = "a".repeat(64);
        format!(
            r#"[{{"tag_name":"{tag}","name":"MixerCraft {tag}","draft":false,"prerelease":{prerelease},
            "published_at":"2027-01-01T00:00:00Z","html_url":"https://github.com/{REPO}/releases/tag/{tag}",
            "body":"Notes","assets":[{{"name":"{name}","size":10,"browser_download_url":"{url}",
            "digest":"sha256:{sha}"}}]}}]"#
        )
    }

    #[test]
    fn only_newer_releases_are_offered() {
        let newer = offered(&release_list("v0.6.0", true), "0.5.0").unwrap();
        assert_eq!(newer.unwrap().version_label(), "0.6.0");
        assert!(
            offered(&release_list("v0.5.0", true), "0.5.0")
                .unwrap()
                .is_none()
        );
        assert!(
            offered(&release_list("v0.4.0", false), "0.5.0")
                .unwrap()
                .is_none()
        );
    }

    #[cfg(windows)]
    #[test]
    fn installing_replaces_the_program_and_keeps_edited_profiles() {
        let root = std::env::temp_dir().join(format!("mc-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("MixerCraft");
        std::fs::create_dir_all(folder.join("Profiles")).unwrap();
        std::fs::create_dir_all(folder.join("Plugins")).unwrap();
        let exe = folder.join("MixerCraft.exe");
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(folder.join("Profiles/a.json"), "mine").unwrap();

        let zip_path = root.join("new.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        for (name, text) in [
            ("MixerCraft/MixerCraft.exe", "new"),
            ("MixerCraft/Profiles/a.json", "shipped"),
            ("MixerCraft/Profiles/b.json", "added"),
            (
                "MixerCraft/Plugins/com.mixercraft.discord/plugin.json",
                "{}",
            ),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();

        install_into(&zip_path, &folder, &exe).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        let read = |p: &str| std::fs::read_to_string(folder.join(p)).unwrap();
        assert_eq!(read("Profiles/a.json"), "mine");
        assert_eq!(read("Profiles/b.json"), "added");
        assert!(!folder.join("Plugins/com.mixercraft.discord").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
