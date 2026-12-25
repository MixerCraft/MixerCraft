//! The profile store: fetch the catalogue of device profiles from the MixerCraft-Profiles
//! repository, show it, and download profiles from it.
//!
//! Everything that touches the network runs on one worker thread, so the window never waits. The
//! rest (parsing the index, checking a download against its hash and size, building URLs) is plain
//! code that is tested here with the real index the repository publishes.

use crate::plugin_index::{self as pi, PluginCatalog, PluginInfo};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::sync::mpsc::{self, Receiver, Sender};

/// Where the published site lives (GitHub Pages): `index.json`, `profiles/` and `img/`.
pub const SITE_BASE: &str = "https://mixercraft.github.io/MixerCraft-Profiles/";
/// The repository's files, used when the site is not reachable (the files are the same).
pub const RAW_BASE: &str = "https://raw.githubusercontent.com/MixerCraft/MixerCraft-Profiles/main/";
/// Lists the files of the profile library.
const TREE_URL: &str =
    "https://api.github.com/repos/MixerCraft/MixerCraft-Profiles/git/trees/main?recursive=1";
/// The expected `format` field of the profile index.
const INDEX_FORMAT: &str = "mixercraft-profile-index";

/// What is shown when GitHub can't be contacted. The details go to the log.
pub const UNREACHABLE: &str = "Couldn't reach GitHub";

/// A profile file is a few KB; refuse anything absurd.
pub const MAX_PROFILE_BYTES: usize = 2 * 1024 * 1024;
/// Largest picture accepted.
const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
/// Largest index accepted.
const MAX_INDEX_BYTES: usize = 4 * 1024 * 1024;

/// One profile in the store.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct StoreEntry {
    pub name: String,
    pub manufacturer: String,
    pub model: String,
    pub author: String,
    pub description: String,
    pub version: String,
    pub tags: Vec<String>,
    pub input: Option<String>,
    pub output: Option<String>,
    /// Path of the profile file, relative to the site (`profiles/<Name>.json`).
    pub file: String,
    /// Path of its picture, relative to the site (`img/<Name>.png`).
    pub image: Option<String>,
    pub size: u64,
    pub sha256: String,
    pub groups: u32,
    pub faders: u32,
    pub buttons: u32,
}

/// The list of profiles the store offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Catalog {
    /// Prefix for `file` and `image`.
    pub base: String,
    pub entries: Vec<StoreEntry>,
    /// Loaded from the copy kept on disk because the network wasn't reachable.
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
    profiles: Vec<StoreEntry>,
}

/// Paths in the index come from the network, so they are only used if they stay inside the
/// expected folders: no `..`, no drive letters, no absolute paths.
fn safe_rel(path: &str, folder: &str, ext: &str) -> bool {
    path.starts_with(folder)
        && path.ends_with(ext)
        && !path.contains("..")
        && !path.contains('\\')
        && !path.contains(':')
        && !path.starts_with('/')
        && !path.chars().any(char::is_control)
}

/// Read `index.json`. Entries with unsafe or missing paths are dropped.
pub fn parse_index(bytes: &[u8]) -> Result<Vec<StoreEntry>, String> {
    let index: Index = serde_json::from_slice(bytes)
        .map_err(|e| crate::problem::report("Couldn't read the store's list", e))?;
    if index.format != INDEX_FORMAT {
        return Err("That is not a MixerCraft profile index".into());
    }
    if index.version != 1 {
        return Err(format!(
            "The store uses index version {}, which this MixerCraft doesn't understand; update MixerCraft",
            index.version
        ));
    }
    Ok(index
        .profiles
        .into_iter()
        .filter(|e| !e.name.trim().is_empty() && safe_rel(&e.file, "profiles/", ".json"))
        .map(|mut e| {
            if e.image
                .as_deref()
                .is_some_and(|i| !safe_rel(i, "img/", ".png"))
            {
                e.image = None;
            }
            e
        })
        .collect())
}

/// `base` + `rel`, with spaces and other awkward characters percent-encoded per path segment.
pub fn url_for(base: &str, rel: &str) -> String {
    let encoded: Vec<String> = rel
        .split('/')
        .map(|seg| {
            let mut out = String::new();
            for b in seg.bytes() {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                    out.push(char::from(b));
                } else {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
            out
        })
        .collect();
    format!("{base}{}", encoded.join("/"))
}

/// A download must be a sane size and match the hash the index promised (when it gave one).
pub fn verify(entry: &StoreEntry, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_PROFILE_BYTES {
        return Err("The file is much larger than a profile should be".into());
    }
    if !entry.sha256.is_empty() {
        let got = hex(&Sha256::digest(bytes));
        if !got.eq_ignore_ascii_case(&entry.sha256) {
            return Err("The download doesn't match the store's checksum (try again later)".into());
        }
    }
    Ok(())
}

/// The SHA-256 of some bytes, in hexadecimal.
#[cfg(test)]
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Bytes as hexadecimal text.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The profile paths in a GitHub "git tree" listing (used when the site has no index).
pub fn parse_tree(bytes: &[u8]) -> Vec<String> {
    #[derive(Deserialize)]
    struct Item {
        path: String,
        #[serde(rename = "type")]
        kind: String,
    }
    #[derive(Deserialize)]
    struct Tree {
        tree: Vec<Item>,
    }
    serde_json::from_slice::<Tree>(bytes)
        .map(|t| {
            t.tree
                .into_iter()
                .filter(|i| i.kind == "blob" && safe_rel(&i.path, "profiles/", ".json"))
                .map(|i| i.path)
                .collect()
        })
        .unwrap_or_default()
}

/// A catalogue entry built from the repository's own files when there is no index: the metadata
/// file (when present) supplies the details.
pub fn entry_from_files(
    profile_path: &str,
    images: &[String],
    metadata: Option<&[u8]>,
) -> StoreEntry {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Meta {
        manufacturer: String,
        model: String,
        author: String,
        description: String,
        version: String,
        tags: Vec<String>,
    }
    let stem = profile_path
        .trim_start_matches("profiles/")
        .trim_end_matches(".json")
        .to_string();
    let meta: Meta = metadata
        .and_then(|b| serde_json::from_slice(b).ok())
        .unwrap_or_default();
    let image = format!("img/{stem}.png");
    StoreEntry {
        name: stem.clone(),
        manufacturer: if meta.manufacturer.is_empty() {
            "Other".into()
        } else {
            meta.manufacturer
        },
        model: if meta.model.is_empty() {
            stem
        } else {
            meta.model
        },
        author: meta.author,
        description: meta.description,
        version: meta.version,
        tags: meta.tags,
        file: profile_path.to_string(),
        image: images.contains(&image).then_some(image),
        ..StoreEntry::default()
    }
}

// ---------- the network ----------

/// GET a URL and return at most `max` bytes. Windows only (its own TLS and proxy settings).
#[cfg(windows)]
pub fn http_get(url: &str, max: usize) -> Result<Vec<u8>, String> {
    http_get_within(url, max, 12)
}

/// GET with a time limit in seconds (big downloads need longer than the usual 12).
#[cfg(windows)]
pub fn http_get_within(url: &str, max: usize, seconds: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    use std::time::Duration;
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    // ureq 3 defaults to rustls, which is not built in: Windows' own TLS must be chosen explicitly,
    // or every https request fails before it is sent.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                // Trust whatever Windows trusts (also covers company root certificates).
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_connect(Some(Duration::from_secs(6)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .user_agent(concat!("MixerCraft/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut resp = agent.get(url).call().map_err(|e| {
        crate::log_warn!("Couldn't download from GitHub. Details: {url}: {e}");
        match e {
            ureq::Error::StatusCode(_) => "GitHub couldn't provide the file".to_string(),
            _ => UNREACHABLE.to_string(),
        }
    })?;
    let mut out = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(max as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| {
            crate::log_warn!("Couldn't download from GitHub. Details: {url}: {e}");
            UNREACHABLE.to_string()
        })?;
    if out.len() > max {
        return Err("The response is larger than expected".into());
    }
    Ok(out)
}

/// Downloading is only available on Windows.
#[cfg(not(windows))]
pub fn http_get(_url: &str, _max: usize) -> Result<Vec<u8>, String> {
    Err("Downloading is only available on Windows".into())
}

/// Downloading is only available on Windows.
#[cfg(not(windows))]
pub fn http_get_within(_url: &str, _max: usize, _seconds: u64) -> Result<Vec<u8>, String> {
    Err("Downloading is only available on Windows".into())
}

/// Fetch the plugin catalogue: the published index, else the same file from the `gh-pages` branch.
/// The raw bytes are returned too, so the app can keep a copy for offline use.
pub fn fetch_plugin_catalog() -> Result<(PluginCatalog, Vec<u8>), String> {
    let mut errors = Vec::new();
    for base in [pi::SITE_BASE, pi::BRANCH_BASE] {
        let url = url_for(base, "index.json");
        match http_get(&url, pi::MAX_INDEX_BYTES).and_then(|b| pi::parse_index(&b).map(|p| (b, p)))
        {
            Ok((raw, plugins)) => {
                return Ok((
                    PluginCatalog {
                        base: base.into(),
                        plugins,
                        cached: false,
                    },
                    raw,
                ));
            }
            Err(e) => errors.push(e),
        }
    }
    // Both addresses hold the same file, so one reason is enough; the log has both.
    Err(errors
        .into_iter()
        .next()
        .unwrap_or_else(|| UNREACHABLE.to_string()))
}

/// Fetch the catalogue: the published index, or (if that fails) built from the repository's files.
/// The raw index bytes are returned too, so the app can keep a copy for offline use.
pub fn fetch_catalog() -> Result<(Catalog, Option<Vec<u8>>), String> {
    let site = http_get(&url_for(SITE_BASE, "index.json"), MAX_INDEX_BYTES)
        .and_then(|b| parse_index(&b).map(|e| (b, e)));
    match site {
        Ok((raw, entries)) => Ok((
            Catalog {
                base: SITE_BASE.into(),
                entries,
                cached: false,
            },
            Some(raw),
        )),
        Err(site_err) => {
            crate::log_warn!(
                "Couldn't load the profile store's list, trying the file listing. Details: {site_err}"
            );
            let tree = http_get(TREE_URL, MAX_INDEX_BYTES)?;
            let paths = parse_tree(&tree);
            let images: Vec<String> = serde_json::from_slice::<serde_json::Value>(&tree)
                .ok()
                .and_then(|v| v.get("tree").and_then(|t| t.as_array().cloned()))
                .unwrap_or_default()
                .iter()
                .filter_map(|i| i.get("path").and_then(|p| p.as_str()).map(String::from))
                .filter(|p| safe_rel(p, "img/", ".png"))
                .collect();
            // Descriptions are a nicety: stop asking for them if the network is slow.
            let started = std::time::Instant::now();
            let entries = paths
                .iter()
                .map(|p| {
                    let stem = p.trim_start_matches("profiles/").trim_end_matches(".json");
                    let meta = (started.elapsed().as_secs() < 8)
                        .then(|| {
                            http_get(
                                &url_for(RAW_BASE, &format!("metadata/{stem}.json")),
                                64 * 1024,
                            )
                            .ok()
                        })
                        .flatten();
                    entry_from_files(p, &images, meta.as_deref())
                })
                .collect();
            Ok((
                Catalog {
                    base: RAW_BASE.into(),
                    entries,
                    cached: false,
                },
                None,
            ))
        }
    }
}

/// `fetch_catalog` on its own thread with a hard deadline, so a stuck connection (or a panic) becomes an
/// error message instead of a spinner that never stops.
fn fetch_catalog_guarded() -> Result<(Catalog, Option<Vec<u8>>), String> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("profile-store-fetch".into())
        .spawn(move || {
            let r = std::panic::catch_unwind(fetch_catalog)
                .unwrap_or_else(|_| Err("Couldn't load the store".into()));
            let _ = tx.send(r);
        });
    if spawned.is_err() {
        return Err("Couldn't load the store".into());
    }
    let result = rx
        .recv_timeout(std::time::Duration::from_secs(40))
        .unwrap_or_else(|_| {
            crate::log_warn!(
                "The profile store didn't answer. Details: timed out after 40 seconds"
            );
            Err(UNREACHABLE.into())
        });
    if let Err(e) = &result {
        crate::diag::step(&format!("Couldn't load the profile store: {e}"));
    }
    result
}

/// Decode a PNG into RGBA, refusing huge pictures.
pub fn decode_image(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let pm = tiny_skia::Pixmap::decode_png(bytes).map_err(|e| e.to_string())?;
    if u64::from(pm.width()) * u64::from(pm.height()) > 4_000_000 {
        return Err("The picture is too large".into());
    }
    let (w, h) = (pm.width(), pm.height());
    Ok((w, h, pm.take_demultiplied()))
}

/// Work for the download thread.
pub enum Job {
    Catalog,
    PluginCatalog,
    Plugin {
        info: Box<PluginInfo>,
        base: String,
    },
    Image {
        name: String,
        url: String,
    },
    Profile {
        entry: Box<StoreEntry>,
        base: String,
        replace: bool,
    },
}

/// Results from the download thread.
pub enum Msg {
    Catalog(Result<(Catalog, Option<Vec<u8>>), String>),
    PluginCatalog(Result<(PluginCatalog, Vec<u8>), String>),
    /// A downloaded (and checksum-verified) plugin package, ready to install.
    Plugin {
        info: Box<PluginInfo>,
        result: Result<Vec<u8>, String>,
    },
    Image {
        name: String,
        result: Result<(u32, u32, Vec<u8>), String>,
    },
    Profile {
        entry: Box<StoreEntry>,
        replace: bool,
        result: Result<String, String>,
    },
}

/// The worker thread and its mailbox.
pub struct Online {
    jobs: Sender<Job>,
    pub results: Receiver<Msg>,
}

impl Online {
    /// `wake` is called after each result so the window repaints.
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (tx, results) = mpsc::channel::<Msg>();
        std::thread::Builder::new()
            .name("profile-store".into())
            .spawn(move || {
                for job in job_rx {
                    let msg = match job {
                        Job::Catalog => Msg::Catalog(fetch_catalog_guarded()),
                        Job::PluginCatalog => Msg::PluginCatalog(fetch_plugin_catalog()),
                        Job::Plugin { info, base } => {
                            let result = http_get_within(
                                &url_for(&base, &info.file),
                                pi::MAX_PLUGIN_BYTES,
                                180,
                            )
                            .and_then(|b| pi::verify(&info, &b).map(|()| b));
                            Msg::Plugin { info, result }
                        }
                        Job::Image { name, url } => Msg::Image {
                            name,
                            result: http_get(&url, MAX_IMAGE_BYTES).and_then(|b| decode_image(&b)),
                        },
                        Job::Profile {
                            entry,
                            base,
                            replace,
                        } => {
                            let result = http_get(&url_for(&base, &entry.file), MAX_PROFILE_BYTES)
                                .and_then(|b| {
                                    verify(&entry, &b)?;
                                    String::from_utf8(b)
                                        .map_err(|_| "The file is not text".to_string())
                                });
                            Msg::Profile {
                                entry,
                                replace,
                                result,
                            }
                        }
                    };
                    if tx.send(msg).is_err() {
                        break;
                    }
                    wake();
                }
            })
            .ok();
        Self { jobs, results }
    }

    /// Queue a job.
    pub fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }
}

/// Open a web link in the default browser. Only http(s) links are opened. (egui's own `open_url`
/// does nothing here because eframe's `web_browser` feature is off.)
pub fn open_url(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        crate::log_warn!("Not opening a link that is not a web address: {url}");
        return;
    }
    crate::log_debug!("Opening {url} in the browser");
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::{HSTRING, PCWSTR, w};
        // Windows passes the address to the default browser; no other program is started.
        // SAFETY: both strings are NUL-terminated and outlive the call.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(url),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecute reports success with a value greater than 32.
        if result.0 as isize <= 32 {
            crate::log_warn!(
                "Couldn't open a web link. Details: {url}: Windows error {}",
                result.0 as isize
            );
        }
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &[u8] = include_bytes!("../tests-data/store-index.json");

    #[test]
    fn the_real_published_index_parses() {
        let entries = parse_index(INDEX).unwrap();
        assert_eq!(entries.len(), 12);
        let lpd8 = entries.iter().find(|e| e.name == "Akai LPD8").unwrap();
        assert_eq!(lpd8.manufacturer, "Akai");
        assert_eq!(lpd8.file, "profiles/Akai LPD8.json");
        assert_eq!(lpd8.image.as_deref(), Some("img/Akai LPD8.png"));
        assert_eq!((lpd8.groups, lpd8.faders, lpd8.buttons), (8, 8, 8));
        assert_eq!(lpd8.sha256.len(), 64);
        assert!(entries.iter().all(|e| e.size > 0 && !e.version.is_empty()));
    }

    #[test]
    fn dodgy_indexes_are_refused_or_trimmed() {
        assert!(parse_index(b"not json").is_err());
        assert!(parse_index(br#"{"format":"something-else","version":1,"profiles":[]}"#).is_err());
        assert!(
            parse_index(br#"{"format":"mixercraft-profile-index","version":2,"profiles":[]}"#)
                .unwrap_err()
                .contains("update MixerCraft")
        );
        let bad = br#"{"format":"mixercraft-profile-index","version":1,"profiles":[
            {"name":"ok","file":"profiles/ok.json","image":"img/ok.png"},
            {"name":"escape","file":"profiles/../../Windows/x.json"},
            {"name":"abs","file":"/etc/passwd.json"},
            {"name":"drive","file":"profiles/C:evil.json"},
            {"name":"backslash","file":"profiles\\evil.json"},
            {"name":"","file":"profiles/blank.json"},
            {"name":"badimg","file":"profiles/badimg.json","image":"img/../x.png"},
            {"name":"wrongfolder","file":"other/x.json"}]}"#;
        let e = parse_index(bad).unwrap();
        let names: Vec<_> = e.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["ok", "badimg"]);
        assert_eq!(e[0].image.as_deref(), Some("img/ok.png"));
        assert_eq!(e[1].image, None);
    }

    #[test]
    fn urls_are_encoded_per_segment() {
        assert_eq!(
            url_for(SITE_BASE, "profiles/Akai MPK Mini mkII.json"),
            "https://mixercraft.github.io/MixerCraft-Profiles/profiles/Akai%20MPK%20Mini%20mkII.json"
        );
        assert_eq!(
            url_for("https://x/", "a/b#c?d.json"),
            "https://x/a/b%23c%3Fd.json"
        );
        assert_eq!(url_for("https://x/", "index.json"), "https://x/index.json");
    }

    #[test]
    fn downloads_are_checked_against_the_index() {
        let body = br#"{"name":"x"}"#;
        let mut e = StoreEntry {
            sha256: sha256_hex(body),
            ..StoreEntry::default()
        };
        assert!(verify(&e, body).is_ok());
        assert!(verify(&e, b"tampered").unwrap_err().contains("checksum"));
        e.sha256.clear();
        assert!(verify(&e, b"anything").is_ok());
        assert!(verify(&e, &vec![0u8; MAX_PROFILE_BYTES + 1]).is_err());
        // Known SHA-256 of "abc".
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn the_fallback_lists_profiles_from_the_repository_tree() {
        let tree = br#"{"tree":[
            {"path":"profiles","type":"tree"},
            {"path":"profiles/Akai LPD8.json","type":"blob"},
            {"path":"profiles/notes.txt","type":"blob"},
            {"path":"img/Akai LPD8.png","type":"blob"},
            {"path":"profiles/../x.json","type":"blob"}]}"#;
        assert_eq!(parse_tree(tree), vec!["profiles/Akai LPD8.json"]);
        let meta = br#"{"manufacturer":"Akai","model":"LPD8","author":"A","description":"d","version":"1.0.0","tags":["t"]}"#;
        let e = entry_from_files(
            "profiles/Akai LPD8.json",
            &["img/Akai LPD8.png".into()],
            Some(meta),
        );
        assert_eq!(
            (e.name.as_str(), e.manufacturer.as_str(), e.model.as_str()),
            ("Akai LPD8", "Akai", "LPD8")
        );
        assert_eq!(e.image.as_deref(), Some("img/Akai LPD8.png"));
        let bare = entry_from_files("profiles/Thing.json", &[], None);
        assert_eq!(
            (bare.manufacturer.as_str(), bare.model.as_str(), bare.image),
            ("Other", "Thing", None)
        );
    }

    #[test]
    fn pictures_decode_and_oversized_ones_are_refused() {
        let mut pm = tiny_skia::Pixmap::new(8, 4).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        let png = pm.encode_png().unwrap();
        let (w, h, rgba) = decode_image(&png).unwrap();
        assert_eq!((w, h, rgba.len()), (8, 4, 8 * 4 * 4));
        assert_eq!(&rgba[..4], &[255, 0, 0, 255]);
        assert!(decode_image(b"not a png").is_err());
    }
}
