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
// Like real Discord can, it changes channel without announcing it: the plugin has to notice.
const lobby = { id: "chan", name: "Lobby", voice_states: [
  { user: { id: "1", username: "me" }, volume: 100, mute: false },
  { user: { id: "2", username: "alice" }, nick: "Alice", volume: 100, mute: false },
  { user: { id: "3", username: "bob" }, volume: 50, mute: true },
] };
const games = { id: "chan2", name: "\u{1F3AE} Games", voice_states: [
  { user: { id: "1", username: "me" }, volume: 100, mute: false },
  { user: { id: "4", username: "cat" }, volume: 100, mute: false },
] };
let selected = lobby;
class Client {
  constructor(o) {
    this.options = o;
    const listeners = [];
    this.transport = {
      on: (_, fn) => listeners.push(fn),
      say: (m) => listeners.forEach((fn) => fn(m)),
    };
  }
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
    // Alice says something as soon as someone is listening.
    if (ev === "SPEAKING_START") {
      setTimeout(() => this.transport.say({ cmd: "DISPATCH", evt: ev, data: { user_id: "2" } }), 50);
    }
    // Like real Discord can, it never answers when told to stop for a channel you have left.
    return { unsubscribe: () => { subs.delete(ev); return new Promise(() => {}); } };
  }
  async getVoiceSettings() { return JSON.parse(JSON.stringify(state)); }
  async setVoiceSettings(a) { mock({ setVoiceSettings: a }); }
  async setUserVoiceSettings(id, s) {
    mock({ setUserVoiceSettings: { id, ...s } });
    if (id === "3" && s.volume === 200) selected = games; // the test's cue to move channel
  }
  async request(cmd, args) {
    if (cmd === "GET_SELECTED_VOICE_CHANNEL") return selected;
    mock({ request: cmd, args });
    return {};
  }
  async setActivity() {}
  async destroy() {}
}
module.exports = { Client };
