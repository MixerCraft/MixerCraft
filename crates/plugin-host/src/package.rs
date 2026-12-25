//! Plugin packages.
//!
//! * `.midiMixerPlugin` (MIDI Mixer): `midi-mixer-cli` runs `npm pack` and renames the `.tgz`, so it is
//!   a gzipped tar with everything under `package/`.
//! * `.mc` (MixerCraft): a ZIP with `plugin.json` at its root (a single wrapping folder is accepted too).
//!
//! Either extension may hold either container; the contents decide, not the name.

use crate::discover::{DiscoverError, InstalledPlugin};
use flate2::read::GzDecoder;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// A package may not unpack to more than this (guards against zip bombs).
const MAX_UNPACKED: u64 = 600 * 1024 * 1024;
/// Most files a package may hold.
const MAX_FILES: usize = 40_000;

/// Why a package could not be installed.
#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("Couldn't read the package (details: {0})")]
    Io(#[from] std::io::Error),
    #[error("The package has no `plugin.json`, so it is not a MIDI Mixer or MixerCraft plugin")]
    NoManifest,
    #[error(transparent)]
    Invalid(#[from] DiscoverError),
    #[error("The plugin's id can't be used as a folder name (details: {0})")]
    BadId(String),
    #[error("The package is damaged, or isn't a plugin (details: {0})")]
    Format(String),
    #[error("The package is far larger than a plugin should be")]
    TooBig,
    #[error("This plugin needs MixerCraft {0} or newer")]
    TooOld(String),
}

/// Install a plugin package into the Plugins folder.
pub fn install_package(
    package: &Path,
    plugins_dir: &Path,
) -> Result<InstalledPlugin, InstallError> {
    install_package_for(package, plugins_dir, None)
}

/// Like [`install_package`], and refuses plugins that need a newer MixerCraft than `app_version`.
pub fn install_package_for(
    package: &Path,
    plugins_dir: &Path,
    app_version: Option<&str>,
) -> Result<InstalledPlugin, InstallError> {
    std::fs::create_dir_all(plugins_dir)?;
    // Unpack beside the destination so the final move is a same-volume rename.
    let staging = tempdir_in(plugins_dir)?;
    let result = unpack_and_install(package, plugins_dir, &staging, app_version);
    let _ = std::fs::remove_dir_all(&staging);
    result
}

/// Unpack into a staging folder, check it, then move it into place.
fn unpack_and_install(
    package: &Path,
    plugins_dir: &Path,
    staging: &Path,
    app_version: Option<&str>,
) -> Result<InstalledPlugin, InstallError> {
    let mut magic = [0u8; 4];
    let n = std::fs::File::open(package)?.read(&mut magic)?;
    if n >= 4 && magic == *b"PK\x03\x04" {
        unzip(package, staging)?;
    } else if n >= 2 && magic[..2] == [0x1f, 0x8b] {
        // `Archive::unpack` refuses entries that would escape the target (`..`, absolute paths).
        tar::Archive::new(GzDecoder::new(std::fs::File::open(package)?))
            .unpack(staging)
            .map_err(|e| InstallError::Format(e.to_string()))?;
    } else {
        return Err(InstallError::Format("unrecognised file type".into()));
    }

    let root = find_root(staging).ok_or(InstallError::NoManifest)?;
    let staged = InstalledPlugin::load(&root)?;
    if let Some(v) = app_version
        && !staged.manifest.works_with(v)
    {
        let need = staged
            .manifest
            .mixercraft
            .as_ref()
            .and_then(|m| m.min_version.clone())
            .unwrap_or_default();
        return Err(InstallError::TooOld(need));
    }

    let id = staged.manifest.id.clone();
    if id.starts_with('.')
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(InstallError::BadId(id));
    }
    let dest = plugins_dir.join(&id);
    if dest.exists() {
        std::fs::remove_dir_all(&dest)?; // upgrade in place
    }
    std::fs::rename(&root, &dest)?;
    Ok(InstalledPlugin::load(&dest)?)
}

/// Where `plugin.json` is: the staging folder itself, `package/` (npm pack), or the only folder in it.
fn find_root(staging: &Path) -> Option<PathBuf> {
    if staging.join("plugin.json").is_file() {
        return Some(staging.to_path_buf());
    }
    if staging.join("package/plugin.json").is_file() {
        return Some(staging.join("package"));
    }
    let mut dirs = std::fs::read_dir(staging)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir());
    let only = dirs.next()?;
    (dirs.next().is_none() && only.join("plugin.json").is_file()).then_some(only)
}

/// Extract a package, refusing unsafe paths.
fn unzip(package: &Path, into: &Path) -> Result<(), InstallError> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(package)?)
        .map_err(|e| InstallError::Format(e.to_string()))?;
    if zip.len() > MAX_FILES {
        return Err(InstallError::TooBig);
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut f = zip
            .by_index(i)
            .map_err(|e| InstallError::Format(e.to_string()))?;
        // `enclosed_name` is None for absolute paths and `..` escapes: skip those entries.
        let Some(rel) = f.enclosed_name() else {
            return Err(InstallError::Format(format!(
                "unsafe path in the package: {}",
                f.name()
            )));
        };
        let out = into.join(rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        total = total.saturating_add(f.size());
        if total > MAX_UNPACKED {
            return Err(InstallError::TooBig);
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Copy with a hard cap, in case the header lies about the size.
        let mut limited = (&mut f).take(MAX_UNPACKED + 1);
        let mut file = std::fs::File::create(&out)?;
        let copied = std::io::copy(&mut limited, &mut file)?;
        if copied > MAX_UNPACKED {
            return Err(InstallError::TooBig);
        }
    }
    Ok(())
}

/// Build a `.mc` from a plugin folder (the folder's contents at the root of the zip). Folders that
/// are never part of a plugin (`.git`, `.github`) and earlier packages are left out.
pub fn pack_mc(dir: &Path, out: &Path) -> Result<(), InstallError> {
    if !dir.join("plugin.json").is_file() {
        return Err(InstallError::NoManifest);
    }
    let file = std::fs::File::create(out)?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut stack = vec![dir.to_path_buf()];
    let mut files: Vec<PathBuf> = Vec::new();
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)?.filter_map(Result::ok) {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if !matches!(name.as_str(), ".git" | ".github") {
                    stack.push(p);
                }
            } else if !name.ends_with(".mc") && !name.ends_with(".midiMixerPlugin") {
                files.push(p);
            }
        }
    }
    files.sort();
    for p in files {
        let rel = p
            .strip_prefix(dir)
            .map_err(|e| InstallError::Format(e.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        zip.start_file(rel, opts)
            .map_err(|e| InstallError::Format(e.to_string()))?;
        zip.write_all(&std::fs::read(&p)?)?;
    }
    zip.finish()
        .map_err(|e| InstallError::Format(e.to_string()))?;
    Ok(())
}

/// Create a new staging folder inside `parent`.
fn tempdir_in(parent: &Path) -> std::io::Result<std::path::PathBuf> {
    for n in 0..1000u32 {
        let p = parent.join(format!(".installing-{}-{n}", std::process::id()));
        if std::fs::create_dir(&p).is_ok() {
            return Ok(p);
        }
    }
    Err(std::io::Error::other("Couldn't create a temporary folder"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};

    fn build_package(files: &[(&str, &str)]) -> Vec<u8> {
        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
        for (path, body) in files {
            let mut h = tar::Header::new_gnu();
            h.set_size(body.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            tar.append_data(&mut h, path, body.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    const MANIFEST: &str = r#"{"id":"com.example.hello","name":"Hello","version":"1.2.3","author":"me","main":"lib/index.js"}"#;

    #[test]
    fn installs_an_npm_pack_style_tarball() {
        let tmp = tempfile::tempdir().unwrap();
        let pkg = tmp.path().join("com.example.hello-1.2.3.midiMixerPlugin");
        std::fs::write(
            &pkg,
            build_package(&[
                ("package/plugin.json", MANIFEST),
                ("package/lib/index.js", "// hi"),
            ]),
        )
        .unwrap();
        let plugins = tmp.path().join("plugins");
        let p = install_package(&pkg, &plugins).unwrap();
        assert_eq!(p.dir, plugins.join("com.example.hello"));
        assert!(p.dir.join("lib/index.js").is_file());
        // Reinstall (upgrade) works and leaves no staging folders behind.
        install_package(&pkg, &plugins).unwrap();
        assert_eq!(std::fs::read_dir(&plugins).unwrap().count(), 1);
    }

    #[test]
    fn packs_and_installs_a_mc_file() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        std::fs::create_dir_all(src.join("lib")).unwrap();
        std::fs::create_dir_all(src.join(".git")).unwrap();
        std::fs::write(src.join("plugin.json"), MANIFEST).unwrap();
        std::fs::write(src.join("lib/index.js"), "// hi").unwrap();
        std::fs::write(src.join(".git/config"), "x").unwrap();
        let mc = tmp.path().join("hello.mc");
        pack_mc(&src, &mc).unwrap();
        let plugins = tmp.path().join("plugins");
        let p = install_package(&mc, &plugins).unwrap();
        assert!(p.dir.join("lib/index.js").is_file());
        assert!(
            !p.dir.join(".git").exists(),
            "repository folders are not packed"
        );
        // A wrapping folder is accepted as well.
        let wrapped = tmp.path().join("wrapped.mc");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&wrapped).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("hello/plugin.json", o).unwrap();
        z.write_all(MANIFEST.as_bytes()).unwrap();
        z.finish().unwrap();
        install_package(&wrapped, &tmp.path().join("p2")).unwrap();
    }

    #[test]
    fn a_plugin_that_needs_a_newer_mixercraft_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        let m = MANIFEST.replace("}", r#","mixercraft":{"minVersion":"9.0.0"}}"#);
        std::fs::write(src.join("plugin.json"), m).unwrap();
        let mc = tmp.path().join("new.mc");
        pack_mc(&src, &mc).unwrap();
        let plugins = tmp.path().join("plugins");
        assert!(matches!(
            install_package_for(&mc, &plugins, Some("0.1.0")),
            Err(InstallError::TooOld(v)) if v == "9.0.0"
        ));
        assert!(install_package_for(&mc, &plugins, Some("9.0.0")).is_ok());
    }

    #[test]
    fn zip_entries_cannot_escape_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let evil = tmp.path().join("evil.mc");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&evil).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("../escape.txt", o).unwrap();
        z.write_all(b"x").unwrap();
        z.finish().unwrap();
        let plugins = tmp.path().join("plugins");
        assert!(install_package(&evil, &plugins).is_err());
        assert!(!tmp.path().join("escape.txt").exists());
    }

    #[test]
    fn rejects_files_that_are_not_packages() {
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("x.mc");
        std::fs::write(&f, "hello").unwrap();
        assert!(matches!(
            install_package(&f, &tmp.path().join("p")),
            Err(InstallError::Format(_))
        ));
    }

    #[test]
    fn rejects_packages_without_a_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let pkg = tmp.path().join("x.midiMixerPlugin");
        std::fs::write(&pkg, build_package(&[("package/index.js", "")])).unwrap();
        assert!(matches!(
            install_package(&pkg, &tmp.path().join("p")),
            Err(InstallError::NoManifest)
        ));
    }

    #[test]
    fn rejects_path_like_ids() {
        let tmp = tempfile::tempdir().unwrap();
        let evil = MANIFEST.replace("com.example.hello", "../evil");
        let pkg = tmp.path().join("x.midiMixerPlugin");
        std::fs::write(&pkg, build_package(&[("package/plugin.json", &evil)])).unwrap();
        assert!(matches!(
            install_package(&pkg, &tmp.path().join("p")),
            Err(InstallError::BadId(_))
        ));
    }
}
