# Discord

Control Discord's voice settings from your MIDI controller: your microphone level, the volume you hear,
mute, deafen, how Discord picks up your voice, and the volume of every person in your voice channel.
It works in MixerCraft and in MIDI Mixer.

## Setting it up

Discord only lets an application you create yourself control your local Discord client, so you make a small
Discord application once and give its ID and secret to the plugin. It takes about two minutes.

1. Open the [Discord Developer Portal](https://discord.com/developers/applications) and sign in with the Discord account you use every day.
2. Click **New Application**, name it (for example *MixerCraft*), accept the terms and click **Create**.
3. Open **OAuth2** in the left-hand menu.
4. Under **Redirects**, click **Add Redirect**, enter `http://localhost/` and click **Save Changes**.
5. Copy the **Client ID** into this plugin's **Client ID** setting.
6. Click **Reset Secret**, confirm, and paste the new secret into the **Client Secret** setting straight away. Discord shows it only once; if you lose it, reset it again.
7. Keep Discord running and click **Turn on** (or **Reconnect** if the plugin is already on).
8. Discord asks you to authorize the application. Click **Authorize**. This is remembered, so you only do it once.

The **Status** line shows what is happening, from *Waiting for you to authorise in Discord...* to *Connected*.
Inside MixerCraft the plugin also has a **Discord** tab with the same status and live controls.

> These local-control permissions only work for the account that owns the application. Sign in to the
> Developer Portal and to the Discord app with the **same account**. If authorizing reports an error, check that first.

Your Client ID, Client Secret and login stay on your computer, in MixerCraft's own Settings folder. They are never
sent anywhere except to Discord.

## Faders

| Fader | What it does | Its mute button |
| --- | --- | --- |
| **Input device** | Your microphone level | Mutes and unmutes your microphone |
| **Output device** | The volume you hear from others | Deafens and undeafens you |
| **Discord: (name)** | One person's volume, for everyone in your voice channel | Mutes that person for you only |

Person faders appear when you join a voice channel and disappear when you leave, so they show up in the **Assign**
list only while you are in a call. Up to 15 people are listed.

On the **Discord** tab, each person's strip has a small lamp under their name that lights while they speak. Press
**Strips only** at the top right of the group to shrink MixerCraft to just the people in your channel; the other buttons wrap
them onto rows and keep that window on top.

## Buttons

- Toggle mute
- Toggle deafen
- Toggle push-to-talk / voice activity
- Toggle automatic input sensitivity
- Toggle automatic gain control
- Toggle echo cancellation
- Toggle noise reduction
- Toggle QoS high packet priority
- Toggle silence warning

A button lights while its setting is on. Choose them on the **Buttons** page, under **Discord**, like any other action; a single
button can do several things at once.

**Push-to-talk:** choose your push-to-talk key once in Discord (Settings, Voice & Video). The button switches
between that and voice activity, and tells you in the Status line if no key is set.

## Troubleshooting

- **Nothing happens when activated:** read the Status line. A missing Client ID or Client Secret is reported there.
- **Authorize never appears:** Discord must be running and signed in to the account that owns the application.
- **It worked and stopped:** press **Reconnect**. After a Discord update, restart the plugin.
- **No person faders:** you need to be in a voice channel. If you are in one, leave it and join it again. The
  **Log** tab says which channel Discord reports.
- **Voice settings stop following Discord:** Discord locks voice settings while a plugin is controlling them, so changes made in Discord's own settings can be overridden until you press **Reconnect**.
- **Noise reduction keeps turning itself off:** once a plugin has changed a voice setting, Discord keeps separate voice
  settings for it and switches to them when the plugin connects. Set **Noise reduction** on the plugin's **Discord** tab
  to what you want, or turn the plugin off to change the setting in Discord itself.
- **Something else:** the **Log** tab says what went wrong. Set **Detail** to *Detailed* for the technical details.
