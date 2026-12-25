//! Profiles on disk: one MIDI Mixer-format `.json` file per profile in the `Profiles` folder (the shipped
//! presets and the user's own side by side; the `preset` flag marks those that came with MixerCraft or its
//! store, and all of them can be edited).

use crate::{Profile, mmprofile};
use std::path::{Path, PathBuf};

/// A file name for a profile: the profile's name without characters Windows forbids.
pub fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| {
            !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control()
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_string();
    if cleaned.is_empty() {
        "Profile".into()
    } else {
        cleaned
    }
}

/// The Profiles folder.
pub struct ProfileStore {
    dir: PathBuf,
}

impl ProfileStore {
    /// Use the folder `dir`, creating it if needed.
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        Self { dir }
    }

    /// The folder's path.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The file a profile of this name is saved in.
    fn path_for(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.json", safe_file_name(name)))
    }

    /// Every profile in the folder, sorted by name, plus a note for each file that could not be read.
    pub fn load_all(&self) -> (Vec<Profile>, Vec<String>) {
        let mut problems = Vec::new();
        let mut out: Vec<Profile> = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return (out, problems);
        };
        for e in entries.flatten() {
            let path = e.path();
            if !path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| mmprofile::import(&t).map_err(|e| e.to_string()))
            {
                Ok(i) => out.push(i.profile),
                Err(e) => problems.push(format!("{name} (details: {e})")),
            }
        }
        out.sort_by_key(|p| p.name.to_lowercase());
        (out, problems)
    }

    /// Whether a profile with this name already has a file.
    pub fn exists(&self, name: &str) -> bool {
        self.path_for(name).exists()
    }

    /// `base`, or `base 2`, `base 3`... if the name is taken.
    pub fn unique_name(&self, base: &str) -> String {
        let mut name = base.to_string();
        let mut n = 1;
        while self.exists(&name) {
            n += 1;
            name = format!("{base} {n}");
        }
        name
    }

    /// Write a profile safely: to a temporary file first, then into place.
    pub fn save(&self, p: &Profile) -> Result<(), String> {
        let tmp = self.dir.join(format!(".{}.tmp", safe_file_name(&p.name)));
        std::fs::write(&tmp, mmprofile::export(p)).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, self.path_for(&p.name)).map_err(|e| e.to_string())
    }

    /// Remove a profile's file.
    pub fn delete(&self, name: &str) -> Result<(), String> {
        std::fs::remove_file(self.path_for(name)).map_err(|e| e.to_string())
    }

    /// Read a MIDI Mixer profile file into a new profile saved in the folder.
    /// Returns the profile and how many things could not be imported.
    pub fn import_file(&self, path: &Path) -> Result<(Profile, usize), String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("Couldn't read the file (details: {e})"))?;
        let i = mmprofile::import(&text).map_err(|e| e.to_string())?;
        let mut p = i.profile;
        p.preset = false; // an imported profile is your own, whatever the file says
        if self.exists(&p.name) {
            p.name = self.unique_name(&format!("{} (imported)", p.name));
        }
        p.id = Profile::id_from_name(&p.name);
        self.save(&p)?;
        Ok((p, i.warnings.len()))
    }

    /// Install a profile from its file text (as downloaded from the store). With `replace` an existing
    /// profile of the same name is overwritten; otherwise a new name is chosen so nothing is lost.
    /// Returns the profile and how many things could not be imported.
    pub fn install_text(&self, text: &str, replace: bool) -> Result<(Profile, usize), String> {
        let i = mmprofile::import(text).map_err(|e| e.to_string())?;
        let mut p = i.profile;
        p.preset = true;
        if self.exists(&p.name) && !replace {
            p.name = self.unique_name(&format!("{} (downloaded)", p.name));
        }
        p.id = Profile::id_from_name(&p.name);
        self.save(&p)?;
        Ok((p, i.warnings.len()))
    }

    /// Write a profile to any path in MIDI Mixer's format.
    pub fn export_file(p: &Profile, path: &Path) -> Result<(), String> {
        std::fs::write(path, mmprofile::export(p)).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn blank() -> Profile {
        let mut p = Profile::default();
        p.id = Profile::id_from_name(&p.name);
        p
    }

    fn temp(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("MixerCraft-profiles-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn file_names_drop_forbidden_characters() {
        assert_eq!(safe_file_name("Akai: LPD8 <v2>?"), "Akai LPD8 v2");
        assert_eq!(safe_file_name("CJ's Profile"), "CJ's Profile");
        assert_eq!(safe_file_name("  ...  "), "Profile");
    }

    #[test]
    fn save_load_delete_roundtrip_and_unique_names() {
        let dir = temp("a");
        let store = ProfileStore::new(dir.clone());
        let mut p = blank();
        p.name = "My Mixer".into();
        p.id = Profile::id_from_name(&p.name);
        store.save(&p).unwrap();
        let (all, problems) = store.load_all();
        assert!(problems.is_empty());
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "My Mixer");
        assert_eq!(store.unique_name("My Mixer"), "My Mixer 2");
        store.delete("My Mixer").unwrap();
        assert!(store.load_all().0.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unreadable_files_are_reported_not_fatal() {
        let dir = temp("b");
        let store = ProfileStore::new(dir.clone());
        std::fs::write(dir.join("broken.json"), "{ nope").unwrap();
        std::fs::write(dir.join("notes.txt"), "ignored").unwrap();
        let (all, problems) = store.load_all();
        assert!(all.is_empty());
        assert_eq!(problems.len(), 1);
        assert!(problems[0].starts_with("broken.json"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn importing_a_midi_mixer_file_makes_an_editable_copy_and_never_overwrites() {
        let dir = temp("c");
        let store = ProfileStore::new(dir.clone());
        let src = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/Profiles/Akai LPD8.json"
        );
        let (first, warnings) = store.import_file(Path::new(src)).unwrap();
        assert_eq!(
            (first.name.as_str(), first.preset, warnings),
            ("Akai LPD8", false, 0)
        );
        let (second, _) = store.import_file(Path::new(src)).unwrap();
        assert_eq!(second.name, "Akai LPD8 (imported)");
        assert_eq!(store.load_all().0.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn installing_from_text_never_clobbers_unless_asked() {
        let dir = temp("install");
        let st = ProfileStore::new(dir.clone());
        let mut p = blank();
        p.name = "Some Device".into();
        p.id = Profile::id_from_name(&p.name);
        let text = mmprofile::export(&p);
        let (first, _) = st.install_text(&text, false).unwrap();
        assert_eq!(first.name, "Some Device");
        let (second, _) = st.install_text(&text, false).unwrap();
        assert_eq!(second.name, "Some Device (downloaded)");
        let (third, _) = st.install_text(&text, true).unwrap();
        assert_eq!(third.name, "Some Device");
        assert_eq!(st.load_all().0.len(), 2);
        assert!(st.install_text("not json", false).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn export_writes_midi_mixer_json_that_imports_back() {
        let dir = temp("d");
        std::fs::create_dir_all(&dir).unwrap();
        let src = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/Profiles/Behringer X32 Producer.json"
        ))
        .unwrap();
        let p = mmprofile::import(&src).unwrap().profile;
        let out = dir.join("x32.json");
        ProfileStore::export_file(&p, &out).unwrap();
        let back = mmprofile::import(&std::fs::read_to_string(out).unwrap())
            .unwrap()
            .profile;
        assert_eq!(back, p);
        let _ = std::fs::remove_dir_all(dir);
    }
}
