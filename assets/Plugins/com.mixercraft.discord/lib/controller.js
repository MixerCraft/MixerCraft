"use strict";
/**
 * Everything the plugin does, with its dependencies passed in so it can be tested against a pretend
 * Discord. `index.js` wires in the real ones.
 */

const SCOPES = ["rpc", "rpc.activities.write", "rpc.voice.read", "rpc.voice.write"];
const MAX_PEOPLE = 15;
const CLIENT_ID_PRESENCE = "802892683936268328";

/** Toggles Discord exposes as plain booleans: [id, button label, voice-settings key]. */
const TOGGLES = [
  ["toggleAutomaticGainControl", "Toggle automatic gain control", "automaticGainControl"],
  ["toggleEchoCancellation", "Toggle echo cancellation", "echoCancellation"],
  ["toggleNoiseSuppression", "Toggle noise reduction", "noiseSuppression"],
  ["toggleQos", "Toggle QoS high packet priority", "qos"],
  ["toggleSilenceWarning", "Toggle silence warning", "silenceWarning"],
];

const snake = (k) => k.replace(/[A-Z]/g, (c) => "_" + c.toLowerCase());
const pick = (o, k) => Boolean(o?.[k] ?? o?.[snake(k)]);
const clamp01 = (n) => Math.min(1, Math.max(0, Number(n) || 0));

class Controller {
  /**
   * @param {object} deps
   * @param {object} deps.RPC        the `discord-rpc` module
   * @param {object} deps.mm         `{ ButtonType, Assignment, $MM }`
   * @param {object} deps.store      `{ get(), set(token), clear() }` for the login token
   * @param {object} [deps.mixercraft] the MixerCraft screens API, when running under MixerCraft
   */
  constructor({ RPC, mm, store, mixercraft }) {
    this.RPC = RPC;
    this.mm = mm;
    this.store = store;
    this.mixercraft = mixercraft || null;
    this.status = "Disconnected";
    this.reset();
    if (this.mixercraft) {
      this.screen = this.mixercraft.screen("discord", { title: "Discord" });
      this.screen.onEvent((id, value) => this.onScreenEvent(id, value));
    }
  }

  reset() {
    this.rpc = null;
    this.presence = null;
    this.settings = null; // the last voice settings from Discord
    this.buttons = {};
    this.faders = {};
    this.people = new Map(); // user id -> { assignment, name, volume, mute }
    this.channel = null; // { id, name }
    this.subs = [];
    this.me = null;
    this.timer = null;
  }

  setStatus(text) {
    this.status = text;
    this.mm.$MM.setSettingsStatus("status", text);
    this.draw();
  }

  // ---- connection ---------------------------------------------------------------------------

  async connect() {
    await this.disconnect();
    this.setStatus("Getting plugin settings...");
    const settings = await this.mm.$MM.getSettings();
    const { clientId, clientSecret } = settings;
    // A blank presence setting means presence SHOULD happen.
    if (!settings.presence) this.connectPresence().catch((e) => console.warn("presence:", e?.message));

    if (!clientId || typeof clientId !== "string" || !clientSecret || typeof clientSecret !== "string") {
      return this.setStatus("Enter your Client ID and Client Secret in this plugin's settings.");
    }
    this.rpc = new this.RPC.Client({ transport: "ipc" });
    try {
      await this.bootstrap(clientId.trim(), clientSecret.trim());
    } catch (err) {
      console.error(err);
      const keep = this.status;
      await this.disconnect(/^(Disconnected|Authorisation)/.test(keep) ? keep : "Disconnected");
    }
  }

  async connectPresence() {
    this.presence = new this.RPC.Client({ transport: "ipc" });
    await this.presence.connect(CLIENT_ID_PRESENCE);
    await this.presence.setActivity({
      details: "Controlling volumes",
      state: "Using MIDI",
      largeImageKey: "logo",
      largeImageText: "MixerCraft",
    });
  }

  async bootstrap(clientId, clientSecret) {
    const rpc = this.rpc;
    this.setStatus("Connecting to Discord...");
    try {
      await rpc.connect(clientId);
    } catch (err) {
      this.setStatus("Disconnected; couldn't find Discord running");
      throw err;
    }

    let token = null;
    try { token = this.store.get(); } catch { /* unreadable store: authorise again */ }
    if (token && typeof token === "string") {
      this.setStatus("Logging in with existing credentials...");
      try {
        await rpc.login({ clientId, accessToken: token, scopes: SCOPES });
      } catch {
        console.warn("The saved login no longer works; asking Discord again");
        this.store.clear();
      }
    }
    if (!rpc.application) {
      this.setStatus("Waiting for you to authorise in Discord...");
      try {
        await rpc.login({ clientId, clientSecret, scopes: SCOPES, redirectUri: "http://localhost/" });
      } catch (err) {
        console.error(err);
        this.setStatus("Authorisation was declined or failed; press Reconnect to try again.");
        throw err;
      }
      if (!rpc.accessToken) throw new Error("Logged in, but no access token was returned");
      this.store.set(rpc.accessToken);
    }
    this.me = rpc.user?.id ?? null;

    this.setStatus("Syncing voice settings...");
    await rpc.subscribe("VOICE_SETTINGS_UPDATE", (data) => this.sync(data));
    this.settings = await rpc.getVoiceSettings();
    this.makeControls();
    await this.sync(this.settings);
    this.setStatus("Connected");
    this.timer = setInterval(() => void this.sync().catch(() => {}), 30_000);

    // Voice channel (for per-person faders). Optional: failing here never takes the rest down.
    try {
      await rpc.subscribe("VOICE_CHANNEL_SELECT", (d) => void this.joinChannel(d?.channel_id).catch(console.error));
      const current = await rpc.request("GET_SELECTED_VOICE_CHANNEL");
      await this.joinChannel(current?.id);
    } catch (err) {
      console.warn("Per-person volume is unavailable:", err?.message ?? err);
    }
  }

  async disconnect(status = "Disconnected") {
    if (this.timer) clearInterval(this.timer);
    const { rpc, presence } = this;
    for (const b of Object.values(this.buttons)) b.remove();
    for (const f of Object.values(this.faders)) f.remove();
    for (const p of this.people.values()) p.assignment.remove();
    this.reset();
    await Promise.allSettled([rpc?.destroy(), presence?.destroy()]);
    this.setStatus(status);
  }

  // ---- controls -----------------------------------------------------------------------------

  makeControls() {
    const { ButtonType, Assignment } = this.mm;
    const button = (id, name, onPress) => {
      this.buttons[id] = new ButtonType(id, { name, active: false }).on("pressed", () => {
        void Promise.resolve(onPress()).catch((e) => console.error(id, e?.message ?? e));
      });
    };
    button("toggleMute", "Toggle mute", () => this.toggleMute());
    button("toggleDeafen", "Toggle deafen", () => this.toggleDeafen());
    for (const [id, name, key] of TOGGLES) button(id, name, () => this.toggleSetting(key));
    button("togglePushToTalk", "Toggle push-to-talk / voice activity", () => this.togglePushToTalk());
    button("toggleAutoThreshold", "Toggle automatic input sensitivity", () => this.toggleAutoThreshold());

    this.faders.inputVolume = new Assignment("inputVolume", { name: "Input device", throttle: 150 })
      .on("mutePressed", () => void this.toggleMute().catch(console.error))
      .on("volumeChanged", (level) => {
        this.faders.inputVolume.volume = level;
        void this.rpc?.setVoiceSettings({ input: { volume: level * 100 } }).catch(console.error);
      });
    this.faders.outputVolume = new Assignment("outputVolume", { name: "Output device", throttle: 150 })
      .on("mutePressed", () => void this.toggleDeafen().catch(console.error))
      .on("volumeChanged", (level) => {
        this.faders.outputVolume.volume = level;
        void this.rpc?.setVoiceSettings({ output: { volume: level * 200 } }).catch(console.error);
      });
  }

  async toggleMute() {
    const s = this.settings || {};
    const muted = !(s.mute || s.deaf);
    // Unmuting while deafened also undeafens, as Discord's own button does.
    await this.rpc.setVoiceSettings(muted ? { mute: true } : { mute: false, deaf: false });
  }

  async toggleDeafen() {
    await this.rpc.setVoiceSettings({ deaf: !this.settings?.deaf });
  }

  async toggleSetting(key) {
    await this.rpc.setVoiceSettings({ [key]: !pick(this.settings, key) });
  }

  /** Discord's input mode. (The discord-rpc library sends this field under the wrong name, so the
   *  request is made directly.) */
  async setMode(change) {
    const m = this.settings?.mode || {};
    await this.rpc.request("SET_VOICE_SETTINGS", {
      mode: {
        type: m.type,
        auto_threshold: m.autoThreshold,
        threshold: m.threshold,
        shortcut: m.shortcut,
        delay: m.delay,
        ...change,
      },
    });
  }

  async togglePushToTalk() {
    const m = this.settings?.mode || {};
    if (m.type === "PUSH_TO_TALK") return this.setMode({ type: "VOICE_ACTIVITY" });
    if (!Array.isArray(m.shortcut) || m.shortcut.length === 0) {
      this.setStatus("Connected. Set a push-to-talk key in Discord (Voice & Video) first.");
      return;
    }
    return this.setMode({ type: "PUSH_TO_TALK" });
  }

  async toggleAutoThreshold() {
    await this.setMode({ auto_threshold: !this.settings?.mode?.autoThreshold });
  }

  // ---- state from Discord -------------------------------------------------------------------

  async sync(settings) {
    if (!this.rpc) return;
    this.settings = settings ?? (await this.rpc.getVoiceSettings());
    const s = this.settings;
    const mute = Boolean(s.mute), deaf = Boolean(s.deaf);
    const set = (id, v) => { if (this.buttons[id]) this.buttons[id].active = Boolean(v); };
    set("toggleMute", mute || deaf);
    set("toggleDeafen", deaf);
    for (const [id, , key] of TOGGLES) set(id, pick(s, key));
    set("togglePushToTalk", s.mode?.type === "PUSH_TO_TALK");
    set("toggleAutoThreshold", s.mode?.autoThreshold);
    const inp = this.faders.inputVolume, out = this.faders.outputVolume;
    if (inp) {
      inp.muted = mute || deaf;
      if (s.input?.volume != null) inp.volume = clamp01(s.input.volume / 100);
    }
    if (out) {
      out.muted = deaf;
      if (s.output?.volume != null) out.volume = clamp01(s.output.volume / 200);
    }
    this.draw();
  }

  // ---- people in the voice channel ----------------------------------------------------------

  async joinChannel(id) {
    await Promise.allSettled(this.subs.map((s) => s.unsubscribe()));
    this.subs = [];
    for (const p of this.people.values()) p.assignment.remove();
    this.people.clear();
    this.channel = null;
    if (!id) return this.draw();

    const channel = await this.rpc.getChannel(id);
    this.channel = { id, name: channel?.name || "Voice channel" };
    for (const vs of channel?.voice_states ?? []) this.personUpdate(vs);
    for (const ev of ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE"]) {
      this.subs.push(await this.rpc.subscribe(ev, { channel_id: id }, (vs) => this.personUpdate(vs)));
    }
    this.subs.push(await this.rpc.subscribe("VOICE_STATE_DELETE", { channel_id: id }, (vs) => this.personLeft(vs)));
    this.draw();
  }

  personUpdate(vs) {
    const id = vs?.user?.id;
    if (!id || id === this.me) return;
    const name = vs.nick || vs.user.global_name || vs.user.username || id;
    const volume = vs.volume ?? 100;
    const mute = Boolean(vs.mute);
    let p = this.people.get(id);
    if (!p) {
      if (this.people.size >= MAX_PEOPLE) return;
      const assignment = new this.mm.Assignment("user:" + id, { name: "Discord: " + name, throttle: 150 })
        .on("volumeChanged", (level) => {
          assignment.volume = level;
          const q = this.people.get(id);
          if (q) q.volume = level * 200;
          void this.rpc?.setUserVoiceSettings(id, { volume: Math.round(level * 200) }).catch(console.error);
          this.draw();
        })
        .on("mutePressed", () => void this.togglePersonMute(id).catch(console.error));
      p = { assignment, name, volume, mute };
      this.people.set(id, p);
      // Older versions of MixerCraft, and MIDI Mixer, list everything together.
      if (typeof this.mixercraft?.group === "function") {
        this.mixercraft.group("user:" + id, ["People in voice"], name);
      }
    }
    Object.assign(p, { name, volume, mute });
    p.assignment.volume = clamp01(volume / 200);
    p.assignment.muted = mute;
    this.draw();
  }

  personLeft(vs) {
    const id = vs?.user?.id;
    const p = this.people.get(id);
    if (!p) return;
    p.assignment.remove();
    this.people.delete(id);
    this.draw();
  }

  async togglePersonMute(id) {
    const p = this.people.get(id);
    if (p) await this.rpc.setUserVoiceSettings(id, { mute: !p.mute });
  }

  // ---- the plugin's own screen (MixerCraft only) --------------------------------------------

  draw() {
    if (!this.screen) return;
    const { ui } = this.mixercraft;
    const s = this.settings;
    const connected = Boolean(this.rpc && s);
    const children = [
      ui.text(this.status, { style: connected ? "good" : "muted" }),
      ui.button("reconnect", connected ? "Reconnect" : "Connect"),
    ];
    // Newer versions of MixerCraft draw channels as mixer strips; older ones get sliders.
    const strips = typeof ui.strip === "function";
    if (connected) {
      children.push(
        ui.section("Voice", [
          ui.toggle("mute", "Mute microphone", Boolean(s.mute || s.deaf)),
          ui.toggle("deaf", "Deafen (mute incoming audio)", Boolean(s.deaf)),
          ...(strips
            ? [ui.row([
                ui.strip("inputVolume", "Microphone"),
                ui.strip("outputVolume", "Incoming", { max: 200 }),
              ], { wrap: true })]
            : [
                ui.slider("input", "Microphone level", clamp01((s.input?.volume ?? 100) / 100), { percent: true }),
                ui.slider("output", "Incoming volume", clamp01((s.output?.volume ?? 100) / 200), { percent: true }),
              ]),
        ]),
        ui.section("Input mode", [
          ui.toggle("ptt", "Push-to-talk (off is voice activity)", s.mode?.type === "PUSH_TO_TALK"),
          ui.toggle("autoThreshold", "Automatic input sensitivity", Boolean(s.mode?.autoThreshold)),
        ]),
        ui.section("Processing", TOGGLES.map(([id, name, key]) =>
          ui.toggle(id, name.replace(/^Toggle /, "").replace(/^./, (c) => c.toUpperCase()), pick(s, key)))),
      );
      const people = [...this.people.entries()];
      children.push(ui.section(this.channel ? `In ${this.channel.name}` : "Voice channel",
        this.channel
          ? (people.length
              ? strips
                ? [ui.row(people.map(([id, p]) => ui.strip("user:" + id, p.name, { max: 200 })), { wrap: true })]
                : people.map(([id, p]) => ui.row([
                  ui.toggle("pm:" + id, "Mute " + p.name, p.mute),
                  ui.slider("pv:" + id, "", clamp01(p.volume / 200), { percent: true }),
                ]))
              : [ui.text("Nobody else is here.", { style: "muted" })])
          : [ui.text("Join a voice channel and everyone in it gets a volume fader here, and on the Assign tab.", { style: "muted" })]));
    }
    this.screen.show(ui.column(children));
  }

  onScreenEvent(id, value) {
    const run = (p) => void Promise.resolve(p).catch((e) => console.error(id, e?.message ?? e));
    if (id === "reconnect") return run(this.connect());
    if (!this.rpc || !this.settings) return;
    switch (id) {
      case "mute": return run(this.rpc.setVoiceSettings(value ? { mute: true } : { mute: false, deaf: false }));
      case "deaf": return run(this.rpc.setVoiceSettings({ deaf: Boolean(value) }));
      case "input": return run(this.rpc.setVoiceSettings({ input: { volume: clamp01(value) * 100 } }));
      case "output": return run(this.rpc.setVoiceSettings({ output: { volume: clamp01(value) * 200 } }));
      case "ptt": return run(this.setMode({ type: value ? "PUSH_TO_TALK" : "VOICE_ACTIVITY" }));
      case "autoThreshold": return run(this.setMode({ auto_threshold: Boolean(value) }));
    }
    const toggle = TOGGLES.find(([tid]) => tid === id);
    if (toggle) return run(this.rpc.setVoiceSettings({ [toggle[2]]: Boolean(value) }));
    if (id.startsWith("pm:")) return run(this.rpc.setUserVoiceSettings(id.slice(3), { mute: Boolean(value) }));
    if (id.startsWith("pv:")) {
      return run(this.rpc.setUserVoiceSettings(id.slice(3), { volume: Math.round(clamp01(value) * 200) }));
    }
  }
}

module.exports = { Controller, SCOPES, TOGGLES, MAX_PEOPLE };
