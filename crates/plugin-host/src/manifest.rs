//! `plugin.json`. Field rules mirror `plugin.schema.json` and `midi-mixer-cli`'s validation.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// A plugin's `plugin.json`, in MIDI Mixer's format.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub id: String,
    pub name: String,
    /// `node` runs in a Node process. `local` (a browser-hosted page) is not supported yet.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub version: String,
    pub author: String,
    pub main: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(
        rename = "remoteIcon",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub remote_icon: Option<String>,
    /// In the order `plugin.json` declares them, which is the order the Settings tab shows.
    #[serde(default)]
    pub settings: IndexMap<String, SettingDef>,
    /// MixerCraft-only extras. MIDI Mixer ignores this block, so a `.mc` plugin stays loadable there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mixercraft: Option<MixerCraftInfo>,
}

/// The `mixercraft` block of `plugin.json`: store information and requirements. Plugin screens
/// need no declaration; a plugin simply calls the `mixercraft-plugin` API.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MixerCraftInfo {
    /// The oldest MixerCraft this plugin works with (semver).
    #[serde(
        rename = "minVersion",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub min_version: Option<String>,
    /// One line for the plugin store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
}

/// How a plugin runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginKind {
    Node,
    /// Browser-hosted (`main` is an HTML page). Needs an embedded webview; not implemented.
    Local,
}

/// One setting a plugin declares.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingDef {
    pub label: String,
    #[serde(default)]
    pub required: bool,
    #[serde(rename = "type")]
    pub kind: SettingKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

/// The type of a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingKind {
    Text,
    Password,
    Status,
    Button,
    Toggle,
    Integer,
    Slider,
}

/// What is wrong with a `plugin.json`.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ManifestError {
    #[error("The plugin's plugin.json file isn't valid (details: {0})")]
    Json(String),
    #[error("`{0}` must be 1-100 characters")]
    Length(&'static str),
    #[error("The plugin's `version` isn't a valid version number (details: {0})")]
    Version(String),
    #[error("setting `{0}`: integer and slider settings need `min` and `max`")]
    MissingRange(String),
    #[error("The plugin's `mixercraft.minVersion` isn't a valid version number (details: {0})")]
    MinVersion(String),
}

impl Manifest {
    /// Read and check a manifest.
    pub fn parse(json: &str) -> Result<Self, ManifestError> {
        let m: Manifest =
            serde_json::from_str(json).map_err(|e| ManifestError::Json(e.to_string()))?;
        m.validate()?;
        Ok(m)
    }

    /// Check the manifest's fields.
    pub fn validate(&self) -> Result<(), ManifestError> {
        for (name, v) in [
            ("id", &self.id),
            ("name", &self.name),
            ("author", &self.author),
            ("main", &self.main),
        ] {
            if v.is_empty() || v.chars().count() > 100 {
                return Err(ManifestError::Length(name));
            }
        }
        if !is_semver(&self.version) {
            return Err(ManifestError::Version(self.version.clone()));
        }
        if let Some(v) = self
            .mixercraft
            .as_ref()
            .and_then(|x| x.min_version.as_deref())
            && !is_semver(v)
        {
            return Err(ManifestError::MinVersion(v.into()));
        }
        for (key, s) in &self.settings {
            if matches!(s.kind, SettingKind::Integer | SettingKind::Slider)
                && (s.min.is_none() || s.max.is_none())
            {
                return Err(ManifestError::MissingRange(key.clone()));
            }
        }
        Ok(())
    }

    /// Whether this MixerCraft version is new enough for the plugin.
    pub fn works_with(&self, app_version: &str) -> bool {
        let Some(min) = self
            .mixercraft
            .as_ref()
            .and_then(|x| x.min_version.as_deref())
        else {
            return true;
        };
        version_tuple(app_version) >= version_tuple(min)
    }

    /// Work out how the plugin runs.
    pub fn plugin_kind(&self) -> PluginKind {
        let html = self.main.ends_with(".html") || self.main.starts_with("http");
        match self.kind.as_deref() {
            Some("local") => PluginKind::Local,
            _ if html => PluginKind::Local,
            _ => PluginKind::Node,
        }
    }

    /// The settings object a plugin gets from `$MM.getSettings()`: every declared key, with the
    /// user's value if set, else the manifest fallback, else an empty value of the right shape.
    pub fn resolve_settings(
        &self,
        user: &BTreeMap<String, Value>,
    ) -> serde_json::Map<String, Value> {
        self.settings
            .iter()
            .map(|(key, def)| {
                let value = user
                    .get(key)
                    .cloned()
                    .or_else(|| def.fallback.clone())
                    .unwrap_or_else(|| match def.kind {
                        SettingKind::Toggle => Value::Bool(false),
                        SettingKind::Integer | SettingKind::Slider => {
                            def.min.map_or(Value::Null, Value::from)
                        }
                        _ => Value::String(String::new()),
                    });
                (key.clone(), value)
            })
            .collect()
    }
}

/// `major.minor.patch` as numbers (pre-release and build parts are ignored).
pub fn version_tuple(v: &str) -> (u64, u64, u64) {
    let core = v.split(['-', '+']).next().unwrap_or("");
    let mut it = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
    )
}

/// Full semver 2.0 check (the same grammar `plugin.schema.json` uses), without a regex crate.
fn is_semver(v: &str) -> bool {
    let (rest, _build) = v.split_once('+').map_or((v, None), |(a, b)| (a, Some(b)));
    let (core, pre) = rest
        .split_once('-')
        .map_or((rest, None), |(a, b)| (a, Some(b)));
    let nums: Vec<&str> = core.split('.').collect();
    let num_ok = |s: &str| {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
    };
    let ident_ok =
        |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    nums.len() == 3
        && nums.iter().all(|n| num_ok(n))
        && pre.is_none_or(|p| {
            p.split('.')
                .all(|i| ident_ok(i) && (!i.bytes().all(|b| b.is_ascii_digit()) || num_ok(i)))
        })
        && _build.is_none_or(|b| b.split('.').all(ident_ok))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verbatim from the midi-mixer/plugin-obs repository.
    const OBS: &str = r#"{
      "$schema": "./node_modules/midi-mixer-plugin/plugin.schema.json",
      "id": "com.midi-mixer.obs", "name": "OBS", "type": "node", "version": "1.0.0",
      "author": "MIDI Mixer", "main": "lib/index.js", "icon": "icon.svg",
      "settings": {
        "address": { "label": "OBS WebSocket Address", "required": false, "type": "text", "fallback": "ws://localhost:4455" },
        "password": { "label": "OBS WebSocket Password", "required": false, "type": "password" },
        "status": { "label": "Status", "type": "status", "fallback": "Disconnected" },
        "reconnect": { "label": "Reconnect", "type": "button" },
        "meterMultiplier": { "label": "Meter Scaling Multiplier", "type": "text", "fallback": "1" }
      }
    }"#;

    #[test]
    fn settings_keep_the_order_the_plugin_declares() {
        let m = Manifest::parse(
            r#"{"id":"a.b","name":"B","version":"1.0.0","author":"me","main":"i.js","settings":{
                "zulu":{"label":"Z","type":"text"},
                "port":{"label":"Port","type":"text"},
                "password":{"label":"Password","type":"password"}}}"#,
        )
        .unwrap();
        let keys: Vec<_> = m.settings.keys().map(String::as_str).collect();
        assert_eq!(keys, ["zulu", "port", "password"]);
    }

    #[test]
    fn parses_the_real_obs_plugin_manifest() {
        let m = Manifest::parse(OBS).unwrap();
        assert_eq!(m.id, "com.midi-mixer.obs");
        assert_eq!(m.plugin_kind(), PluginKind::Node);
        assert_eq!(m.settings.len(), 5);
        assert_eq!(m.settings["reconnect"].kind, SettingKind::Button);
    }

    #[test]
    fn resolves_settings_with_fallbacks() {
        let m = Manifest::parse(OBS).unwrap();
        let mut user = BTreeMap::new();
        user.insert("password".to_string(), Value::from("hunter2"));
        let s = m.resolve_settings(&user);
        assert_eq!(s["address"], "ws://localhost:4455");
        assert_eq!(s["password"], "hunter2");
        assert_eq!(s["status"], "Disconnected");
    }

    #[test]
    fn rejects_bad_manifests() {
        assert!(matches!(
            Manifest::parse(r#"{"id":"","name":"x","version":"1.0.0","author":"a","main":"m.js"}"#),
            Err(ManifestError::Length("id"))
        ));
        assert!(matches!(
            Manifest::parse(r#"{"id":"a","name":"x","version":"1.0","author":"a","main":"m.js"}"#),
            Err(ManifestError::Version(_))
        ));
        let slider = r#"{"id":"a","name":"x","version":"1.0.0","author":"a","main":"m.js","settings":{"s":{"label":"S","type":"slider"}}}"#;
        assert!(matches!(
            Manifest::parse(slider),
            Err(ManifestError::MissingRange(_))
        ));
    }

    #[test]
    fn semver_edge_cases() {
        for ok in [
            "0.0.0",
            "1.2.3",
            "1.0.0-beta.1",
            "1.0.0+build.5",
            "10.20.30-rc-1+x",
        ] {
            assert!(is_semver(ok), "{ok}");
        }
        for bad in ["1", "1.0", "01.0.0", "1.0.0-", "1.0.0-01", "a.b.c", ""] {
            assert!(!is_semver(bad), "{bad}");
        }
    }

    #[test]
    fn the_mixercraft_block_is_optional_and_checked() {
        let base = |extra: &str| {
            format!(
                r#"{{"id":"a","name":"x","version":"1.0.0","author":"a","main":"m.js"{extra}}}"#
            )
        };
        let plain = Manifest::parse(&base("")).unwrap();
        assert!(plain.mixercraft.is_none() && plain.works_with("0.0.1"));
        let m = Manifest::parse(&base(
            r#","mixercraft":{"minVersion":"0.3.0","tags":["voice"],"description":"d"}"#,
        ))
        .unwrap();
        assert!(!m.works_with("0.2.9") && m.works_with("0.3.0") && m.works_with("1.0.0"));
        assert_eq!(m.mixercraft.unwrap().tags, ["voice"]);
        assert!(matches!(
            Manifest::parse(&base(r#","mixercraft":{"minVersion":"x"}"#)),
            Err(ManifestError::MinVersion(_))
        ));
    }

    #[test]
    fn html_main_is_a_local_plugin() {
        let m = Manifest::parse(
            r#"{"id":"a","name":"x","version":"1.0.0","author":"a","main":"dist/index.html"}"#,
        )
        .unwrap();
        assert_eq!(m.plugin_kind(), PluginKind::Local);
    }
}
