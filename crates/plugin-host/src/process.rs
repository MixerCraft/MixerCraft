//! Running a plugin: spawn Node with the runner shim, pump its messages, answer its requests.

use crate::discover::InstalledPlugin;
use crate::manifest::PluginKind;
use crate::protocol::{Incoming, PluginEvent, Request, ToPlugin, parse_line};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The shim that gives a plugin the IPC functions MIDI Mixer provides. See `runner/runner.js`.
const RUNNER: &str = include_str!("../runner/runner.js");

/// Why a plugin could not be started.
#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error(
        "Couldn't start Node.js, which runs plugins. Install Node.js or set its path in MixerCraft's settings (details: {0})"
    )]
    Node(std::io::Error),
    #[error("`{0}` is a browser-hosted plugin; only Node plugins are supported so far")]
    Unsupported(String),
}

/// A running plugin.
pub struct PluginProcess {
    pub plugin: InstalledPlugin,
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    events: Receiver<PluginEvent>,
    close_acked: Arc<AtomicBool>,
}

impl PluginProcess {
    /// Start `plugin` with `node` (a path, or just `"node"` to use PATH). `user_settings` holds the
    /// values the user typed on the plugin's settings page, keyed by setting name.
    pub fn spawn(
        node: &Path,
        plugin: &InstalledPlugin,
        user_settings: BTreeMap<String, Value>,
        data_dir: &Path,
    ) -> Result<Self, SpawnError> {
        if plugin.manifest.plugin_kind() == PluginKind::Local {
            return Err(SpawnError::Unsupported(plugin.manifest.name.clone()));
        }

        // A folder the plugin may keep its own files in (tokens, caches). Plugins that honour
        // MIXERCRAFT_DATA_DIR stay inside MixerCraft's portable folders; others are unaffected.
        let _ = std::fs::create_dir_all(data_dir);
        let mut cmd = Command::new(node);
        cmd.arg("-e")
            .arg(RUNNER)
            .current_dir(&plugin.dir)
            .env("MIXERCRAFT_PLUGIN_DIR", &plugin.dir)
            .env("MIXERCRAFT_PLUGIN_MAIN", &plugin.manifest.main)
            .env("MIXERCRAFT_DATA_DIR", data_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(SpawnError::Node)?;

        let stdin = Arc::new(Mutex::new(child.stdin.take().expect("piped")));
        let stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        let (tx, events) = mpsc::channel();

        // What the plugin gets back from `$MM.getManifest()` / `$MM.getSettings()`.
        let manifest = plugin.manifest_for_plugin();
        let settings = Value::Object(plugin.manifest.resolve_settings(&user_settings));

        let close_acked = Arc::new(AtomicBool::new(false));
        let acked = Arc::clone(&close_acked);
        let reply_stdin = Arc::clone(&stdin);
        let reader_tx = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                match parse_line(&line) {
                    Ok(Incoming::Event(e)) => {
                        if reader_tx.send(e).is_err() {
                            break;
                        }
                    }
                    Ok(Incoming::Request { id, request }) => {
                        let value = match request {
                            Request::GetManifest => manifest.clone(),
                            Request::GetSettings => settings.clone(),
                        };
                        let _ = write_line(&reply_stdin, &ToPlugin::Reply { id, value }.to_line());
                    }
                    Ok(Incoming::CloseAck) => acked.store(true, Ordering::SeqCst),
                    Ok(Incoming::Unknown(channel)) => {
                        log::debug!("plugin sent unhandled message `{channel}`")
                    }
                    Err(e) => {
                        let _ = reader_tx.send(PluginEvent::Log {
                            level: "error".into(),
                            message: format!("bad message from plugin: {e}"),
                        });
                    }
                }
            }
        });

        // Anything written straight to stderr (e.g. a crash) is surfaced as an error log.
        let err_tx = tx;
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let _ = err_tx.send(PluginEvent::Log {
                    level: "error".into(),
                    message: line,
                });
            }
        });

        Ok(Self {
            plugin: plugin.clone(),
            child,
            stdin,
            events,
            close_acked,
        })
    }

    /// Send a message to the plugin.
    pub fn send(&self, msg: &ToPlugin) -> std::io::Result<()> {
        write_line(&self.stdin, &msg.to_line())
    }

    /// Events since the last call. Also reports `Exited` once, when the process has ended.
    pub fn poll(&mut self) -> Vec<PluginEvent> {
        let mut out: Vec<PluginEvent> = self.events.try_iter().collect();
        if let Ok(Some(status)) = self.child.try_wait() {
            out.extend(self.events.try_iter());
            out.push(PluginEvent::Exited {
                code: status.code(),
            });
        }
        out
    }

    /// Block up to `timeout` for the next event (for tests and simple drivers).
    pub fn recv_timeout(&self, timeout: Duration) -> Option<PluginEvent> {
        self.events.recv_timeout(timeout).ok()
    }

    /// Shut the plugin down the way MIDI Mixer does: send `plugin-close`, wait for the plugin to
    /// acknowledge (it may run an `$MM.onClose` handler first; MIDI Mixer allows up to 10 s),
    /// then end the process. Returns `true` if the plugin acknowledged within `grace`.
    pub fn stop(&mut self, grace: Duration) -> bool {
        let _ = self.send(&ToPlugin::Close);
        let deadline = Instant::now() + grace;
        let mut graceful = false;
        while Instant::now() < deadline {
            if self.close_acked.load(Ordering::SeqCst) {
                graceful = true;
                break;
            }
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return self.close_acked.load(Ordering::SeqCst);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        graceful
    }
}

impl Drop for PluginProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Write one message line to the plugin's input.
fn write_line(stdin: &Mutex<ChildStdin>, line: &str) -> std::io::Result<()> {
    let mut g = stdin
        .lock()
        .map_err(|_| std::io::Error::other("plugin stdin poisoned"))?;
    g.write_all(line.as_bytes())?;
    g.write_all(b"\n")?;
    g.flush()
}
