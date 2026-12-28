# Changelog

## 0.9.7

* Fixed: after one slow answer from Windows audio (waking from sleep, or plugging in a device), MixerCraft could stop
  controlling volumes and seeing new apps until it was restarted. It now recovers by itself.
* The download is smaller: it holds only MixerCraft and Node.js.

## 0.9.6

* The download no longer contains profiles or plugins. Install the ones you want from the **Store** page. Anything
  you already have stays as it is.
* With no plugins installed, the **Plugins** page offers the plugin store or a file to install. With no profile, the
  **Buttons** page offers the same choices as the Mixer.
* **Profiles** has moved down the side bar, between **Plugins** and **Store**.
* **Settings › General › Solo** chooses what a second **Solo** does: move the solo to it, or add it to what you are
  hearing. Anything you had muted yourself stays muted afterwards.
* Fixed: pressing Solo on a second plugin channel now mutes the others.
* Discord plugin 1.2.5: when **Solo** mutes several people, there is a short pause between each, and any mute Discord
  misses is sent again.

## 0.9.5

* Discord plugin 1.2.4: **Solo** on a person mutes everyone else in the voice channel, not just one of them.

## 0.9.4

* Discord plugin 1.2.3: if Discord says you are in no voice channel, the channel you last joined is asked for
  directly, so joining it again brings up its faders.
* The Discord plugin's log says which voice channel Discord reports, and how many people are in it.
* Every plugin's **Log** tab shows the date and time of each line, and keeps earlier lines after a restart, so it
  matches the log file.

## 0.9.3

* A light's **Temp**, **Hue** and **Sat** knobs turn in finer steps, and show their value the whole time you scroll or
  drag them.
* Faders and knobs that belong to a plugin no longer jump back while you turn them.

## 0.9.2

* The mouse wheel moves a fader when the pointer is directly over it, as it does a knob. This works on the mixer, on
  plugin pages and in the pop-out windows, at every size.
* Turning the wheel over a knob no longer scrolls the page as well.

## 0.9.1

* **Avoid volume jumps** and **Wrap channels onto rows** are now buttons beside the profile name on the Mixer
  page. Each button's picture shows the current setting.
* **Strips only** has the wrap button too, and resizes the window to suit.
* A mono source, such as a mono microphone or a plugin's level, has a single level meter in the middle of its strip.
* Each person in your Discord voice channel has a small lamp on their strip that lights while they speak (Discord
  1.2.2). Any plugin can use these lamps.
* A group of strips on a plugin's page, such as the people in your Discord channel, can be popped out into a small
  window with the **Strips only** button at its top right. It can be pinned on top, like the mixer's. This works for
  every plugin with strips on its page.
* Discord 1.2.2 no longer misses news from Discord when a lot arrives at once.
* Symbols in plugin names that the fonts can't draw show as a look-alike, such as a middle dot, or are left out
  instead of showing as empty boxes.

## 0.9.0

* A size slider at the bottom right of the **Mixer** page makes the strips bigger or smaller, from 50 % to 200 %.
  Pinching on a touch screen, or Ctrl and the mouse wheel, does the same.
* **Strips only** shrinks the window to just the channels, for a corner of the screen or a separate touch screen.
  The button beside the strips brings the full window back.
* A pin under that button keeps the strips in front of other windows. The full window is never held on top.
* The **Run** job on the **Groups** tab is now called **Make default**, with an explanation of what it does.
* Program icons and the speaker icon stay sharp at every strip size.
* Every plugin's **Log** tab can be switched off or set from **Errors** to **Everything**, starting at **Information**.
  **Copy all**, **Open log** and **Show in folder** make it easy to pass on, and passwords are blanked out. Each log is
  also kept in the **Logs** folder.
* Discord 1.2.1 says in plain words why it couldn't connect.
* A plugin's warnings are logged as warnings rather than errors. OBS Studio 1.0.2, Key Lights 1.2.2 and Philips Hue 1.1.2 log their problems as
  warnings.
* The controller's rings, motor faders and mute lights show a closed app's volume and mute, and follow any change you
  make while it is closed. **Set volume** and **Mute** button steps work on a closed app's channel too.

## 0.8.2

* The Behringer X-TOUCH MINI profile lists its spare buttons as MC, Blank, Rewind, Fast-forward, Loop, Stop, Play,
  Record.

## 0.8.1

* **Edit order** on the **Buttons** page: drag your buttons into the order you want, or move them with the arrows.
* The step list keeps sound, screens and plugins apart. **Mute**, **Set volume** and **Solo** list apps and audio
  devices, monitors are under **Screens**, and everything from a plugin is under the plugin's own name.
* Lights are no longer offered for muting. **Solo** on a light, room or zone turns the other ones off and back on
  again. Key Lights 1.2.1 and Philips Hue 1.1.1 leave "all lights" out of it.
* A button can hold as many steps from a plugin as you like, such as one for each light.
* Lists and columns fit the window and scroll, with a little room above the status bar.
* A plugin channel that is on a fader is no longer also listed under **Not available now**.

## 0.8.0

* **Solo** button on every sound channel: hear only that one, press again to bring the others back. It lights up while
  it is on.
* The light at the top of a channel is dark unless the channel is in use: it has nothing assigned, its app is closed,
  it is switched off, or another channel is soloed. **Active Channel** and **Soloed channel** colours are under
  **Settings › General › Mixer colours**.
* Each scribble strip can have its own colour.
* A closed app's channel keeps its volume and mute, can still be changed, and applies them when the app comes back.
* Plugins can choose what their channels' strips have: level meter, Solo, and a mute, power or dim button. A plugin's
  own strips gain Solo and the same light along the top as the Mixer page. Discord plugin 1.2.0 uses this so that Solo
  can't deafen you. Plugin authors: see `stripStyle` in the plugin guides.
* Monitor channels have a flat dim button, and no level meter or gain.
* Plainer wording throughout, for example **Avoid volume jumps**, **App in use**, **Troubleshooting**, **Detect** and
  clearer names for the fader curves.

## 0.7.0

* **Monitor brightness** on a fader, knob or button, for monitors that support DDC/CI.
* New button steps: **Solo** (hear one thing, press again to bring the rest back) and **Switch to window**.
* Select the version number for an **About** panel with the release date and links to report a problem, the website and our Discord.
* **Add to Start menu** under **Settings › General**.
* The **Buttons** page is now a list of your buttons, with a screen for each one: add steps from a searchable chooser, reorder them, test them one at a time or all together, and give the button your own name.
* New button steps: mute or unmute, and set the volume of, any app, device or plugin channel; switch profile; and wait before the next step.
* Renaming a profile keeps its gestures, button and fader settings, channel names, locks and gain.

## 0.6.4

* **Use without MIDI** on the warning shown when no controller is found, to use the mixer and plugins on screen. A controller still connects when you plug it in, and the choice can be changed under **Settings › General**.

## 0.6.3

* Discord plugin 1.1.2: the people faders no longer get stuck when you change voice channel.

## 0.6.2

* Emoji, symbols and other scripts in names from plugins, apps and devices show instead of empty boxes.
* Discord plugin 1.1.1: the people faders follow you to another voice channel, and the plugin reconnects after Discord restarts.

## 0.6.1

* The list of channel targets and button actions returns to its full height after going back from a short sub-menu.
* A plugin's **Settings** tab lists its settings in the plugin's own order, not alphabetically.

## 0.6.0

* In the lists where you choose what a channel or button does, each plugin is one row that opens its own menu, with
  **Back** and search. A list opens where your current choice is.
* Plugin pages can show channels as mixer strips, with fader, level meter and mute button. Lights get their knobs and
  bulb.
* A new **OBS Studio** plugin in the plugin store.
* **Restart plugin now** appears on a plugin's **Settings** tab after you change a setting.
* A plugin channel with `|` in its name is saved correctly.
* The coloured dots on a profile's **Controls** list, the arrows in **Diagnostics** and nested bullets in plugin
  information pages show properly instead of as empty boxes.

## 0.5.8

* Error messages are in plain words, such as **Couldn't reach GitHub**. The technical details are in the log.
* The version number is in the bottom-right corner.

## 0.5.7

* MixerCraft no longer runs other Windows tools to set **Start with Windows** or to open web links, which
  antivirus programs can mistake for harmful behaviour.
* MixerCraft.exe carries more details about itself in its file properties.

## 0.5.6

* A channel that controls a light has a centred slider, no meter or gain, and **Temp**, **Hue** and **Sat** knobs.
* The **M** button is now a speaker, crossed out while muted. On a light it is a bulb that shows on or off.
* A profile can give gain, temperature, hue and saturation their own faders or knobs, on its **Groups** tab.
* **Delete…** on the Plugins page removes a plugin once it is deactivated.

## 0.5.5

* The plugin store shows each plugin's icon.
* The update window shows what's new with proper formatting.

## 0.5.4

* **Start minimised** now works: the window stays in the tray, or on the taskbar, when MixerCraft starts.
* Updating no longer brings back preset profiles or plugins you have deleted, and never replaces a newer plugin
  with an older one.

## 0.5.3

* The profile **Lights** tab sets what "Profile default" does: what rings and meters show, and when button lights are on.

## 0.5.2

* A plugin now always receives the position a knob or fader stops at.
* A plugin button can take a number that you type on the button, such as how far to change a light.
* On/off settings on plugin screens are switches.
* MixerCraft looks for newer versions of your plugins when it starts and offers to install them.
* New **Check for updates** button on the Plugins page.
* Updating a plugin that is running stops it first, then starts it again.

## 0.5.1

* Click a profile to view and edit it without loading it. Press **Load** to use it.
* Presets can be edited.
* New **Lights** tab for a profile's default lights.
* A channel's settings window follows the size of the program window and stays the same size on every tab.
* Profile headers show a green lamp when loaded and a gold one for presets, like the Mute and Lock buttons.

## 0.5.0

First public release.

- Mixer for apps, devices and plugin controls, with level meters, gain, lock, lights and motor faders
- Button actions and configurable press and hold gestures
- Soundboard, live recording and virtual microphone routing
- MIDI Mixer profile and plugin support, with a built-in store and a Discord plugin
- On-screen display, scribble strips, themes and system tray
- Automatic update check
