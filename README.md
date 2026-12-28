# MixerCraft

**Control Windows volumes, and much more, with a MIDI controller.**

MixerCraft gives each fader or knob on your controller an app, a game, your microphone or a whole device,
keeps the lights and motor faders in step, and turns spare buttons into shortcuts, soundboard pads and record
buttons. It is written in Rust with [egui](https://github.com/emilk/egui), styled with ArtCraft's
[craft-libs](https://github.com/storytold/craft-libs), and works with [MIDI Mixer](https://www.midi-mixer.com/)
profiles and plugins.

Questions and setups: [join our Discord](https://discord.gg/85Wh8XFH9J). Guides: [mixercraft.github.io](https://mixercraft.github.io/).

## Download

1. Get `MixerCraft-<version>-windows-x64.zip` from the [releases page](https://github.com/MixerCraft/MixerCraft/releases).
2. Unzip it anywhere you can write to, such as your Documents folder.
3. Run `MixerCraft.exe`.

It is portable: no installer, and everything it saves stays in its own folder. For 64-bit Windows 10
(2004 or later) and Windows 11. The program is not code-signed, so Windows SmartScreen may ask you to confirm
the first run (**More info › Run anyway**).

## Screenshots

| Mixer | Buttons |
|:---:|:---:|
| ![Mixer](docs/screenshots/mixer.png) | ![Buttons](docs/screenshots/buttons.png) |
| **Soundboard editor** | **Profiles** |
| ![Soundboard editor](docs/screenshots/sound.png) | ![Profiles](docs/screenshots/profiles.png) |
| **Plugins** | **Settings** |
| ![Plugins](docs/screenshots/plugins.png) | ![Settings](docs/screenshots/settings.png) |
| **Updates** | **Channel settings** |
| ![Update window](docs/screenshots/update.png) | ![Channel settings](docs/screenshots/channel.png) |

## Features

### Mixer
* One strip per channel with a fader, level meter (stereo or mono) with peak hold, gain, mute, solo and lock.
* A closed app's channel keeps its settings, and applies them when the app comes back.
* Light channels show brightness on the slider, **Temp**, **Hue** and **Sat** knobs, and an on/off bulb.
* Give gain, temperature, hue or saturation a fader or knob of their own on a profile's **Groups** tab.
* A channel can control the master volume, the app in use, any app, an input or output device, or a plugin.
* Each plugin has its own menu, with sub-menus and search, in the channel and button lists.
* Plugin pages show levels as mixer strips, with meters and mute for audio, and knobs and a bulb for lights.
* Tick several targets to drive them all from one fader.
* Name channels, with suggestions you accept with Tab.
* Choosing a device also makes it the Windows default.
* Monitor brightness on a fader, for monitors that support DDC/CI.
* **Avoid volume jumps**, for when the fader and the volume are apart.
* One scrolling row, or channels wrapped onto several rows.
* Make the strips bigger or smaller, from 50 % to 200 %.
* **Strips only** shrinks the window to just the channels, and a pin keeps them in front of other windows.
* Choose whether a second **Solo** moves the solo or adds to it.

### Controller settings (the cog on each channel and button)
* Buttons act on press, release or every change.
* Lights: profile default, off, on, when assigned, when on or off, toggle, inverted, or while pressed.
* What **Profile default** does is chosen once for each profile, on its **Lights** tab.
* Fader curves (even, fine when quiet, fine when loud, gentle ends or your own), reverse, range limits and avoiding volume jumps.
* Rings, meters and extra lights can follow the value or react to audio.
* Lights and motor faders stay in step with what happens on screen.

### Buttons
* A screen for each button: build a list of steps, reorder them and test them.
* Mute, unmute or set the volume of any app, device or plugin channel, with no fader needed.
* Dim a monitor and restore it.
* Switch profile, and wait between steps.
* Solo an app, device or plugin channel, and switch to a program's window.
* Media keys: play/pause, stop, next, previous, volume and mute.
* Set the default input or output device, or take turns between the ones you pick.
* Run a program or file, send a key combination, or use a plugin action.
* Give buttons your own names.
* **Several ways to press**: press, press twice, three or four times, hold, or presses ending in a hold, each with its own
  actions. The hold time and press window are adjustable.

### Soundboard and recording
* Play WAV, MP3, FLAC, OGG and M4A.
* Trim on the waveform, set speed, volume and loop, and play on several outputs at once.
* Play once, play/stop, or play while held.
* Record a microphone, everything a speaker plays, or a single app such as Discord or a game. On a hold
  it records until you let go; on a press, do it once to start and again to stop.
* **Virtual microphone**: send your mic and the soundboard into a virtual audio cable for calls. This needs a
  cable driver such as [VB-CABLE](https://vb-audio.com/Cable/): choose "CABLE Input" under
  **Settings › Soundboard**, and "CABLE Output" as the microphone in your call app.

Recording other people may need their consent where you live.

### On screen and on the desk
* **On-screen display** when a volume or mute changes, with choice of position, screen, opacity and colours.
* **Scribble strips** on controllers that have them: names, volumes and colours.
* **Themes**: light, dark or follow Windows, ArtCraft themes, and your own.
* Custom colours for active, muted, locked and soloed channels (picker, hex or RGB), and a colour of its own for
  each scribble strip.
* **System tray**: close or minimise to the tray, start minimised, and start with Windows.

### Everything else
* Import, export, copy and delete profiles, and edit them by moving the control you want to add.
* Built-in store for profiles and plugins, with verified downloads.
* Automatic update check with **Download and install** or **Skip update** (can be turned off).
* Delete a turned-off plugin from the Plugins page. Its settings are kept.
* A log for every plugin, with passwords blanked out.
* Pop a plugin's strips out into a small window of their own.
* Newer versions of your plugins are offered at start-up, or with **Check for updates** on the Plugins page.
* Troubleshooting tab with a live view of what the controller sends, and optional activity and MIDI logs.
* Mouse back and forward buttons move between pages.

## Profiles

A profile tells MixerCraft which controls your controller has. The **Store** page has these, ready to install:

| Maker | Model |
|---|---|
| Akai | LPD8 |
| Akai | MPK Mini mkII |
| Akai | Professional Fire |
| Behringer | X-TOUCH MINI |
| Behringer | X-Touch Extender |
| Behringer | X32 Producer |
| iCON | Platform M+ |
| iCON | QCON Pro G2 |
| Korg | nanoKONTROL Studio |
| Korg | nanoKONTROL2 |
| Teenage Engineering | OP-1 |
| Worlde | EasyControl.9 |

See them all, or share yours, at **[MixerCraft-Profiles](https://github.com/MixerCraft/MixerCraft-Profiles)**, which
you can also browse from the **Store** page. For any other controller, create a profile on the **Profiles** page
and use **Detect**, or import a profile.

## Plugins

Plugins add faders, buttons and pages of their own. MixerCraft runs MIDI Mixer plugins unchanged (Node.js is
included), and its own plugins can also add screens inside the app. Install them from the **Store** page or from a
`.mc` or `.midiMixerPlugin` file. The plugin collection lives at
**[MixerCraft-Plugins](https://github.com/MixerCraft/MixerCraft-Plugins)**.
When a newer version of an installed plugin appears there, MixerCraft offers to **Update** it, or to **Skip** that
version.

### OBS Studio plugin

Faders and level meters for your OBS audio, and buttons for scenes, sources, filters, streaming, recording, the replay
buffer, the virtual camera and more. It uses the WebSocket server built into OBS 28 and later. Get it from
**Store › Plugins**.

### Key Lights plugin

Available from the plugin collection. Controls Elgato Key Lights and Light Strips: knobs set brightness and
temperature (hue and saturation on strips), buttons switch lights on and off or step them up and down, and its
**Lights** tab controls every light.

### Example: the Discord plugin

Install **Discord** from **Store › Plugins**.

**Faders**

| Fader | Controls | Its mute button |
|---|---|---|
| Input device | Your microphone level | Mutes your microphone |
| Output device | How loud you hear others | Deafens you |
| Discord: (name) | One person's volume, up to 15 people in your voice channel | Mutes that person for you only |

**Buttons** (each lights while its setting is on): mute, deafen, push-to-talk or voice activity, automatic input
sensitivity, automatic gain control, echo cancellation, noise reduction, high packet priority (QoS) and silence
warning.

**Its own screen** in MixerCraft: connection status and reconnect, live toggles, and mixer strips for your own
levels and for everyone in the channel.

**Setup**

1. In the [Discord Developer Portal](https://discord.com/developers/applications), create an application.
2. Under **OAuth2**, add the redirect `http://localhost/` and save.
3. Copy the **Client ID** and **Client Secret** into the plugin's settings.
4. With Discord running, click **Turn on**, then **Authorize** in Discord.

Use the same Discord account for both. Your details stay in your `Settings` folder. The plugin's **Info** tab has
the full steps and troubleshooting.

## Folders

```
MixerCraft.exe
Settings\     your settings and plugin data
Profiles\     controller profiles
Plugins\      installed plugins
Themes\       your themes
Sounds\       soundboard files; recordings are in Sounds\Recordings
Logs\         log files
Node\         Node.js, used to run plugins
```

Updating never touches your `Profiles` or `Plugins`: what you import or create stays, and what you delete stays
deleted.

If the program folder cannot be written to, the same folders are made in `%LOCALAPPDATA%\MixerCraft`.
Set the `MIXERCRAFT_HOME` environment variable to keep them somewhere else.

## Troubleshooting

* **The controller does nothing.** Close other MIDI programs (Windows lets only one use a controller), then look
  at **Settings › Troubleshooting**, which shows every message and what it is mapped to.
* **An app is missing from the list.** Apps appear once they have played sound.
* **It will not start.** Look in `Logs\MixerCraft-crash.log`. In PowerShell, `$env:MIXERCRAFT_SAFE = 1` starts
  without audio, MIDI or plugins, which helps narrow down the cause.

Please include the log when you [report a problem](https://github.com/MixerCraft/MixerCraft/issues).

## Building from source

You need [Rust](https://rustup.rs/) 1.95 or newer on Windows.

```powershell
cargo run -p MixerCraft                                        # build and run
powershell -ExecutionPolicy Bypass -File scripts\package.ps1   # ready-to-run folder in dist\MixerCraft
cargo test --workspace                                         # tests
```

Plugins need Node.js. For local builds, put a Windows `node.exe` (version 22) in `assets\Node`, or have Node on
your `PATH`. On Linux the libraries and tests build with the ALSA development package (`libasound2-dev`).

### Source layout

| Folder | Contents |
|---|---|
| `crates/app` | The program: window, pages, on-screen display, store and updates |
| `crates/core` | MIDI, profiles, the mapping engine, actions and gestures (no operating-system code) |
| `crates/audio` | Volume control: Windows (WASAPI) and a stand-in for testing |
| `crates/midi` | MIDI input and output |
| `crates/sound` | Soundboard playback and recording |
| `crates/plugin-host` | Running MIDI Mixer plugins |
| `crates/plugin-check`, `crates/profile-check` | Validators used by the plugin and profile repositories |
| `assets` | Node, which ships with the program |

In `crates/app/src/app`, each page of the program has its own file.

### Releasing a new version

Editing the repository never builds or publishes anything. A release happens only when you start it:

1. Optionally add a `## <version>` section to [CHANGELOG.md](CHANGELOG.md) for the release notes. Without one,
   GitHub writes them from the commits.
2. On GitHub, open **Actions › Release › Run workflow**.
3. Type the new version number, such as `1.0.0`, and click **Run workflow**.

It runs the tests, puts the number into `Cargo.toml`, builds, and publishes the release. Running copies of
MixerCraft then offer the update. Versions below 1.0 are marked as pre-releases. The tests can also be run on
their own from **Actions › Tests**.

## More

* [Development guide](docs/DEVELOPMENT.md)
* [Releasing and testing updates](docs/RELEASING.md)
* [Writing plugins](docs/PLUGINS.md) and [plugin screens](docs/PLUGIN_SCREENS.md)
* [MIDI Mixer compatibility](docs/COMPATIBILITY.md)
* [Credits](docs/CREDITS.md)

## Licence

[MIT](LICENSE)
