"use strict";
/**
 * Everything the plugin does, with its dependencies passed in so it can be tested against a pretend
 * Discord. `index.js` wires in the real ones.
 */

const SCOPES = ["rpc", "rpc.activities.write", "rpc.voice.read", "rpc.voice.write"];
const MAX_PEOPLE = 15;
const CLIENT_ID_PRESENCE = "802892683936268328";
/** How often to ask Discord which voice channel you are in, in case it did not say. */
const CHANNEL_POLL_MS = 3000;
/** How long to wait before trying again after Discord closes. */
const RECONNECT_MS = 10_000;
/** How long to wait for Discord to answer before asking again. */
const ANSWER_MS = 10_000;
const NOT_RUNNING = "Disconnected; couldn't find Discord running";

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

/** Give up on a request Discord never answers, so that it cannot hold up everything after it. */
function answered(request) {
  let timer;
  const late = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error("Discord did not answer")), ANSWER_MS);
  });
  return Promise.race([request, late]).finally(() => clearTimeout(timer));
}

/** Stop announcements without waiting: Discord may never reply, for a channel you have left. */
const stopListening = (sub) => void Promise.resolve(sub.unsubscribe()).catch(() => {});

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
    this.talking = new Set(); // ids of the people speaking right now
    this.channel = null; // { id, name }
    this.selected = null; // the id of the channel Discord last said you chose
    this.told = null; // the last answer about your channel that went in the log
    this.subs = [];
    this.me = null;
    this.timer = null;
    this.poll = null;
    this.asking = null; // the channel check under way, if any
    this.askAgain = false;
    this.muting = Promise.resolve(); // mute requests, waiting their turn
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
      const keep = this.status;
      this.report(keep, err);
      await this.disconnect(/^(Disconnected|Authorisation)/.test(keep) ? keep : "Disconnected");
    }
  }

  /** Say in plain words why connecting failed, once, with the technical details under it. */
  report(status, err) {
    const why = status === NOT_RUNNING
      ? "Couldn't connect to Discord. Check that the Discord app is running, then press Reconnect."
      : /^Authorisation/.test(status)
        ? "Couldn't log in to Discord: authorisation was declined or failed. Press Reconnect to try again."
        : "Couldn't connect to Discord.";
    // Retries while Discord is closed would otherwise say the same thing every few seconds.
    if (why === this.reported) return;
    this.reported = why;
    console.error(`${why}\nDetails: ${err?.stack ?? err}`);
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
      this.setStatus(NOT_RUNNING);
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
        this.setStatus("Authorisation was declined or failed; press Reconnect to try again.");
        throw err;
      }
      if (!rpc.accessToken) throw new Error("Logged in, but no access token was returned");
      this.store.set(rpc.accessToken);
    }
    this.me = rpc.user?.id ?? null;
    rpc.on?.("disconnected", () => {
      if (this.rpc === rpc) void this.lost().catch(console.error);
    });

    this.setStatus("Syncing voice settings...");
    await rpc.subscribe("VOICE_SETTINGS_UPDATE", (data) => this.sync(data));
    this.settings = await rpc.getVoiceSettings();
    this.makeControls();
    await this.sync(this.settings);
    this.setStatus("Connected");
    this.reported = null;
    this.timer = setInterval(() => void this.sync().catch(() => {}), 30_000);

    // Voice channel (for per-person faders). Optional: failing here never takes the rest down.
    // Discord's announcements are used to react at once, but they can be missed (the library files
    // them under a key that Discord's messages may not match), so the channel is also checked often.
    rpc.transport?.on?.("message", (m) => {
      if (m?.cmd !== "DISPATCH") return;
      if (m.evt === "VOICE_CHANNEL_SELECT") this.selected = m.data?.channel_id ?? null;
      if (/^VOICE_(CHANNEL|STATE)_/.test(m.evt)) void this.checkChannel();
      if (/^SPEAKING_(START|STOP)$/.test(m.evt)) this.speaking(m.data?.user_id, m.evt === "SPEAKING_START");
    });
    this.poll = setInterval(() => void this.checkChannel(), CHANNEL_POLL_MS);
    try {
      await answered(rpc.subscribe("VOICE_CHANNEL_SELECT", () => void this.checkChannel()));
    } catch (err) {
      console.warn("Discord won't announce channel changes:", err?.message ?? err);
    }
    await this.checkChannel();
  }

  /** Discord closed or restarted: drop everything it gave us, and keep trying to get back. */
  async lost() {
    await this.disconnect("Discord closed; waiting for it to come back");
    this.retryLater();
  }

  retryLater() {
    clearTimeout(this.retry);
    this.retry = setTimeout(async () => {
      await this.connect().catch(console.error);
      // Only when Discord is not there yet. A refused login must not ask again and again.
      if (this.status === NOT_RUNNING) this.retryLater();
    }, RECONNECT_MS);
  }

  async disconnect(status = "Disconnected") {
    if (this.timer) clearInterval(this.timer);
    if (this.poll) clearInterval(this.poll);
    clearTimeout(this.retry);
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
    // Discord sends no sound levels, so no meters. No Solo on these two either: hearing only your
    // microphone would deafen you.
    if (typeof this.mixercraft?.stripStyle === "function") {
      this.mixercraft.stripStyle("inputVolume", { meter: false, solo: false });
      this.mixercraft.stripStyle("outputVolume", { meter: false, solo: false });
    }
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

  /** Ask Discord where you are and bring the people's faders up to date. One check at a time. */
  checkChannel() {
    if (this.asking) {
      this.askAgain = true;
      return this.asking;
    }
    const rpc = this.rpc;
    if (!rpc) return Promise.resolve();
    const check = async () => {
      do {
        this.askAgain = false;
        const channel = await this.currentChannel(rpc);
        if (this.rpc !== rpc) return; // disconnected while waiting
        this.note(channel);
        this.showChannel(channel);
      } while (this.askAgain && this.rpc === rpc);
    };
    const asking = check()
      .catch((err) => console.warn("Per-person volume is unavailable:", err?.message ?? err))
      .finally(() => { if (this.asking === asking) this.asking = null; });
    this.asking = asking;
    return asking;
  }

  /**
   * The voice channel you are in, or null. Discord sometimes answers "none" for a channel you are
   * in, so the channel it last said you chose is then asked for by name, and used if you are in it.
   */
  async currentChannel(rpc) {
    const channel = await answered(rpc.request("GET_SELECTED_VOICE_CHANNEL"));
    if (channel?.id || !this.selected) return channel;
    const chosen = await answered(rpc.request("GET_CHANNEL", { channel_id: this.selected }));
    return chosen?.voice_states?.some((vs) => vs?.user?.id === this.me) ? chosen : null;
  }

  /** Put Discord's answer in the plugin's log, only when it differs from the last one. */
  note(channel) {
    const text = channel?.id
      ? `Voice channel: ${channel.name || "unnamed"}, ${channel.voice_states?.length ?? 0} people`
      : "Discord says you are not in a voice channel";
    if (text === this.told) return;
    this.told = text;
    console.log(text);
  }

  showChannel(channel) {
    const id = channel?.id ?? null;
    let changed = false;
    if (id !== (this.channel?.id ?? null)) {
      const old = this.subs;
      this.subs = [];
      for (const p of this.people.values()) p.assignment.remove();
      this.people.clear();
      this.channel = id ? { id, name: "" } : null;
      changed = true;
      old.forEach(stopListening);
      if (id) void this.watch(id);
    }
    if (!this.channel) {
      if (changed) this.draw();
      return;
    }
    const name = channel.name || "Voice channel";
    changed = changed || name !== this.channel.name;
    this.channel.name = name;
    const states = channel.voice_states ?? [];
    const here = new Set(states.map((vs) => vs?.user?.id));
    for (const [userId, p] of this.people) {
      if (here.has(userId)) continue;
      p.assignment.remove();
      this.people.delete(userId);
      this.talking.delete(userId);
      changed = true;
    }
    for (const vs of states) changed = this.personUpdate(vs) || changed;
    if (changed) this.draw();
  }

  /** Ask Discord to announce people joining, leaving and changing in a channel. */
  async watch(id) {
    const rpc = this.rpc, channel = this.channel;
    const events = ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE"];
    // Who is speaking only shows as a lamp, which needs a MixerCraft that has them.
    if (typeof this.mixercraft?.lamp === "function") events.push("SPEAKING_START", "SPEAKING_STOP");
    for (const ev of events) {
      try {
        const changed = ev.startsWith("VOICE_") ? () => void this.checkChannel() : () => {};
        const sub = await answered(rpc.subscribe(ev, { channel_id: id }, changed));
        // You may have moved on, or disconnected, while waiting.
        if (this.channel !== channel) return stopListening(sub);
        this.subs.push(sub);
      } catch (err) {
        if (this.channel !== channel) return;
        console.warn("Discord won't announce", ev, err?.message ?? err);
      }
    }
  }

  /** Light or put out the lamp on someone's strip. */
  speaking(id, on) {
    if (on) this.talking.add(id);
    else this.talking.delete(id);
    if (this.people.has(id)) this.mixercraft?.lamp?.("user:" + id, on);
  }

  /** Add or update one person. Returns true when something visible changed. */
  personUpdate(vs) {
    const id = vs?.user?.id;
    if (!id || id === this.me) return false;
    const name = vs.nick || vs.user.global_name || vs.user.username || id;
    const volume = vs.volume ?? 100;
    let p = this.people.get(id);
    // While your own mute or unmute is on its way, what Discord last reported is out of date.
    const mute = p?.pending ? p.mute : Boolean(vs.mute);
    const added = !p;
    if (added) {
      if (this.people.size >= MAX_PEOPLE) return false;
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
      if (typeof this.mixercraft?.stripStyle === "function") {
        this.mixercraft.stripStyle("user:" + id, { meter: false });
      }
      this.mixercraft?.lamp?.("user:" + id, this.talking.has(id));
      // Older versions of MixerCraft, and MIDI Mixer, list everything together.
      if (typeof this.mixercraft?.group === "function") {
        this.mixercraft.group("user:" + id, ["People in voice"], name);
      }
    }
    if (!added && p.name === name && p.volume === volume && p.mute === mute) return false;
    Object.assign(p, { name, volume, mute });
    p.assignment.volume = clamp01(volume / 200);
    p.assignment.muted = mute;
    return true;
  }

  /**
   * Mute or unmute one person for you. Solo presses this for everyone at once, and Discord loses
   * requests that arrive together, so they are sent one at a time. The strip changes at once, so a
   * second press is the opposite of the first even before Discord has answered.
   */
  togglePersonMute(id) {
    const p = this.people.get(id);
    if (!p) return Promise.resolve();
    const rpc = this.rpc;
    const mute = !p.mute;
    const show = (value) => {
      p.mute = value;
      p.assignment.muted = value;
      this.draw();
    };
    p.pending = (p.pending ?? 0) + 1;
    show(mute);
    const sent = this.muting.then(async () => {
      if (this.rpc !== rpc) return; // disconnected while waiting
      try {
        await answered(rpc.setUserVoiceSettings(id, { mute }));
      } catch (err) {
        if (p.pending === 1) show(!mute);
        throw err;
      } finally {
        p.pending -= 1;
      }
    });
    this.muting = sent.catch(() => {}); // one failure must not stop the rest
    return sent;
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
          : [
              ui.text("Join a voice channel and everyone in it gets a volume fader here, and on the Assign tab.", { style: "muted" }),
              ui.text("Already in one? Leave it and join again.", { style: "muted" }),
            ],
        { id: "people" }));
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
