//! Puts the folders MixerCraft expects next to the executable, so `cargo run` and a release build both
//! work out of the box: Profiles (device presets), Plugins (the bundled Discord plugin) and Node.
//! Existing files are only replaced when they differ in size, so rebuilds stay fast (node.exe is ~87 MB).

use std::path::{Path, PathBuf};

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            copy_dir(&src, &dst)?;
        } else if std::fs::metadata(&dst).map(|m| m.len()).ok() != Some(entry.metadata()?.len()) {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let assets = manifest.join("../../assets");
    println!("cargo:rerun-if-changed={}", assets.display());
    // OUT_DIR is target/<profile>/build/<crate>-<hash>/out; the executable lives in target/<profile>.
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by cargo"));
    let Some(profile_dir) = out.ancestors().nth(3).map(Path::to_path_buf) else {
        return;
    };
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    for folder in ["Profiles", "Plugins", "Node"] {
        if folder == "Node" && !windows {
            continue;
        }
        let from = assets.join(folder);
        if from.is_dir()
            && let Err(e) = copy_dir(&from, &profile_dir.join(folder))
        {
            println!("cargo:warning=could not copy {folder} next to the executable: {e}");
        }
    }
    embed_exe_resources(&manifest);
}

/// The icon (and name/version) Windows shows for MixerCraft.exe in Explorer, the taskbar and Alt-Tab.
#[cfg(windows)]
fn embed_exe_resources(manifest: &Path) {
    println!("cargo:rerun-if-changed=icon/MixerCraft.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon(&manifest.join("icon/MixerCraft.ico").to_string_lossy());
    res.set("ProductName", "MixerCraft");
    res.set("FileDescription", "MixerCraft");
    res.set("CompanyName", "MixerCraft");
    res.set("InternalName", "MixerCraft");
    res.set("OriginalFilename", "MixerCraft.exe");
    res.set("Comments", "https://github.com/MixerCraft/MixerCraft");
    if let Err(e) = res.compile() {
        println!("cargo:warning=could not embed the program icon: {e}");
    }
}

#[cfg(not(windows))]
fn embed_exe_resources(_manifest: &Path) {}
