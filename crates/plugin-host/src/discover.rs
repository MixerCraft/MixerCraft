//! Finding installed plugins.

use crate::manifest::{Manifest, ManifestError};
use std::path::{Path, PathBuf};

/// A plugin folder and its description.
#[derive(Debug, Clone)]
pub struct InstalledPlugin {
    pub dir: PathBuf,
    pub manifest: Manifest,
}

/// Why a plugin folder could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum DiscoverError {
    #[error(
        "Couldn't read the plugin in {} (details: {}: {source})",
        dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy(),
        dir.display()
    )]
    Manifest { dir: PathBuf, source: ManifestError },
    #[error(
        "Couldn't read the plugin in {} (details: {}: {source})",
        dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy(),
        dir.display()
    )]
    Io {
        dir: PathBuf,
        source: std::io::Error,
    },
}

impl InstalledPlugin {
    /// Read the plugin in `dir`.
    pub fn load(dir: &Path) -> Result<Self, DiscoverError> {
        let json = std::fs::read_to_string(dir.join("plugin.json")).map_err(|source| {
            DiscoverError::Io {
                dir: dir.into(),
                source,
            }
        })?;
        let manifest = Manifest::parse(&json).map_err(|source| DiscoverError::Manifest {
            dir: dir.into(),
            source,
        })?;
        Ok(Self {
            dir: dir.into(),
            manifest,
        })
    }

    /// The manifest as `$MM.getManifest()` returns it. MIDI Mixer documents this as the plugin's
    /// `package.json`; we merge `package.json` (if present) under `plugin.json` so both are visible.
    pub fn manifest_for_plugin(&self) -> serde_json::Value {
        let mut merged = std::fs::read_to_string(self.dir.join("package.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .filter(|v| v.is_object())
            .unwrap_or_else(|| serde_json::json!({}));
        if let (Some(base), Ok(serde_json::Value::Object(over))) =
            (merged.as_object_mut(), serde_json::to_value(&self.manifest))
        {
            base.extend(over);
        }
        merged
    }
}

/// Every immediate subfolder of `plugins_dir` that has a `plugin.json`. Folders without one are
/// skipped silently (they may be build output or the like); broken manifests are reported.
pub fn discover(plugins_dir: &Path) -> Vec<Result<InstalledPlugin, DiscoverError>> {
    let Ok(entries) = std::fs::read_dir(plugins_dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.join("plugin.json").is_file())
        .collect();
    dirs.sort();
    dirs.iter().map(|d| InstalledPlugin::load(d)).collect()
}

/// Where MIDI Mixer keeps its plugins (`%APPDATA%\midi-mixer-app\plugins`). MixerCraft can read
/// this folder directly, so already-installed plugins work without reinstalling.
pub fn legacy_plugin_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("midi-mixer-app").join("plugins"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_valid_and_reports_broken() {
        let tmp = tempfile::tempdir().unwrap();
        let ok = tmp.path().join("good");
        let bad = tmp.path().join("bad");
        let none = tmp.path().join("not-a-plugin");
        for d in [&ok, &bad, &none] {
            std::fs::create_dir(d).unwrap();
        }
        std::fs::write(
            ok.join("plugin.json"),
            r#"{"id":"a.b","name":"X","version":"1.0.0","author":"me","main":"i.js"}"#,
        )
        .unwrap();
        std::fs::write(bad.join("plugin.json"), r#"{"id":"a.b"}"#).unwrap();
        let found = discover(tmp.path());
        assert_eq!(found.len(), 2);
        assert_eq!(found.iter().filter(|r| r.is_ok()).count(), 1);
    }

    #[test]
    fn plugin_manifest_merges_package_json() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("plugin.json"),
            r#"{"id":"a.b","name":"X","version":"2.0.0","author":"me","main":"i.js"}"#,
        )
        .unwrap();
        std::fs::write(
            tmp.path().join("package.json"),
            r#"{"name":"pkg","version":"1.0.0","description":"d"}"#,
        )
        .unwrap();
        let v = InstalledPlugin::load(tmp.path())
            .unwrap()
            .manifest_for_plugin();
        assert_eq!(v["description"], "d");
        assert_eq!(v["version"], "2.0.0");
        assert_eq!(v["id"], "a.b");
    }
}
