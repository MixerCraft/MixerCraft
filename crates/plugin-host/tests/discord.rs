//! The Discord plugin that ships with MixerCraft, run under the real plugin host against a pretend
//! Discord (tests/fixtures/mock-discord-rpc). Needs Node on the PATH; skips (with a note) otherwise.

use mixercraft_plugin_host::{ButtonKind, InstalledPlugin, PluginEvent, PluginProcess, ToPlugin};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dest = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &dest);
        } else {
            std::fs::copy(e.path(), dest).unwrap();
        }
    }
}

struct Run {
    p: PluginProcess,
    seen: Vec<PluginEvent>,
}

impl Run {
    /// Wait until an event matching `want` arrives (events before it are kept in `seen`).
    fn wait(&mut self, what: &str, want: impl Fn(&PluginEvent) -> bool) -> PluginEvent {
        if let Some(i) = self.seen.iter().position(&want) {
            return self.seen.remove(i);
        }
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end {
            if let Some(e) = self.p.recv_timeout(Duration::from_millis(100)) {
                if let PluginEvent::Exited { code } = &e {
                    panic!("the plugin exited early ({code:?}) while waiting for {what}");
                }
                if want(&e) {
                    return e;
                }
                self.seen.push(e);
            }
        }
        panic!("timed out waiting for {what}");
    }
    fn mock(&mut self, what: &str, key: &str) -> Value {
        let key = key.to_string();
        let PluginEvent::Log { message, .. } = self.wait(what, |e| {
            matches!(e, PluginEvent::Log { message, .. }
                if message.strip_prefix("MOCK ").is_some_and(|j| serde_json::from_str::<Value>(j).is_ok_and(|v| v.get(&key).is_some())))
        }) else {
            unreachable!()
        };
        serde_json::from_str::<Value>(message.strip_prefix("MOCK ").unwrap()).unwrap()[&key].clone()
    }
}

#[test]
fn the_discord_plugin_controls_voice_settings_and_people() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipping: Node is not installed");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = tempfile::tempdir().unwrap();
    let dir = work.path().join("discord");
    copy_dir(
        &root.join("../../assets/Plugins/com.mixercraft.discord"),
        &dir,
    );
    // Swap the real Discord library for the pretend one.
    let lib = dir.join("node_modules/discord-rpc");
    std::fs::remove_dir_all(&lib).unwrap();
    copy_dir(&root.join("tests/fixtures/mock-discord-rpc"), &lib);

    let plugin = InstalledPlugin::load(&dir).unwrap();
    let data = tempfile::tempdir().unwrap();
    let settings = BTreeMap::from([
        ("clientId".to_string(), json!("123")),
        ("clientSecret".to_string(), json!("shh")),
        ("presence".to_string(), json!("off")),
    ]);
    let p = PluginProcess::spawn(Path::new("node"), &plugin, settings, data.path()).unwrap();
    let mut r = Run { p, seen: vec![] };

    r.wait(
        "Connected",
        |e| matches!(e, PluginEvent::SettingsStatus { text, .. } if text == "Connected"),
    );
    // The login was saved in the plugin's own data folder, not anywhere else.
    assert!(
        std::fs::read_dir(data.path()).unwrap().any(|f| {
            std::fs::read_to_string(f.unwrap().path()).is_ok_and(|s| s.contains("token-123"))
        }),
        "the login token is stored under MIXERCRAFT_DATA_DIR"
    );

    // Faders, buttons and one fader for each other person in the channel (not for yourself).
    let assigned = |id: &'static str| move |e: &PluginEvent| matches!(e, PluginEvent::AssignmentUpdated { id: i, .. } if i == id);
    r.wait("input fader", assigned("inputVolume"));
    r.wait("output fader", assigned("outputVolume"));
    let PluginEvent::AssignmentUpdated { name, .. } = r.wait("Alice", assigned("user:2")) else {
        unreachable!()
    };
    assert_eq!(name.as_deref(), Some("Discord: Alice"));
    r.wait("Bob", assigned("user:3"));
    assert!(
        !r.seen
            .iter()
            .any(|e| matches!(e, PluginEvent::AssignmentUpdated { id, .. } if id == "user:1")),
        "no fader for yourself"
    );
    // Alice's lamp is there from the start, and lights when Discord says she is speaking.
    r.wait(
        "Alice speaking",
        |e| matches!(e, PluginEvent::StripLamp { id, on: true } if id == "user:2"),
    );
    for id in [
        "toggleMute",
        "toggleDeafen",
        "toggleAutomaticGainControl",
        "toggleEchoCancellation",
        "toggleNoiseSuppression",
        "toggleQos",
        "toggleSilenceWarning",
        "togglePushToTalk",
        "toggleAutoThreshold",
    ] {
        r.wait(
            id,
            |e| matches!(e, PluginEvent::ButtonTypeUpdated { id: i, .. } if i == id),
        );
    }

    // Faders send Discord's scale: the microphone 0..100, incoming 0..200, a person 0..200.
    r.p.send(&ToPlugin::Volume {
        id: "user:2".into(),
        value: 0.25,
    })
    .unwrap();
    assert_eq!(
        r.mock("person volume", "setUserVoiceSettings"),
        json!({"id":"2","volume":50})
    );
    r.p.send(&ToPlugin::Volume {
        id: "outputVolume".into(),
        value: 0.5,
    })
    .unwrap();
    assert_eq!(
        r.mock("output volume", "setVoiceSettings"),
        json!({"output":{"volume":100}})
    );

    // Buttons.
    r.p.send(&ToPlugin::Press {
        id: "toggleMute".into(),
        button: ButtonKind::Generic,
    })
    .unwrap();
    assert_eq!(r.mock("mute", "setVoiceSettings"), json!({"mute":true}));
    r.p.send(&ToPlugin::Press {
        id: "toggleQos".into(),
        button: ButtonKind::Generic,
    })
    .unwrap();
    assert_eq!(r.mock("qos", "setVoiceSettings"), json!({"qos":true}));
    r.p.send(&ToPlugin::Press {
        id: "togglePushToTalk".into(),
        button: ButtonKind::Generic,
    })
    .unwrap();
    let mode = r.mock("push-to-talk", "args");
    assert_eq!(mode["mode"]["type"], "PUSH_TO_TALK");
    assert_eq!(
        mode["mode"]["shortcut"][0]["name"], "ctrl",
        "keeps the user's own key"
    );
    r.p.send(&ToPlugin::Press {
        id: "toggleAutoThreshold".into(),
        button: ButtonKind::Generic,
    })
    .unwrap();
    let mode = r.mock("auto sensitivity", "args");
    assert_eq!(mode["mode"]["auto_threshold"], false);

    // The plugin's own screen lists the channel and reacts to its controls.
    let PluginEvent::Screen { tree, .. } = r.wait("a screen that lists the channel", |e| {
        matches!(e, PluginEvent::Screen { tree, .. } if tree.to_string().contains("In Lobby") && tree.to_string().contains("user:2"))
    }) else {
        unreachable!()
    };
    assert!(tree.to_string().contains("Automatic input sensitivity"));
    r.p.send(&ToPlugin::ScreenEvent {
        screen: "discord".into(),
        element: "pv:3".into(),
        value: json!(1.0),
    })
    .unwrap();
    assert_eq!(
        r.mock("screen person volume", "setUserVoiceSettings"),
        json!({"id":"3","volume":200})
    );
    r.p.send(&ToPlugin::ScreenEvent {
        screen: "discord".into(),
        element: "ptt".into(),
        value: json!(false),
    })
    .unwrap();
    assert_eq!(
        r.mock("screen ptt", "args")["mode"]["type"],
        "VOICE_ACTIVITY"
    );

    // Moving to another channel replaces the people, even when Discord announces nothing.
    r.wait(
        "Alice leaving the list",
        |e| matches!(e, PluginEvent::Removed { id, .. } if id == "user:2"),
    );
    r.wait("someone in the new channel", assigned("user:4"));
    r.wait("a screen for the new channel", |e| {
        matches!(e, PluginEvent::Screen { tree, .. } if tree.to_string().contains("In \u{1F3AE} Games") && !tree.to_string().contains("user:2"))
    });

    r.p.stop(Duration::from_secs(5));
}

#[test]
fn every_frame_from_discord_is_read_however_it_arrives() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipping: Node is not installed");
        return;
    }
    let frames = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/Plugins/com.mixercraft.discord/lib/frames.js");
    // Two frames in one piece, then a third cut into three, part way through a character.
    let script = r#"
        const { reader } = require(process.argv[1]);
        const frame = (text) => {
            const body = Buffer.from(JSON.stringify(text)), head = Buffer.alloc(8);
            head.writeUInt32LE(1, 0);
            head.writeUInt32LE(body.length, 4);
            return Buffer.concat([head, body]);
        };
        const got = [];
        const read = reader((_, message) => got.push(message));
        read(Buffer.concat([frame("a"), frame("b")]));
        const last = frame("é");
        read(last.subarray(0, 5));
        read(last.subarray(5, 10));
        read(last.subarray(10));
        process.stdout.write(got.join(","));
    "#;
    let out = std::process::Command::new("node")
        .arg("-e")
        .arg(script)
        .arg(frames)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "a,b,é");
}

#[test]
fn a_chosen_channel_is_used_when_discord_says_there_is_none() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipping: Node is not installed");
        return;
    }
    let controller = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/Plugins/com.mixercraft.discord/lib/controller.js");
    // Discord answers "none" throughout; the channel chosen is asked for by name, and only counts
    // while you are one of the people in it.
    let script = r#"
        const { Controller } = require(process.argv[1]);
        const room = (ids) => ({ id: "9", voice_states: ids.map((id) => ({ user: { id } })) });
        const ask = async (selected, chosen) => {
            const rpc = { request: async (cmd) => (cmd === "GET_CHANNEL" ? chosen : null) };
            const got = await Controller.prototype.currentChannel.call({ selected, me: "1" }, rpc);
            return got?.id ?? "none";
        };
        (async () => process.stdout.write([
            await ask(null, room(["1"])),
            await ask("9", room(["1", "2"])),
            await ask("9", room(["2"])),
        ].join(",")))();
    "#;
    let out = std::process::Command::new("node")
        .arg("-e")
        .arg(script)
        .arg(controller)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "none,9,none");
}

#[test]
fn muting_everyone_at_once_reaches_discord_one_at_a_time() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipping: Node is not installed");
        return;
    }
    let controller = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/Plugins/com.mixercraft.discord/lib/controller.js");
    // A Discord that loses any request arriving while it is busy, and refuses one person. All are
    // pressed together, as Solo does: every other one must arrive, and the refused one goes back.
    let script = r#"
        const { Controller } = require(process.argv[1]);
        const got = [];
        let busy = false;
        const rpc = { setUserVoiceSettings: (id, { mute }) => new Promise((done, fail) => {
            if (busy) return done();
            busy = true;
            setTimeout(() => {
                busy = false;
                if (id === "b") return fail(new Error("no"));
                got.push(id + "=" + mute);
                done();
            }, 5);
        }) };
        const people = new Map(["a", "b", "c"].map((id) => [id, { mute: false, assignment: {} }]));
        const self = { rpc, people, muting: Promise.resolve(), draw() {} };
        const press = (id) => Controller.prototype.togglePersonMute.call(self, id);
        const all = ["a", "b", "c"].map((id) => press(id).catch(() => {}));
        const atOnce = people.get("c").assignment.muted;
        Promise.all(all).then(() => process.stdout.write(
            [atOnce, got.join(" "), people.get("b").assignment.muted].join(",")));
    "#;
    let out = std::process::Command::new("node")
        .arg("-e")
        .arg(script)
        .arg(controller)
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "true,a=true c=true,false"
    );
}
