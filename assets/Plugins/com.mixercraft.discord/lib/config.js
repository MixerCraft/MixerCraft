"use strict";
// The login token lives in the plugin's own data folder. MixerCraft tells the plugin where through
// MIXERCRAFT_DATA_DIR, so a portable install keeps everything inside its own Settings folder.
// MIDI Mixer sets nothing, and there the library's default location is used.
const Conf = require("conf");

const config = new Conf({
  configName: "com.mixercraft.discord",
  ...(process.env.MIXERCRAFT_DATA_DIR ? { cwd: process.env.MIXERCRAFT_DATA_DIR } : {}),
});

module.exports = { config, AUTH_TOKEN: "authToken" };
