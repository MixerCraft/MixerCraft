# Plugin screens

A MixerCraft plugin can have pages of its own, shown as tabs in **Plugins** beside the plugin's settings and
information. You describe a page as plain data; MixerCraft draws it with its own look, so plugins match the app and
need no UI code. MIDI Mixer has no such thing, so check that the API exists if your plugin should also run there.

```js
let ui, screen;
try { ({ screen, ui } = require('mixercraft-plugin')); } catch { /* MIDI Mixer */ }
// the same API is also the global `MixerCraft` (with `MixerCraft.screen` and `MixerCraft.ui`)

const s = screen('main', { title: 'My plugin' });   // id (unique in your plugin) and the tab's title
let muted = false;

function draw() {
  s.show(ui.column([                                  // call show() again to update the page
    ui.text('Status: ready', { style: 'good' }),
    ui.toggle('mute', 'Mute', muted),
    ui.slider('vol', 'Volume', 0.5, { percent: true }),
    ui.button('go', 'Do it'),
  ]));
}
s.onEvent((id, value) => {                             // the user used element `id`
  if (id === 'mute') muted = value;                    // toggle: true/false, slider: a number, button: null
  draw();
});
draw();
// s.remove() takes the page away
```

## Elements

Every element is `{ type, ... }`. The builders in `ui` make them; plain objects work too.

| Builder | Shows | Event value |
| --- | --- | --- |
| `ui.column(children)` | children, top to bottom | |
| `ui.row(children, { wrap })` | children, side by side; `wrap: true` starts a new line when they don't fit | |
| `ui.section(title, children, { id, popOut })` | a titled group; with strips in it, it can [pop out](#pop-out-window) | |
| `ui.text(text, { style, truncate, tooltip })` | text. `style`: `heading`, `muted`, `small`, `code`, `warn`, `good`, `bad` | |
| `ui.separator()` | a line | |
| `ui.toggle(id, label, value)` | a switch | `true` / `false` |
| `ui.button(id, label)` | a button | `null` |
| `ui.slider(id, label, value, { min, max, step, suffix, percent, width })` | a slider (default 0 to 1, shown as a percentage; set `percent: false` or use `suffix` for other units) | a number |
| `ui.select(id, label, value, options)` | a drop-down; each option is text or `{ value, label }` | the chosen value |
| `ui.input(id, label, value, { password, placeholder, width })` | a text box | the text, when edited |
| `ui.meter(value, { label })` | a level bar, 0 to 1 | |
| `ui.strip(channelId, label, { max, suffix, meter, solo, button })` | one of your channels as a mixer strip (see below) | |

Common options on any element: `id`, `label`, `labelWidth`, `enabled` (false greys it out), `tooltip`.

## Channel strips

`ui.strip` draws one of your plugin's channels (an `Assignment`) the way the Mixer page does: name, fader, level
meter, mute button and Solo button. MixerCraft reads the level, meter and mute state from the channel itself, so the
strip moves without the page being sent again, and the fader and button raise the channel's usual `volumeChanged` and
`mutePressed` events. `max` is the number shown at the top of the fader (100 by default) and `suffix` what follows it
(`%`).

```js
const strips = ['mic', 'music'].map((id) => ui.strip(id, names[id]));
screen.show(ui.column([ui.row(strips, { wrap: true })]));
```

The light along the top of a strip and the Solo button work as on the Mixer page, in the colours the user chose under
**Settings**. MixerCraft does the soloing itself: it mutes the other channels in the same
[sub-menu](#sub-menus) group through their usual `mutePressed` event, and unmutes them afterwards. Your plugin needs
no code for it beyond reporting `muted` correctly.

A [light's](PLUGINS.md#lights) `:bri` channel is drawn as a light: no meter or Solo on its strip, a knob for each of its `:tmp`,
`:hue` and `:sat` channels, and a bulb in place of mute. Nothing else is needed.

### Choosing what a strip has

Not every channel is a sound level. `stripStyle(channelId, options)` says what a channel's strip has, both on the
Mixer page and on your own pages:

| Option | Default | Effect |
| --- | --- | --- |
| `meter` | `true` | `false` removes the level meter |
| `solo` | `true` | `false` removes the Solo button |
| `button` | `'mute'` | `'mute'`: a speaker, lit red while muted. `'power'`: a bulb, lit while not muted. `'screen'`: a flat dim button, lit while not muted |

`'power'` and `'screen'` also remove the meter and Solo unless you ask for them, and show **Off** while the channel is
muted.

```js
const { stripStyle } = require('mixercraft-plugin');
if (typeof stripStyle === 'function') {      // older versions, and MIDI Mixer, don't have it
  stripStyle('mic', { solo: false });        // hearing only the microphone makes no sense
  stripStyle('fan', { button: 'power' });    // a speed, switched on and off
  stripStyle('speed', { meter: false });     // nothing to measure
}
```

Call it when you create the channel. To change one strip on one of your pages only, pass the same options to
`ui.strip`: `ui.strip('mic', 'Microphone', { solo: false })`.

`ui.strip` is missing from older versions of MixerCraft; check `typeof ui.strip === 'function'` and use a slider there.

## Speaking or active lamp

`lamp(channelId, on)` gives a channel's strip a small lamp under its name, lit while `on` is true. Use it where a
level meter can't be had but you know when something is happening: a person speaking, a microphone picking up, a
source that is live. The lamp shows on your own pages and in their pop-out window, not on the Mixer page.

```js
let lamp;
try { ({ lamp } = require('mixercraft-plugin')); } catch { /* MIDI Mixer */ }

if (typeof lamp === 'function') {      // older versions don't have it
  lamp('user:42', false);              // the strip now has a lamp, unlit
  lamp('user:42', true);               // lit: call again whenever it changes
}
```

The strip has no lamp until the first call, so call it with `false` when you create the channel.

## Pop-out window

A section with channel strips in it has a **Strips only** button at its top right. It shrinks MixerCraft to just
those strips, with a button back to the full window, one to wrap the strips onto rows, and a pin that keeps them on top, the same as the Mixer's. You
need no code for it: the window follows your page, so strips you add or remove appear or go there too.

```js
ui.section('In the room', [ui.row(strips, { wrap: true })], { id: 'people' });
```

Give the section an `id` if its title changes or sections above it come and go, so that the window stays on the right
one. Pass `popOut: false` to leave the button out. Strips that are in no section get one button for the whole page.

## Sub-menus

Where the user chooses a channel or a button action, each plugin is one row that opens its own menu. Say where
your things go inside it:

```js
const { group } = require('mixercraft-plugin');
group('source:Live/Camera', ['Sources', 'Live'], 'Camera');   // menus (up to 3), and the short name inside
group('audio:Mic', [], 'Mic');                                 // only a shorter name
```

The full name is still what MixerCraft shows once something is chosen. A plugin that never calls `group` and has
more than 8 things is split up by the `Something: ` their names start with. Check `typeof group === 'function'` if the
plugin should also run in older versions.

`ui.select` options can carry a `group` too, shown as a heading in the drop-down.

## A number on a button

A button type can ask for a number, typed on the **Buttons** page next to the action. MIDI Mixer has no such
thing, so keep a `pressed` handler too.

```js
const { buttonAmount } = require('mixercraft-plugin');
new ButtonType('louder', { name: 'Louder' }).on('pressed', () => step(10));
buttonAmount('louder', { label: 'By', suffix: ' %', min: 1, max: 100, default: 10 }, (n) => step(n));
```

## Limits

Pages are checked before they are drawn: at most 12 levels deep, 3000 elements and 4000 characters per text, and
20 screens per plugin. Slider events are sent at most every 60 ms. Anything more is ignored, not an error.

## Example

The Discord plugin (`Plugins/com.mixercraft.discord` in MixerCraft, or `plugins/Discord.mc` in MixerCraft-Plugins) builds
a live page with toggles, sliders and one row per person in your voice channel.
