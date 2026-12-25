//! Handing out the profiles and plugins that come with MixerCraft.
//!
//! A release keeps them in `Defaults\` beside the program, never in the user's `Profiles\` or
//! `Plugins\` folders, so installing an update cannot touch those. At start-up each default is
//! copied across **once** and noted in `Settings\delivered-defaults.txt`: one the user then deletes
//! stays deleted, while one that is new in a later release still arrives.

use crate::paths::Paths;
use std::collections::BTreeSet;
use std::path::Path;

/// The note of what has been handed out, in the Settings folder.
const RECORD: &str = "delivered-defaults.txt";

/// What MixerCraft 0.5.3 and earlier put straight into the user's folders. An installation from
/// then has no record, and whatever of this it no longer has was deleted by its user.
const BEFORE_RECORDS: [&str; 13] = [
    "profile:Akai LPD8.json",
    "profile:Akai MPK Mini mkII.json",
    "profile:Akai Professional Fire.json",
    "profile:Behringer X-TOUCH MINI.json",
    "profile:Behringer X-Touch Extender.json",
    "profile:Behringer X32 Producer.json",
    "profile:Korg nanoKONTROL Studio.json",
    "profile:Korg nanoKONTROL2.json",
    "profile:Teenage Engineering OP-1.json",
    "profile:Worlde EasyControl.9.json",
    "profile:iCON Platform M+.json",
    "profile:iCON QCON Pro G2.json",
    "plugin:com.mixercraft.discord",
];

/// Copy across whatever in `defaults` this installation has not been given yet. Call before
/// anything writes to the Settings folder. Returns what could not be copied.
pub fn deliver(defaults: &Path, paths: &Paths) -> Vec<String> {
    if !defaults.is_dir() {
        return Vec::new();
    }
    let record_file = paths.settings.join(RECORD);
    let mut record: BTreeSet<String> = match std::fs::read_to_string(&record_file) {
        Ok(text) => text.lines().map(str::to_string).collect(),
        Err(_) if used_before(paths) => BEFORE_RECORDS.iter().map(|s| s.to_string()).collect(),
        Err(_) => BTreeSet::new(),
    };
    let mut problems = Vec::new();

    for (name, from) in entries(&defaults.join("Profiles")) {
        if !from.is_file() || !name.ends_with(".json") {
            continue;
        }
        let key = format!("profile:{name}");
        if record.contains(&key) {
            continue;
        }
        let to = paths.profiles.join(&name);
        // Never overwrite: a file already there is the user's.
        if !to.exists()
            && let Err(e) = std::fs::copy(&from, &to)
        {
            problems.push(format!("{name}: {e}"));
            continue;
        }
        record.insert(key);
    }

    for (id, from) in entries(&defaults.join("Plugins")) {
        if !from.is_dir() {
            continue;
        }
        let key = format!("plugin:{id}");
        let to = paths.plugins.join(&id);
        // A newer copy in this release replaces the installed one; an equal or newer installed
        // one (updated from the store, say) is left alone, and a deleted one stays deleted.
        let wanted = if to.is_dir() {
            version(&from) > version(&to)
        } else {
            !record.contains(&key)
        };
        if wanted {
            match replace_folder(&from, &to) {
                Ok(()) => {
                    record.insert(key);
                }
                Err(e) => problems.push(format!("{id}: {e}")),
            }
        } else {
            record.insert(key);
        }
    }

    let text: String = record.iter().map(|k| format!("{k}\n")).collect();
    let _ = std::fs::create_dir_all(&paths.settings);
    if let Err(e) = std::fs::write(&record_file, text) {
        problems.push(format!("{RECORD}: {e}"));
    }
    problems
}

/// Whether MixerCraft has already run from these folders.
fn used_before(paths: &Paths) -> bool {
    paths.settings.join("config.toml").is_file()
        || entries(&paths.profiles)
            .iter()
            .any(|(n, _)| n.ends_with(".json"))
}

/// The names and paths directly inside `dir`, in a steady order.
fn entries(dir: &Path) -> Vec<(String, std::path::PathBuf)> {
    let mut all: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    all.sort();
    all
}

/// The version in a plugin folder's `plugin.json` (or `package.json`), as numbers.
fn version(plugin: &Path) -> Vec<u64> {
    ["plugin.json", "package.json"]
        .iter()
        .filter_map(|f| std::fs::read(plugin.join(f)).ok())
        .filter_map(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .find_map(|v| v.get("version")?.as_str().map(str::to_string))
        .map(|v| {
            v.split(['-', '+'])
                .next()
                .unwrap_or("")
                .split('.')
                .map(|n| n.parse().unwrap_or(0))
                .collect()
        })
        .unwrap_or_default()
}

/// Put a copy of the folder `from` at `to`, building it beside `to` first so a failure part way
/// leaves what was there.
fn replace_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let staging = to.with_file_name(format!(".new-{name}"));
    let _ = std::fs::remove_dir_all(&staging);
    let done = copy_folder(from, &staging).and_then(|()| {
        if to.exists() {
            std::fs::remove_dir_all(to)?;
        }
        std::fs::rename(&staging, to)
    });
    let _ = std::fs::remove_dir_all(&staging);
    done
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn setup(tag: &str) -> (PathBuf, PathBuf, Paths) {
        let root =
            std::env::temp_dir().join(format!("MixerCraft-defaults-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let defaults = root.join("Defaults");
        write(defaults.join("Profiles/Akai LPD8.json"), "shipped");
        write(
            defaults.join("Plugins/com.mixercraft.discord/plugin.json"),
            r#"{"version":"1.1.0"}"#,
        );
        let paths = Paths::under(root.join("home"));
        paths.ensure();
        (root, defaults, paths)
    }

    #[test]
    fn deleted_defaults_stay_deleted_and_new_ones_arrive() {
        let (root, defaults, paths) = setup("fresh");
        let preset = paths.profiles.join("Akai LPD8.json");
        let plugin = paths.plugins.join("com.mixercraft.discord");
        assert!(deliver(&defaults, &paths).is_empty());
        assert!(preset.is_file() && plugin.is_dir());

        std::fs::remove_file(&preset).unwrap();
        std::fs::remove_dir_all(&plugin).unwrap();
        write(paths.profiles.join("Mine.json"), "mine");
        write(defaults.join("Profiles/Brand New.json"), "new");
        assert!(deliver(&defaults, &paths).is_empty());
        assert!(!preset.exists() && !plugin.exists());
        assert!(paths.profiles.join("Brand New.json").is_file());
        assert_eq!(
            std::fs::read_to_string(paths.profiles.join("Mine.json")).unwrap(),
            "mine"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_older_installation_keeps_what_it_has_deleted() {
        let (root, defaults, paths) = setup("older");
        write(paths.settings.join("config.toml"), "");
        write(defaults.join("Profiles/Brand New.json"), "new");
        assert!(deliver(&defaults, &paths).is_empty());
        assert!(!paths.profiles.join("Akai LPD8.json").exists());
        assert!(!paths.plugins.join("com.mixercraft.discord").exists());
        assert!(paths.profiles.join("Brand New.json").is_file());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn edits_and_newer_plugins_are_never_overwritten() {
        let (root, defaults, paths) = setup("edits");
        let preset = paths.profiles.join("Akai LPD8.json");
        let manifest = paths.plugins.join("com.mixercraft.discord/plugin.json");
        write(preset.clone(), "edited");
        write(manifest.clone(), r#"{"version":"1.2.0"}"#);
        assert!(deliver(&defaults, &paths).is_empty());
        assert_eq!(std::fs::read_to_string(&preset).unwrap(), "edited");
        assert!(
            std::fs::read_to_string(&manifest)
                .unwrap()
                .contains("1.2.0")
        );

        // A release with a newer copy of the plugin does bring it up to date.
        write(manifest.clone(), r#"{"version":"1.0.0"}"#);
        assert!(deliver(&defaults, &paths).is_empty());
        assert!(
            std::fs::read_to_string(&manifest)
                .unwrap()
                .contains("1.1.0")
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
