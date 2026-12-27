//! End-to-end: run a plugin that uses the real, unmodified `midi-mixer-plugin` npm library and
//! check MixerCraft speaks its protocol in both directions.
//!
//! Needs Node and `npm install` in `tests/fixtures/example-plugin`; skips (with a note) otherwise.

use mixercraft_plugin_host::{
    ButtonKind, IndicatorKind, InstalledPlugin, PluginEvent, PluginProcess, ToPlugin,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/example-plugin")
}

fn node_available() -> bool {
    std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok()
}

/// Collect events until `done` says we have enough (or time out).
fn collect(p: &PluginProcess, mut done: impl FnMut(&[PluginEvent]) -> bool) -> Vec<PluginEvent> {
    let mut seen = Vec::new();
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end && !done(&seen) {
        if let Some(e) = p.recv_timeout(Duration::from_millis(100)) {
            seen.push(e);
        }
    }
    seen
}

#[test]
fn real_plugin_library_round_trip() {
    if !node_available() || !fixture().join("node_modules/midi-mixer-plugin").is_dir() {
        eprintln!("skipping: needs Node and `npm install` in tests/fixtures/example-plugin");
        return;
    }
    let tmp_data = tempfile::tempdir().unwrap();
    let plugin = InstalledPlugin::load(&fixture()).unwrap();
    let mut user = BTreeMap::new();
    user.insert("address".to_string(), Value::from("ws://example:1234"));
    let mut p = PluginProcess::spawn(Path::new("node"), &plugin, user, tmp_data.path()).unwrap();

    // Plugin -> host: everything it does at startup.
    // (The library throttles indicator updates by 50 ms, so the volume indicator trails the rest.)
    let startup = collect(&p, |e| {
        e.iter()
            .any(|x| matches!(x, PluginEvent::SettingsStatus { .. }))
            && e.iter().any(|x| {
                matches!(
                    x,
                    PluginEvent::Indicator {
                        indicator: IndicatorKind::Volume,
                        ..
                    }
                )
            })
    });
    let has = |f: &dyn Fn(&PluginEvent) -> bool| startup.iter().any(f);
    assert!(
        has(
            &|e| matches!(e, PluginEvent::Log { message, .. } if message.contains("hello from fixture"))
        ),
        "log.info: {startup:?}"
    );
    assert!(
        has(
            &|e| matches!(e, PluginEvent::Log { message, .. } if message.contains("plain console output"))
        ),
        "console.log captured"
    );
    assert!(has(
        &|e| matches!(e, PluginEvent::AssignmentUpdated { id, name: Some(n) } if id == "foo" && n == "Foo")
    ));
    assert!(has(
        &|e| matches!(e, PluginEvent::Indicator { id, indicator: IndicatorKind::Volume, level } if id == "foo" && (*level - 0.5).abs() < 1e-6)
    ));
    assert!(has(
        &|e| matches!(e, PluginEvent::ButtonIndicator { id, button: ButtonKind::Mute, on: true } if id == "foo")
    ));
    assert!(has(&|e| matches!(
        e,
        PluginEvent::ButtonIndicator {
            button: ButtonKind::Run,
            on: true,
            ..
        }
    )));
    assert!(has(
        &|e| matches!(e, PluginEvent::ButtonTypeUpdated { id, name: Some(n) } if id == "go" && n == "Go")
    ));
    // getSettings round-trip: the user's value reached the plugin and its status came back.
    assert!(
        has(
            &|e| matches!(e, PluginEvent::SettingsStatus { key, text } if key == "status" && text == "got ws://example:1234")
        ),
        "{startup:?}"
    );

    // Host -> plugin: a fader move reaches `volumeChanged`.
    p.send(&ToPlugin::Volume {
        id: "foo".into(),
        value: 0.25,
    })
    .unwrap();
    let e = collect(&p, |e| {
        e.iter().any(|x| matches!(x, PluginEvent::AssignmentUpdated { name: Some(n), .. } if n == "Vol 0.25"))
    });
    assert!(
        e.iter().any(
            |x| matches!(x, PluginEvent::AssignmentUpdated { name: Some(n), .. } if n == "Vol 0.25")
        ),
        "{e:?}"
    );

    // ...a mute press toggles the indicator back off...
    p.send(&ToPlugin::Press {
        id: "foo".into(),
        button: ButtonKind::Mute,
    })
    .unwrap();
    let e = collect(&p, |e| {
        e.iter().any(|x| {
            matches!(
                x,
                PluginEvent::ButtonIndicator {
                    button: ButtonKind::Mute,
                    on: false,
                    ..
                }
            )
        })
    });
    assert!(
        e.iter().any(|x| matches!(
            x,
            PluginEvent::ButtonIndicator {
                button: ButtonKind::Mute,
                on: false,
                ..
            }
        )),
        "{e:?}"
    );

    // ...a settings-page button press reaches `onSettingsButtonPress`.
    p.send(&ToPlugin::SettingsButton {
        key: "reconnect".into(),
    })
    .unwrap();
    let e = collect(&p, |e| {
        e.iter().any(|x| matches!(x, PluginEvent::Notification(_)))
    });
    assert!(
        e.iter()
            .any(|x| matches!(x, PluginEvent::Notification(m) if m == "reconnecting")),
        "{e:?}"
    );

    // Close handshake: the library acknowledges `plugin-close`; the host then ends the process.
    let started = Instant::now();
    assert!(
        p.stop(Duration::from_secs(5)),
        "plugin should acknowledge the close request"
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "and do so promptly"
    );
}

#[test]
fn browser_plugins_are_refused_cleanly() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("plugin.json"),
        r#"{"id":"a.b","name":"Web","version":"1.0.0","author":"me","main":"dist/index.html"}"#,
    )
    .unwrap();
    let plugin = InstalledPlugin::load(tmp.path()).unwrap();
    let err = PluginProcess::spawn(Path::new("node"), &plugin, BTreeMap::new(), tmp.path())
        .err()
        .unwrap();
    assert!(err.to_string().contains("browser-hosted"));
}

#[test]
fn each_kind_of_console_line_has_its_own_level() {
    if !node_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("mc-levels-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("plugin.json"),
        r#"{"id":"test.levels","name":"Levels","version":"1.0.0","type":"node","main":"index.js","author":"t"}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("index.js"),
        "console.log('a'); console.warn('b %d', 2); console.debug('c'); console.error('d');\n",
    )
    .unwrap();
    let plugin = InstalledPlugin::load(&dir).unwrap();
    let p = PluginProcess::spawn(Path::new("node"), &plugin, BTreeMap::new(), &dir).unwrap();
    let lines = |events: &[PluginEvent]| -> Vec<(String, String)> {
        let mut found: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                PluginEvent::Log { level, message } => Some((message.clone(), level.clone())),
                _ => None,
            })
            .collect();
        // Errors arrive by another road, so only the pairing matters, not the order.
        found.sort();
        found
    };
    let events = collect(&p, |events| lines(events).len() >= 4);
    let want = [
        ("a", "log"),
        ("b 2", "warn"),
        ("c", "debug"),
        ("d", "error"),
    ];
    assert_eq!(
        lines(&events),
        want.map(|(m, l)| (m.to_string(), l.to_string()))
    );
    drop(p);
    let _ = std::fs::remove_dir_all(dir);
}
