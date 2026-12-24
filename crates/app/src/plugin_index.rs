//! The plugin store's catalogue: the `index.json` that the MixerCraft-Plugins repository publishes
//! (format `mixercraft-plugin-index`, version 1), and the checks applied to what it says.
//!
//! Plugins run code on the user's computer, so everything from the network is treated as untrusted:
//! paths must stay inside `plugins/`, downloads must match the SHA-256 the index promised, and the
//! package's own `plugin.json` is checked again at install time.

use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The expected `format` field of the plugin index.
pub const INDEX_FORMAT: &str = "mixercraft-plugin-index";
/// Where the published site lives (GitHub Pages).
pub const SITE_BASE: &str = "https://mixercraft.github.io/MixerCraft-Plugins/";
/// The same files from the `gh-pages` branch, used if the site itself isn't reachable.
pub const BRANCH_BASE: &str =
    "https://raw.githubusercontent.com/MixerCraft/MixerCraft-Plugins/gh-pages/";
/// A plugin carries its own `node_modules`, so packages are bigger than profiles.
pub const MAX_PLUGIN_BYTES: usize = 120 * 1024 * 1024;
/// Largest index accepted.
pub const MAX_INDEX_BYTES: usize = 4 * 1024 * 1024;

/// One plugin as the store lists it.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct PluginInfo {
    /// The plugin's id (`com.mixercraft.discord`); what is installed is matched on this.
    pub id: String,
    pub name: String,
    pub author: String,
    pub description: String,
    pub version: String,
    pub tags: Vec<String>,
    pub homepage: Option<String>,
    /// Package path relative to the site: `plugins/<file>.mc` or `.midiMixerPlugin`.
    pub file: String,
    pub size: u64,
    pub sha256: String,
    /// Oldest MixerCraft that runs it.
    #[serde(rename = "minVersion")]
    pub min_version: Option<String>,
    /// Whether it publishes screens (sub-menus).
    pub screens: bool,
    /// `mc` or `midiMixerPlugin`.
    pub format: String,
}

/// The list of plugins the store offers.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginCatalog {
    pub base: String,
    pub plugins: Vec<PluginInfo>,
    pub cached: bool,
}

/// The index file as published.
#[derive(Deserialize)]
struct Index {
    #[serde(default)]
    format: String,
    #[serde(default)]
    version: u32,
    #[serde(default)]
    plugins: Vec<PluginInfo>,
}

/// A path from the index is only used if it stays in `plugins/` and names a plugin package.
pub fn safe_package_path(path: &str) -> bool {
    path.starts_with("plugins/")
        && (path.ends_with(".mc") || path.ends_with(".midiMixerPlugin"))
        && !path.contains("..")
        && !path.contains('\\')
        && !path.contains(':')
        && !path.chars().any(char::is_control)
}

/// Read the store's index file.
pub fn parse_index(bytes: &[u8]) -> Result<Vec<PluginInfo>, String> {
    let index: Index = serde_json::from_slice(bytes)
        .map_err(|e| format!("the plugin store's index is not valid: {e}"))?;
    if index.format != INDEX_FORMAT {
        return Err("that is not a MixerCraft plugin index".into());
    }
    if index.version != 1 {
        return Err(format!(
            "the plugin store uses index version {}, which this MixerCraft doesn't understand; update MixerCraft",
            index.version
        ));
    }
    Ok(index
        .plugins
        .into_iter()
        .filter(|p| {
            !p.name.trim().is_empty()
                && !p.id.trim().is_empty()
                && safe_package_path(&p.file)
                // Without a checksum there would be nothing to check the download against.
                && p.sha256.len() == 64
        })
        .map(|mut p| {
            // Only web links can be opened later.
            if p.homepage
                .as_deref()
                .is_some_and(|h| !(h.starts_with("https://") || h.starts_with("http://")))
            {
                p.homepage = None;
            }
            p
        })
        .collect())
}

/// A download must be a sane size and match the hash the index promised.
pub fn verify(info: &PluginInfo, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_PLUGIN_BYTES {
        return Err("the file is much larger than a plugin should be".into());
    }
    let got: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !got.eq_ignore_ascii_case(&info.sha256) {
        return Err("the download doesn't match the store's checksum (try again later)".into());
    }
    Ok(())
}

/// How an entry relates to what is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    NotInstalled,
    UpToDate,
    UpdateAvailable,
}

/// Compare a store plugin with what is installed.
pub fn standing(info: &PluginInfo, installed_version: Option<&str>) -> Standing {
    use mixercraft_plugin_host::manifest::version_tuple;
    match installed_version {
        None => Standing::NotInstalled,
        Some(v) if version_tuple(&info.version) > version_tuple(v) => Standing::UpdateAvailable,
        Some(_) => Standing::UpToDate,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[test]
    fn a_good_index_parses_and_bad_entries_are_dropped() {
        let good = hash(b"x");
        let json = format!(
            r#"{{"format":"mixercraft-plugin-index","version":1,"plugins":[
            {{"id":"a.b","name":"Good","version":"1.0.0","file":"plugins/Good.mc","sha256":"{good}","minVersion":"0.1.0","screens":true,"homepage":"https://example.com"}},
            {{"id":"a.c","name":"Old","version":"1.0.0","file":"plugins/Old.midiMixerPlugin","sha256":"{good}","homepage":"javascript:alert(1)"}},
            {{"id":"a.d","name":"Escapes","file":"plugins/../../evil.mc","sha256":"{good}"}},
            {{"id":"a.e","name":"Elsewhere","file":"other/x.mc","sha256":"{good}"}},
            {{"id":"a.f","name":"WrongKind","file":"plugins/x.exe","sha256":"{good}"}},
            {{"id":"a.g","name":"NoHash","file":"plugins/NoHash.mc"}},
            {{"id":"","name":"NoId","file":"plugins/NoId.mc","sha256":"{good}"}}
        ]}}"#
        );
        let list = parse_index(json.as_bytes()).unwrap();
        let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Good", "Old"]);
        assert!(list[0].screens);
        assert_eq!(list[0].homepage.as_deref(), Some("https://example.com"));
        assert_eq!(list[1].homepage, None, "only web links survive");
    }

    #[test]
    fn the_wrong_kind_or_version_of_index_is_refused() {
        assert!(parse_index(br#"{"format":"mixercraft-profile-index","version":1}"#).is_err());
        assert!(
            parse_index(br#"{"format":"mixercraft-plugin-index","version":2}"#)
                .unwrap_err()
                .contains("update MixerCraft")
        );
        assert!(parse_index(b"nope").is_err());
    }

    #[test]
    fn downloads_are_checked_against_the_index() {
        let info = PluginInfo {
            sha256: hash(b"plugin bytes"),
            ..PluginInfo::default()
        };
        assert!(verify(&info, b"plugin bytes").is_ok());
        assert!(verify(&info, b"tampered").is_err());
    }

    #[test]
    fn installed_versions_compare_numerically() {
        let info = PluginInfo {
            version: "1.10.0".into(),
            ..PluginInfo::default()
        };
        assert_eq!(standing(&info, None), Standing::NotInstalled);
        assert_eq!(standing(&info, Some("1.9.0")), Standing::UpdateAvailable);
        assert_eq!(standing(&info, Some("1.10.0")), Standing::UpToDate);
        assert_eq!(standing(&info, Some("2.0.0")), Standing::UpToDate);
    }
}
