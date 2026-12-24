//! The plugins that ship with MixerCraft must actually start under the plugin host.

use mixercraft_plugin_host::{InstalledPlugin, PluginEvent, PluginProcess};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

#[test]
fn the_bundled_discord_plugin_starts_and_asks_for_its_credentials() {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/Plugins/com.mixercraft.discord");
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipping: Node is not installed");
        return;
    }
    let plugin = InstalledPlugin::load(&dir).expect("the bundled plugin has a valid plugin.json");
    assert_eq!(plugin.manifest.id, "com.mixercraft.discord");
    assert!(
        plugin.manifest.settings.contains_key("clientId")
            && plugin.manifest.settings.contains_key("clientSecret")
    );
    assert!(
        plugin.dir.join("PAGE.md").is_file()
            && plugin.dir.join("node_modules/discord-rpc").is_dir(),
        "bundled with its dependencies"
    );
    let page = std::fs::read_to_string(plugin.dir.join("PAGE.md")).unwrap();
    assert!(
        !page.to_lowercase().contains("proof-of-concept"),
        "the info page says it works"
    );

    let data = tempfile::tempdir().unwrap();
    let mut p = PluginProcess::spawn(Path::new("node"), &plugin, BTreeMap::new(), data.path())
        .expect("spawns");
    // With no Client ID / Secret the plugin should report that in its Status setting rather than crash.
    let end = Instant::now() + Duration::from_secs(15);
    let mut status = None;
    while Instant::now() < end && status.is_none() {
        match p.recv_timeout(Duration::from_millis(100)) {
            Some(PluginEvent::SettingsStatus { key, text }) if key == "status" => {
                status = Some(text)
            }
            Some(PluginEvent::Exited { code }) => panic!("the plugin exited early: {code:?}"),
            _ => {}
        }
    }
    p.stop(Duration::from_secs(5));
    let status = status.expect("the plugin reports a status");
    assert!(!status.is_empty(), "{status}");
}
