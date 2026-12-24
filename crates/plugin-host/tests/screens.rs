//! A plugin using MixerCraft's own `mixercraft-plugin` API: it publishes a screen, hears the user,
//! and republishes. Needs Node on the PATH; skips (with a note) otherwise.

use mixercraft_plugin_host::{InstalledPlugin, PluginEvent, PluginProcess, ToPlugin};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

fn node_available() -> bool {
    std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok()
}

const PLUGIN_JS: &str = r#"
const { screen, ui } = require('mixercraft-plugin');
let muted = false;
const s = screen('demo', { title: 'Demo screen' });
const draw = () => s.show(ui.column([
  ui.text('Hello', { style: 'heading' }),
  ui.toggle('mute', 'Mute', muted),
  ui.slider('vol', 'Volume', 0.5),
]));
s.onEvent((el, value) => {
  if (el === 'mute') { muted = value; draw(); }
  if (el === 'bye') { s.remove(); }
});
draw();
console.log(typeof MixerCraft, MixerCraft.version);
"#;

fn wait_for(p: &PluginProcess, mut want: impl FnMut(&PluginEvent) -> bool) -> PluginEvent {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if let Some(e) = p.recv_timeout(Duration::from_millis(100))
            && want(&e)
        {
            return e;
        }
    }
    panic!("timed out waiting for the plugin");
}

#[test]
fn a_plugin_can_publish_a_screen_and_react_to_it() {
    if !node_available() {
        eprintln!("skipping: needs Node");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("plugin.json"),
        r#"{"id":"test.screens","name":"Screens","version":"1.0.0","author":"t","main":"index.js"}"#,
    )
    .unwrap();
    std::fs::write(dir.path().join("index.js"), PLUGIN_JS).unwrap();
    let data = tempfile::tempdir().unwrap();
    let plugin = InstalledPlugin::load(dir.path()).unwrap();
    let p = PluginProcess::spawn(Path::new("node"), &plugin, BTreeMap::new(), data.path()).unwrap();

    let PluginEvent::Screen { id, title, tree } =
        wait_for(&p, |e| matches!(e, PluginEvent::Screen { .. }))
    else {
        unreachable!()
    };
    assert_eq!((id.as_str(), title.as_str()), ("demo", "Demo screen"));
    assert_eq!(tree["type"], "column");
    assert_eq!(tree["children"][1]["value"], json!(false));

    // The user flips the toggle; the plugin redraws with the new value.
    p.send(&ToPlugin::ScreenEvent {
        screen: "demo".into(),
        element: "mute".into(),
        value: Value::Bool(true),
    })
    .unwrap();
    let PluginEvent::Screen { tree, .. } = wait_for(
        &p,
        |e| matches!(e, PluginEvent::Screen { tree, .. } if tree["children"][1]["value"] == json!(true)),
    ) else {
        unreachable!()
    };
    assert_eq!(tree["children"][1]["id"], "mute");

    p.send(&ToPlugin::ScreenEvent {
        screen: "demo".into(),
        element: "bye".into(),
        value: Value::Null,
    })
    .unwrap();
    wait_for(
        &p,
        |e| matches!(e, PluginEvent::ScreenRemoved { id } if id == "demo"),
    );
}
