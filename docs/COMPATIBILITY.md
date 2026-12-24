# MIDI Mixer compatibility

## Plugins

A MIDI Mixer plugin is a folder with a `plugin.json` manifest, shipped as a `.midiMixerPlugin` file.

| Feature | MixerCraft |
|---|---|
| `plugin.json` fields and settings types (text, password, status, button, toggle, integer, slider) | Supported |
| `.midiMixerPlugin` packages | Supported |
| Plugins already installed in MIDI Mixer | Copy them with **Settings › General › Import from MIDI Mixer** |
| Assignments, button types, indicators, settings buttons, notifications, logging, statistics | Supported |
| Node plugins | Supported, using the included Node.js |
| Browser-hosted plugins (`type: "local"` or an HTML `main`) | Not supported |

## Profiles

Profiles are read and written in MIDI Mixer's file format, including faders, buttons, outputs, relative
encoders, value ranges and channel groups. `isTrusted`, `upDirection` and `downDirection` are ignored, and
`midi-mixer://` share links are not supported.

Settings MixerCraft adds, such as button lights and fader curves, are stored separately, so exported profiles
still open in MIDI Mixer.
