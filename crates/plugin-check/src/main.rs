//! `plugin-check check <plugins dir | package>...`
//! `plugin-check index <plugins dir> --out <site dir>`
//! `plugin-check pack <plugin folder> <out.mc>`
//!
//! `check` installs every `.mc` / `.midiMixerPlugin` package into a scratch folder with the same code
//! MixerCraft uses, so a package that passes here installs there. Exit code 1 if any package has an error.
//!
//! Errors (must fix): cannot be installed (damaged, unsafe paths, bad `plugin.json`), the `main` file is
//! missing, a Node plugin with no `main` script, the same id in two packages, a file name MixerCraft's
//! store would refuse, a package over 100 MB.
//! Warnings (should fix): no PAGE.md information page, no icon, no store description or tags, an id that is
//! not in reverse-domain form.
//!
//! `index` runs `check` and, if it passes, writes `<site>/index.json` (format `mixercraft-plugin-index`,
//! version 1) and copies the packages to `<site>/plugins/`.

use mixercraft_plugin_host::package::{InstallError, install_package_for};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The oldest MixerCraft we say a plugin works with when it doesn't say; checks use the newest we know.
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Largest plugin package accepted.
const MAX_PACKAGE: u64 = 100 * 1024 * 1024;

/// Problems found while checking.
#[derive(Default)]
struct Report {
    errors: Vec<String>,
    warnings: Vec<String>,
}

/// What a good package tells the store.
#[derive(Debug, Clone)]
struct Entry {
    file: String,
    id: String,
    value: Value,
}

/// Whether a path is a plugin package.
fn is_package(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mc") || e.eq_ignore_ascii_case("midiMixerPlugin"))
}

/// Whether a file name is safe to publish.
fn safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'))
}

/// Does any script outside `node_modules` use MixerCraft's screens API?
fn uses_screens(dir: &Path) -> bool {
    /// Look through a plugin folder for things that must not be published.
    fn walk(dir: &Path, depth: usize) -> bool {
        if depth > 6 {
            return false;
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return false;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if name != "node_modules" && walk(&p, depth + 1) {
                    return true;
                }
            } else if matches!(
                p.extension().and_then(|x| x.to_str()),
                Some("js" | "cjs" | "mjs")
            ) && std::fs::metadata(&p).is_ok_and(|m| m.len() < 2_000_000)
                && std::fs::read_to_string(&p).is_ok_and(|s| {
                    s.contains("mixercraft-plugin") || s.contains("MixerCraft.screen")
                })
            {
                return true;
            }
        }
        false
    }
    walk(dir, 0)
}

/// Check one package and describe it for the index.
fn check_package(path: &Path, report: &mut Report) -> Option<Entry> {
    let name = path.file_name()?.to_string_lossy().to_string();
    let mut err = |m: String| report.errors.push(format!("{name}: {m}"));
    if !safe_file_name(&name) {
        err("the file name may only use letters, digits, spaces and . _ -".into());
        return None;
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            err(format!("cannot be read: {e}"));
            return None;
        }
    };
    if bytes.len() as u64 > MAX_PACKAGE {
        err(format!(
            "is {} MB; the limit is 100 MB",
            bytes.len() / 1024 / 1024
        ));
        return None;
    }
    let scratch = std::env::temp_dir().join(format!(
        "plugin-check-{}-{}",
        std::process::id(),
        Sha256::digest(name.as_bytes())[0]
    ));
    let _ = std::fs::remove_dir_all(&scratch);
    let result = install_package_for(path, &scratch, Some(APP_VERSION));
    let plugin = match result {
        Ok(p) => p,
        Err(InstallError::TooOld(v)) => {
            // Needs a newer MixerCraft than this checker: fine for the store, but we can't run it here.
            report.warnings.push(format!(
                "{name}: needs MixerCraft {v}, newer than this checker ({APP_VERSION})"
            ));
            let _ = std::fs::remove_dir_all(&scratch);
            return None;
        }
        Err(e) => {
            report.errors.push(format!("{name}: {e}"));
            let _ = std::fs::remove_dir_all(&scratch);
            return None;
        }
    };
    let m = &plugin.manifest;
    let mut warn = |m: String| report.warnings.push(format!("{name}: {m}"));
    let mut errs = Vec::new();

    if m.plugin_kind() == mixercraft_plugin_host::PluginKind::Node
        && !plugin.dir.join(&m.main).is_file()
    {
        errs.push(format!(
            "`main` is `{}` but that file is not in the package",
            m.main
        ));
    }
    if !plugin.dir.join("PAGE.md").is_file() {
        warn("no PAGE.md; it is the plugin's information page in MixerCraft".into());
    }
    if m.icon
        .as_deref()
        .is_none_or(|i| !plugin.dir.join(i).is_file())
    {
        warn("no icon (set `icon` in plugin.json to a file in the package)".into());
    }
    let info = m.mixercraft.clone().unwrap_or_default();
    if info
        .description
        .as_deref()
        .is_none_or(|d| d.trim().is_empty())
    {
        warn("no `mixercraft.description`; the store shows it under the plugin's name".into());
    }
    if info.tags.is_empty() {
        warn("no `mixercraft.tags`; they make the plugin findable in the store search".into());
    }
    if !m.id.contains('.') {
        warn(format!(
            "id `{}` should be in reverse-domain form, like com.example.thing",
            m.id
        ));
    }
    let screens = uses_screens(&plugin.dir);
    let format = if name.to_lowercase().ends_with(".mc") {
        "mc"
    } else {
        "midiMixerPlugin"
    };
    let value = json!({
        "id": m.id,
        "name": m.name,
        "author": m.author,
        "description": info.description.clone().unwrap_or_default(),
        "version": m.version,
        "tags": info.tags,
        "homepage": info.homepage,
        "file": format!("plugins/{name}"),
        "size": bytes.len(),
        "sha256": hex(&Sha256::digest(&bytes)),
        "minVersion": info.min_version,
        "screens": screens,
        "format": format,
    });
    let id = m.id.clone();
    let _ = std::fs::remove_dir_all(&scratch);
    for e in errs {
        report.errors.push(format!("{name}: {e}"));
    }
    Some(Entry {
        file: name,
        id,
        value,
    })
}

/// Bytes as hexadecimal text.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Gather the packages named on the command line.
fn collect(inputs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for i in inputs {
        if i.is_dir() {
            if let Ok(rd) = std::fs::read_dir(i) {
                out.extend(
                    rd.flatten()
                        .map(|e| e.path())
                        .filter(|p| p.is_file() && is_package(p)),
                );
            }
        } else {
            out.push(i.clone());
        }
    }
    out.sort();
    out
}

/// Check every package, and that no two share an id.
fn run_checks(files: &[PathBuf]) -> (Report, Vec<Entry>) {
    let mut report = Report::default();
    let mut entries: Vec<Entry> = Vec::new();
    for f in files {
        if let Some(e) = check_package(f, &mut report) {
            if let Some(other) = entries.iter().find(|o| o.id == e.id) {
                report.errors.push(format!(
                    "{}: id `{}` is already used by {}",
                    e.file, e.id, other.file
                ));
            } else {
                entries.push(e);
            }
        }
    }
    (report, entries)
}

/// Print the results.
fn print(report: &Report, checked: usize) {
    for w in &report.warnings {
        println!("warning: {w}");
    }
    for e in &report.errors {
        println!("ERROR: {e}");
    }
    println!(
        "{checked} package(s) checked: {} error(s), {} warning(s)",
        report.errors.len(),
        report.warnings.len()
    );
}

/// The index file the in-app store reads.
fn build_index(entries: &[Entry]) -> Value {
    let mut sorted: BTreeMap<String, &Entry> = BTreeMap::new();
    for e in entries {
        sorted.insert(
            e.value["name"].as_str().unwrap_or("").to_lowercase() + &e.id,
            e,
        );
    }
    json!({
        "format": "mixercraft-plugin-index",
        "version": 1,
        "plugins": sorted.values().map(|e| e.value.clone()).collect::<Vec<_>>(),
    })
}

/// Entry point of the `check`, `pack` and index commands.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: plugin-check check <plugins dir | package>...\n       plugin-check index <plugins dir> --out <site dir>\n       plugin-check pack <plugin folder> <out.mc>";
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!("{usage}");
        std::process::exit(2);
    };
    if cmd == "pack" {
        let (Some(dir), Some(out)) = (args.get(1), args.get(2)) else {
            eprintln!("{usage}");
            std::process::exit(2);
        };
        match mixercraft_plugin_host::package::pack_mc(Path::new(dir), Path::new(out)) {
            Ok(()) => println!("wrote {out}"),
            Err(e) => {
                eprintln!("cannot pack {dir}: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let mut out: Option<PathBuf> = None;
    let mut inputs = Vec::new();
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        if a == "--out" {
            out = it.next().map(PathBuf::from);
        } else {
            inputs.push(PathBuf::from(a));
        }
    }
    if inputs.is_empty() {
        eprintln!("{usage}");
        std::process::exit(2);
    }
    let files = collect(&inputs);
    let (report, entries) = run_checks(&files);
    print(&report, files.len());
    if !report.errors.is_empty() {
        std::process::exit(1);
    }
    match (cmd, out) {
        ("check", _) => {}
        ("index", Some(site)) => {
            let plugins = site.join("plugins");
            if let Err(e) = std::fs::create_dir_all(&plugins) {
                eprintln!("cannot create {}: {e}", plugins.display());
                std::process::exit(1);
            }
            for f in &files {
                if let Err(e) = std::fs::copy(f, plugins.join(f.file_name().unwrap())) {
                    eprintln!("cannot copy {}: {e}", f.display());
                    std::process::exit(1);
                }
            }
            let text = serde_json::to_string_pretty(&build_index(&entries)).unwrap();
            if let Err(e) = std::fs::write(site.join("index.json"), text + "\n") {
                eprintln!("cannot write index.json: {e}");
                std::process::exit(1);
            }
            println!(
                "wrote {} with {} plugin(s)",
                site.join("index.json").display(),
                entries.len()
            );
        }
        _ => {
            eprintln!("{usage}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mixercraft_plugin_host::package::pack_mc;

    fn plugin(dir: &Path, id: &str, extra: &str, with_main: bool) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join("plugin.json"),
            format!(
                r#"{{"id":"{id}","name":"{id}","version":"1.0.0","author":"t","type":"node","main":"index.js"{extra}}}"#
            ),
        )
        .unwrap();
        if with_main {
            std::fs::write(dir.join("index.js"), "require('mixercraft-plugin');").unwrap();
        }
    }

    #[test]
    fn good_packages_pass_and_are_indexed() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("src");
        plugin(
            &src,
            "com.example.one",
            r#","mixercraft":{"description":"d","tags":["a"],"minVersion":"0.1.0"}"#,
            true,
        );
        let plugins = t.path().join("plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        pack_mc(&src, &plugins.join("One.mc")).unwrap();
        let (r, entries) = run_checks(&collect(&[plugins]));
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let idx = build_index(&entries);
        let p = &idx["plugins"][0];
        assert_eq!(idx["format"], "mixercraft-plugin-index");
        assert_eq!(p["id"], "com.example.one");
        assert_eq!(p["file"], "plugins/One.mc");
        assert_eq!(p["screens"], true);
        assert_eq!(p["sha256"].as_str().unwrap().len(), 64);
        assert_eq!(p["minVersion"], "0.1.0");
    }

    #[test]
    fn broken_and_duplicate_packages_fail() {
        let t = tempfile::tempdir().unwrap();
        let plugins = t.path().join("plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        let a = t.path().join("a");
        plugin(&a, "com.example.same", "", true);
        pack_mc(&a, &plugins.join("A.mc")).unwrap();
        pack_mc(&a, &plugins.join("B.mc")).unwrap();
        let nomain = t.path().join("nomain");
        plugin(&nomain, "com.example.nomain", "", false);
        pack_mc(&nomain, &plugins.join("NoMain.mc")).unwrap();
        std::fs::write(plugins.join("Junk.mc"), b"not a zip").unwrap();
        std::fs::write(plugins.join("bad&name.mc"), b"x").unwrap();
        let (r, _) = run_checks(&collect(&[plugins]));
        let all = r.errors.join("\n");
        assert!(all.contains("already used by A.mc"), "{all}");
        assert!(all.contains("`main` is `index.js`"), "{all}");
        assert!(all.contains("Junk.mc"), "{all}");
        assert!(all.contains("bad&name.mc"), "{all}");
    }
}
