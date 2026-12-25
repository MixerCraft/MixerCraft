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
| `ui.row(children)` | children, side by side | |
| `ui.section(title, children)` | a titled group | |
| `ui.text(text, { style, truncate, tooltip })` | text. `style`: `heading`, `muted`, `small`, `code`, `warn`, `good`, `bad` | |
| `ui.separator()` | a line | |
| `ui.toggle(id, label, value)` | a switch | `true` / `false` |
| `ui.button(id, label)` | a button | `null` |
| `ui.slider(id, label, value, { min, max, step, suffix, percent, width })` | a slider (default 0 to 1, shown as a percentage; set `percent: false` or use `suffix` for other units) | a number |
| `ui.select(id, label, value, options)` | a drop-down; each option is text or `{ value, label }` | the chosen value |
| `ui.input(id, label, value, { password, placeholder, width })` | a text box | the text, when edited |
| `ui.meter(value, { label })` | a level bar, 0 to 1 | |

Common options on any element: `id`, `label`, `labelWidth`, `enabled` (false greys it out), `tooltip`.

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
