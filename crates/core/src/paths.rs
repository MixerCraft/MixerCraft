//! Where MixerCraft keeps things: **beside the executable**, in capitalised folders, so the whole install
//! is portable and nothing lands in AppData or Temp.
//!
//! ```text
//! MixerCraft.exe
//! Settings\            config.toml, backups, PluginData\<plugin id>\
//! Profiles\            device profiles (.json, MIDI Mixer format; shipped presets live here too)
//! Plugins\             plugins (plugin.json + Node)
//! Themes\              custom theme files
//! Sounds\              soundboard files and Recordings\ made by record buttons
//! Logs\                MixerCraft.log, MixerCraft-MIDI.log (each only if switched on), crash reports
//! Node\                node.exe, used to run plugins
//! ```
//!
//! If the program is in a folder it cannot write to (Program Files), the same layout is created under
//! `%LOCALAPPDATA%\MixerCraft` instead.

use std::path::{Path, PathBuf};

/// Where everything is kept.
#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
    pub settings: PathBuf,
    pub profiles: PathBuf,
    pub plugins: PathBuf,
    pub themes: PathBuf,
    pub sounds: PathBuf,
    pub logs: PathBuf,
    pub node_dir: PathBuf,
}

impl Paths {
    /// The standard layout inside `root`.
    pub fn under(root: PathBuf) -> Self {
        Self {
            settings: root.join("Settings"),
            profiles: root.join("Profiles"),
            plugins: root.join("Plugins"),
            themes: root.join("Themes"),
            sounds: root.join("Sounds"),
            logs: root.join("Logs"),
            node_dir: root.join("Node"),
            root,
        }
    }

    /// The install folder (beside the exe), or a per-user fallback when that is not writable.
    /// `MIXERCRAFT_HOME` overrides both (useful for testing and for keeping several installs).
    pub fn discover() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let root = match std::env::var_os("MIXERCRAFT_HOME").filter(|v| !v.is_empty()) {
            Some(home) => PathBuf::from(home),
            None if writable(&exe_dir) => exe_dir.clone(),
            None => std::env::var_os("LOCALAPPDATA")
                .map_or(exe_dir.clone(), |d| PathBuf::from(d).join("MixerCraft")),
        };
        let p = Self::under(root);
        p.ensure();
        // Ship-with-the-exe content (profiles, plugins, node) lives beside the exe; if we fell back to
        // another root, bring it along once so the app is still usable.
        if p.root != exe_dir {
            for (name, dst) in [
                ("Profiles", &p.profiles),
                ("Plugins", &p.plugins),
                ("Node", &p.node_dir),
            ] {
                copy_missing(&exe_dir.join(name), dst);
            }
        }
        p
    }

    /// Create any missing folders.
    pub fn ensure(&self) {
        for d in [
            &self.settings,
            &self.profiles,
            &self.plugins,
            &self.themes,
            &self.sounds,
            &self.logs,
        ] {
            let _ = std::fs::create_dir_all(d);
        }
    }

    /// Plugin Node binary: the bundled one, else `node` from PATH.
    pub fn node(&self) -> PathBuf {
        let bundled = self
            .node_dir
            .join(if cfg!(windows) { "node.exe" } else { "node" });
        if bundled.is_file() {
            bundled
        } else {
            PathBuf::from("node")
        }
    }

    /// A private folder a plugin can keep its files in.
    pub fn plugin_data(&self, plugin_id: &str) -> PathBuf {
        let safe: String = plugin_id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.settings.join("PluginData").join(safe)
    }
}

/// Whether files can be created in `dir`.
fn writable(dir: &Path) -> bool {
    let probe = dir.join(".MixerCraft-write-test");
    let ok = std::fs::write(&probe, b"x").is_ok();
    let _ = std::fs::remove_file(probe);
    ok
}

/// Copy files that the destination does not have yet.
fn copy_missing(from: &Path, to: &Path) {
    let Ok(entries) = std::fs::read_dir(from) else {
        return;
    };
    let _ = std::fs::create_dir_all(to);
    for e in entries.flatten() {
        let dst = to.join(e.file_name());
        match e.file_type() {
            Ok(t) if t.is_dir() => copy_missing(&e.path(), &dst),
            Ok(_) if !dst.exists() => {
                let _ = std::fs::copy(e.path(), dst);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_uses_the_capitalised_names() {
        let p = Paths::under(PathBuf::from("C:/Apps/MixerCraft"));
        let names: Vec<_> = [
            &p.settings,
            &p.profiles,
            &p.plugins,
            &p.themes,
            &p.logs,
            &p.node_dir,
        ]
        .iter()
        .map(|d| d.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
        assert_eq!(
            names,
            ["Settings", "Profiles", "Plugins", "Themes", "Logs", "Node"]
        );
        assert!(
            p.plugin_data("com.midi-mixer.discord")
                .ends_with("Settings/PluginData/com.midi-mixer.discord")
        );
        assert!(
            p.plugin_data("../evil").ends_with("PluginData/.._evil"),
            "path separators are neutralised"
        );
    }

    #[test]
    fn ensure_creates_the_folders_and_node_falls_back_to_path() {
        let tmp = std::env::temp_dir().join(format!("MixerCraft-paths-{}", std::process::id()));
        let p = Paths::under(tmp.clone());
        p.ensure();
        assert!(
            p.settings.is_dir() && p.profiles.is_dir() && p.plugins.is_dir() && p.logs.is_dir()
        );
        assert_eq!(p.node(), PathBuf::from("node"));
        let _ = std::fs::remove_dir_all(tmp);
    }
}
