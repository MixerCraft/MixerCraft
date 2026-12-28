# Development guide

How MixerCraft is put together and the rules to keep when changing it. See the [README](../README.md) for
building and the source layout, and [RELEASING.md](RELEASING.md) for publishing and testing updates.

## Rules

- Write the name as `MixerCraft`, including in file and folder paths.
- The program is portable: everything it saves stays in folders beside it.
- Never ship credentials. Discord's Client ID and Secret belong in the user's `Settings` folder.
- A release contains only the program and Node.js. Profiles and plugins are not included: they come from the
  store, so updates cannot undo what a user has installed, deleted or changed.
- Profiles stay in MIDI Mixer's format. MixerCraft's own button and fader settings are stored with the settings.
- Buttons, gestures and their behaviour are all chosen by the user.
- Recording captures from the moment it starts.
- Use only the craft-libs crates that are needed.
- Keep it light and quick, with a consistent modern look: use the controls in `crates/app/src/widgets.rs`.
- Comment each file and item so a new reader can follow it.

Tests for particular profiles and plugins live with them, in MixerCraft-Profiles and MixerCraft-Plugins. The tests
here use made-up ones.

## Before committing

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Related repositories

- [MixerCraft-Profiles](https://github.com/MixerCraft/MixerCraft-Profiles): controller profiles
- [MixerCraft-Plugins](https://github.com/MixerCraft/MixerCraft-Plugins): the plugin store
