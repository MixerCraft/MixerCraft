'use strict';
// Plugins bundle old libraries that trigger Node deprecation warnings (e.g. punycode); those are noise
// in the plugin's log, not problems for the user.
process.noDeprecation = true;
/*
 * MixerCraft plugin runner.
 *
 * MIDI Mixer starts a Node plugin as a forked child process and talks to it over Node's IPC
 * channel: the `midi-mixer-plugin` library calls `process.send([channel, id, args])` and
 * listens for `process.on('message', [event, args])`. Plain `child_process.fork` can't be
 * driven from Rust portably, so this shim gives the plugin the same two functions over
 * newline-delimited JSON on stdin/stdout. Plugin code is loaded untouched.
 *
 * The plugin folder and entry file come from MIXERCRAFT_PLUGIN_DIR / MIXERCRAFT_PLUGIN_MAIN, so the
 * script can be passed with `node -e` and nothing has to be written to disk.
 */
const path = require('path');
const readline = require('readline');
const { pathToFileURL } = require('url');

const pluginDir = process.env.MIXERCRAFT_PLUGIN_DIR;
const main = process.env.MIXERCRAFT_PLUGIN_MAIN;

// Keep the protocol on the real stdout; anything the plugin prints becomes a log message.
const realWrite = process.stdout.write.bind(process.stdout);
const send = (msg) => { realWrite(JSON.stringify(msg) + '\n'); return true; };
process.send = send;

const asLog = (level) => (chunk, enc, cb) => {
  const text = String(chunk).replace(/\r?\n$/, '');
  if (text) send(['plugin-log', null, [level, text]]);
  if (typeof enc === 'function') enc(); else if (typeof cb === 'function') cb();
  return true;
};
process.stdout.write = asLog('log');
process.stderr.write = asLog('error');

// Node sends warnings to stderr and debug lines to stdout, which would log them as errors and as
// ordinary information. Give each its own level.
const util = require('util');
const logAs = (level) => (...args) => { send(['plugin-log', null, [level, util.format(...args)]]); };
console.warn = logAs('warn');
console.debug = logAs('debug');

process.on('uncaughtException', (err) => {
  send(['plugin-log', null, ['error', String((err && err.stack) || err)]]);
  process.exit(1);
});
process.on('unhandledRejection', (err) => {
  send(['plugin-log', null, ['error', 'Unhandled rejection: ' + String((err && err.stack) || err)]]);
});

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  if (!line.trim()) return;
  try { process.emit('message', JSON.parse(line)); }
  catch (err) { send(['plugin-log', null, ['error', 'Bad message from host: ' + err.message]]); }
});
// Host went away: don't linger as an orphan.
rl.on('close', () => process.exit(0));

// ---- MixerCraft extensions -------------------------------------------------------------------
// `require('mixercraft-plugin')` (or the global `MixerCraft`) gives a plugin screens: pages of its own
// in MixerCraft's Plugins section. A plugin describes a screen as plain data; MixerCraft draws it in
// the app's theme and reports what the user does. MIDI Mixer has no such module, so a plugin that
// wants to stay loadable there checks `typeof MixerCraft !== 'undefined'` first.
const screenHandlers = new Map();
process.on('message', (m) => {
  if (!Array.isArray(m) || typeof m[0] !== 'string') return;
  const prefix = 'plugin-onScreenEvent-';
  if (!m[0].startsWith(prefix)) return;
  const handler = screenHandlers.get(m[0].slice(prefix.length));
  const [element, value] = m[1] || [];
  if (handler) {
    try { handler(element, value); }
    catch (err) { send(['plugin-log', null, ['error', 'Screen handler failed: ' + String((err && err.stack) || err)]]); }
  }
});

const ui = {
  column: (children, o = {}) => ({ type: 'column', children, ...o }),
  row: (children, o = {}) => ({ type: 'row', children, ...o }),
  section: (title, children, o = {}) => ({ type: 'section', title, children, ...o }),
  text: (text, o = {}) => ({ type: 'text', text, ...o }),
  separator: () => ({ type: 'separator' }),
  toggle: (id, label, value, o = {}) => ({ type: 'toggle', id, label, value: !!value, ...o }),
  button: (id, label, o = {}) => ({ type: 'button', id, label, ...o }),
  slider: (id, label, value, o = {}) => ({ type: 'slider', id, label, value, ...o }),
  select: (id, label, value, options, o = {}) => ({ type: 'select', id, label, value, options, ...o }),
  input: (id, label, value, o = {}) => ({ type: 'input', id, label, value, ...o }),
  meter: (value, o = {}) => ({ type: 'meter', value, ...o }),
  // One of the plugin's own channels, drawn like a mixer strip. Put several in ui.row(..., { wrap: true }).
  strip: (channel, label, o = {}) => ({ type: 'strip', channel: String(channel), label, ...o }),
};

const amountHandlers = new Map();
process.on('message', (m) => {
  if (!Array.isArray(m) || typeof m[0] !== 'string') return;
  const prefix = 'plugin-onButtonAmount-';
  if (!m[0].startsWith(prefix)) return;
  const handler = amountHandlers.get(m[0].slice(prefix.length));
  if (handler) {
    try { handler((m[1] || [])[0]); }
    catch (err) { send(['plugin-log', null, ['error', 'Button handler failed: ' + String((err && err.stack) || err)]]); }
  }
});

const MixerCraft = {
  version: 5,
  ui,
  /**
   * List an assignment or button type under a sub-menu where the user chooses it. `path` is a name, or a
   * list of names for menus within menus (up to 3); `label` is the shorter name it has inside. The full
   * name is still what MixerCraft shows once it is chosen. An empty path takes it out again.
   */
  group(id, path, label) {
    send(['plugin-setGroup', null, [String(id), { path: path || [], label }]]);
  },
  /**
   * Choose what the mixer strip of an assignment has, on the Mixer page and on your own pages.
   * Options: `meter` (false for no level meter), `solo` (false for no Solo button) and `button`:
   * 'mute' (a speaker, the default), 'power' (a bulb, lit while not muted) or 'screen' (a dim
   * button). 'power' and 'screen' also drop the meter and Solo unless you ask for them.
   */
  stripStyle(id, options) {
    send(['plugin-setStripStyle', null, [String(id), options || {}]]);
  },
  /**
   * Give the mixer strip of an assignment a small lamp, like the one on a piece of hardware, and light it
   * or put it out. Use it for something that is happening now, such as a person speaking.
   */
  lamp(id, on) {
    send(['plugin-setStripLamp', null, [String(id), !!on]]);
  },
  /**
   * Give a button type a number the user types where the button is set up. `handler(number)` runs on a
   * press, in place of the button's `pressed` event. Options: label, suffix, min, max, default.
   */
  buttonAmount(id, options, handler) {
    id = String(id);
    amountHandlers.set(id, handler);
    send(['plugin-setButtonAmount', null, [id, options || {}]]);
  },
  /**
   * A screen of this plugin. `screen.show(tree)` draws it (call again to update it);
   * `screen.onEvent((elementId, value) => ...)` hears the user; `screen.remove()` takes it away.
   */
  screen(id, options = {}) {
    id = String(id);
    const title = options.title || id;
    return {
      id,
      show(tree) { send(['plugin-setScreen', null, [id, { title, tree }]]); },
      onEvent(handler) { screenHandlers.set(id, handler); },
      remove() { screenHandlers.delete(id); send(['plugin-removeScreen', null, [id]]); },
    };
  },
};
globalThis.MixerCraft = MixerCraft;
const Module = require('module');
const realLoad = Module._load;
Module._load = function (request, ...rest) {
  if (request === 'mixercraft-plugin') return MixerCraft;
  return realLoad.call(this, request, ...rest);
};

const target = path.resolve(pluginDir, main);
try {
  require(target);
} catch (err) {
  if (err && err.code === 'ERR_REQUIRE_ESM') {
    import(pathToFileURL(target).href).catch((e) => {
      send(['plugin-log', null, ['error', String((e && e.stack) || e)]]);
      process.exit(1);
    });
  } else {
    throw err;
  }
}
