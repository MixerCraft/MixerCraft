"use strict";
// Discord for MixerCraft and MIDI Mixer. See PAGE.md for what it does and how to set it up.
const RPC = require("discord-rpc");
const mm = require("midi-mixer-plugin");
const { config, AUTH_TOKEN } = require("./config");
const { Controller } = require("./controller");
const { mend } = require("./frames");

// Before anything connects. (The pretend Discord used in tests has no transport to mend.)
let transport = null;
try { transport = require("discord-rpc/src/transports/ipc"); } catch { /* nothing to mend */ }
if (transport) mend(transport);

// Inside MixerCraft the plugin also gets a screen of its own; MIDI Mixer has no such thing.
let mixercraft = null;
try { mixercraft = require("mixercraft-plugin"); } catch { /* running under MIDI Mixer */ }

const store = {
  get: () => config.get(AUTH_TOKEN),
  set: (token) => config.set(AUTH_TOKEN, token),
  clear: () => config.delete(AUTH_TOKEN),
};

const controller = new Controller({ RPC, mm: { ...mm, $MM: globalThis.$MM }, store, mixercraft });

$MM.onClose(() => controller.disconnect());
$MM.onSettingsButtonPress("reconnect", () => controller.connect());
controller.connect().catch(console.error);
