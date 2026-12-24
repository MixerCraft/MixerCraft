// A plugin written exactly as a MIDI Mixer plugin author would write it, using the real
// `midi-mixer-plugin` library from npm. If this works, real plugins work.
const { Assignment, ButtonType } = require("midi-mixer-plugin");

log.info("hello from fixture");

const foo = new Assignment("foo", { name: "Foo" });
foo.volume = 0.5;
foo.muted = true;
foo.running = true;

foo.on("volumeChanged", (v) => { foo.name = "Vol " + v.toFixed(2); });
foo.on("mutePressed", () => { foo.muted = !foo.muted; });

const go = new ButtonType("go", { name: "Go" });
go.on("pressed", () => { go.active = true; });

$MM.getSettings().then((s) => $MM.setSettingsStatus("status", "got " + s.address));
$MM.onSettingsButtonPress("reconnect", () => $MM.showNotification("reconnecting"));
console.log("plain console output is captured too");
