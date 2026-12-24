# Writing and sharing MixerCraft plugins

MixerCraft runs **MIDI Mixer plugins unchanged** (`plugin.json` plus a Node entry point using the
`midi-mixer-plugin` library). On top of that it adds the `.mc` package, an optional `mixercraft` block in
`plugin.json`, and [screens](PLUGIN_SCREENS.md).

## Package formats

- `.mc`: a zip with `plugin.json` at its top level (a single wrapping folder or `package/` also works). Bundle
  `node_modules` inside it; MixerCraft does not run `npm install`.
- `.midiMixerPlugin`: an `npm pack` tarball, as made for MIDI Mixer.

Build a `.mc` with MixerCraft's checker: `plugin-check pack <plugin folder> <Name>.mc`, or simply zip the folder's
contents (not the folder itself).

## plugin.json

MIDI Mixer's fields (`id`, `name`, `version`, `author`, `type: "node"`, `main`, `icon`, `settings`) plus:

```json
"mixercraft": {
  "minVersion": "0.5.0",
  "description": "One sentence for the store card.",
  "tags": ["discord", "voice"],
  "homepage": "https://example.com"
}
```

`minVersion` stops a MixerCraft that is too old from installing a plugin they cannot run. `description` and `tags` feed the
store search. MIDI Mixer ignores the block.

## Information page and data

Add `PAGE.md` for the page MixerCraft shows as the plugin's Info. Store anything the plugin keeps (logins, caches)
in the folder named by the `MIXERCRAFT_DATA_DIR` environment variable, so a portable MixerCraft stays portable.
Never put credentials in the package.

## Sharing it

Open a pull request on [MixerCraft-Plugins](https://github.com/MixerCraft/MixerCraft-Plugins) adding your package to
`plugins/`. After review it appears in **Store › Plugins** in MixerCraft and in the web gallery, with a one-click
install. Checking a package yourself: `python scripts/validate.py` in that repository, or
`plugin-check check <folder or file>` from this one (it uses MixerCraft's own installer).
