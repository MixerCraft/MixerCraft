// A pretend `discord-rpc` for testing the Discord plugin. Every call that changes something is
// printed as "MOCK {json}" so the test can read it from the plugin's log.
const mock = (o) => console.log("MOCK " + JSON.stringify(o));
const subs = new Map();
const state = {
  mute: false, deaf: false, automaticGainControl: true, echoCancellation: true, noiseSuppression: false,
  qos: false, silenceWarning: false,
  input: { volume: 80 }, output: { volume: 100 },
  mode: { type: "VOICE_ACTIVITY", autoThreshold: true, threshold: -40, delay: 0, shortcut: [{ type: 0, code: 162, name: "ctrl" }] },
};
class Client {
  constructor(o) { this.options = o; }
  async connect(id) { this.clientId = id; }
  async login(o) {
    this.application = { id: this.clientId };
    this.user = { id: "1", username: "me" };
    this.accessToken = o.accessToken || "token-123";
    mock({ login: o.accessToken ? "token" : "secret" });
  }
  async subscribe(ev, args, cb) {
    if (!cb) { cb = args; args = undefined; }
    subs.set(ev, cb);
    return { unsubscribe: async () => { subs.delete(ev); } };
  }
  async getVoiceSettings() { return JSON.parse(JSON.stringify(state)); }
  async setVoiceSettings(a) { mock({ setVoiceSettings: a }); }
  async setUserVoiceSettings(id, s) { mock({ setUserVoiceSettings: { id, ...s } }); }
  async getChannel(id) {
    return { id, name: "Lobby", voice_states: [
      { user: { id: "1", username: "me" }, volume: 100, mute: false },
      { user: { id: "2", username: "alice" }, nick: "Alice", volume: 100, mute: false },
      { user: { id: "3", username: "bob" }, volume: 50, mute: true },
    ] };
  }
  async request(cmd, args) {
    if (cmd === "GET_SELECTED_VOICE_CHANNEL") return { id: "chan" };
    mock({ request: cmd, args });
    return {};
  }
  async setActivity() {}
  async destroy() {}
}
module.exports = { Client };
