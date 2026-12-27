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

## Lights

MixerCraft shows a channel as a light, with a bulb in place of mute and colour knobs in place of gain and the meter,
when both of these are true:

- the plugin's `mixercraft.tags` include `light`;
- the channel's id ends in `:bri`, `:tmp`, `:hue` or `:sat`.

Give the channels of one light the same id before the colon:

| Channel id | What its level sets | Shown as |
|---|---|---|
| `desk:bri` | Brightness | The slider |
| `desk:tmp` | Colour temperature | **Temp** knob |
| `desk:hue` | Hue | **Hue** knob |
| `desk:sat` | Saturation | **Sat** knob |

Add only the channels the light has. The knobs appear on the strip that controls the `:bri` channel. On that
channel, `muted` means the light is off. A plugin that lists its tags and names its channels this way needs nothing
else, and works the same in MIDI Mixer as before.

A plugin's own pages can show these channels as strips with `ui.strip`; a light's gets the same knobs and bulb (see
[Channel strips](PLUGIN_SCREENS.md#channel-strips)). None of this depends on which plugin it is.

## Mixer strips

A plugin's channel gets the same strip as an app: fader, level meter, mute and Solo. Where a part makes no sense for
a channel, leave it out with `stripStyle(channelId, { meter, solo, button })`, for example `{ solo: false }` or
`{ button: 'power' }`. See [Choosing what a strip has](PLUGIN_SCREENS.md#choosing-what-a-strip-has).

**Lamps and pop-out windows.** `lamp(channelId, on)` puts a small lamp on a channel's strip to show someone
speaking or something active, and any section of strips on your page can be popped out into a window of its own. See
[the lamp](PLUGIN_SCREENS.md#speaking-or-active-lamp) and [pop-out windows](PLUGIN_SCREENS.md#pop-out-window).

## Button steps

Each plugin has one entry in a button's list of steps, holding its own actions and then its channels:

| Heading | Lists |
|---|---|
| **Mute** | channels whose strip has a mute button |
| **Solo** | channels that can be soloed and have another to silence |
| **Set volume** | channels whose strip has a mute button |
| **Set level** | the other channels, such as a light's brightness or colour temperature |

A button can hold any number of a plugin's actions.

This follows from the channel ids, the `light` tag and `stripStyle`, so it applies to every plugin. A light is
soloed by its `:bri` channel: the plugin's other lights in the same folder are turned off. Folders made with
`group()` set which lights count as the same sort, such as rooms with rooms. Use `stripStyle(id, { solo: false })`
on a channel that stands for every light at once.

## Sub-menus

In the channel and button lists, each plugin is one row with a menu of its own. Use `group()` to sort channels and
actions into folders inside it; see [Sub-menus](PLUGIN_SCREENS.md#sub-menus). Lists from plugins that do not call it
still work.

## Information page and data

Add `PAGE.md` for the page MixerCraft shows as the plugin's Info. Store anything the plugin keeps (logins, caches)
in the folder named by the `MIXERCRAFT_DATA_DIR` environment variable, so a portable MixerCraft stays portable.
Never put credentials in the package.

## Sharing it

Open a pull request on [MixerCraft-Plugins](https://github.com/MixerCraft/MixerCraft-Plugins) adding your package to
`plugins/`. After review it appears in **Store › Plugins** in MixerCraft and in the web gallery, with a one-click
install. Checking a package yourself: `python scripts/validate.py` in that repository, or
`plugin-check check <folder or file>` from this one (it uses MixerCraft's own installer).
