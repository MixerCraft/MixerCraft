# Releasing and testing updates

## Publish a release

1. Commit and push your changes to `main`.
2. Optionally add a `## <version>` section to `CHANGELOG.md`. It becomes the text in the update window.
3. On GitHub, open **Actions › Release › Run workflow**, type the version and run it.
4. In GitHub Desktop, click **Fetch origin** and then **Pull origin**. The release saves the new version number
   to `Cargo.toml` and `Cargo.lock`, so do this before your next change.

## Test an update

You need one release to update *from* and a newer one to update *to*.

1. Download the older release and unzip it into its own test folder.
2. Run it, and change something you can check later: a channel name, a button action, a profile of your own.
3. Publish a newer version, for example `0.5.1` after `0.5.0`.
4. In the test copy, open **Settings › General** and click **Check now**.
5. Click **Download and install**. MixerCraft restarts by itself.

Check that:

* the bottom bar shows the new version
* your channel names, button actions and profiles are still there
* plugins start again
* `MixerCraft.exe.old` disappears after a moment

To test **Skip update**, use a fresh copy of the older release, click **Skip update**, and restart it. The window
should stay closed until you click **Check now**.

To run a test again, unzip the older release into a new folder.

Everyone who has MixerCraft is offered each release, so use real version numbers that only go up.

## If an update fails

The window shows the reason and offers **Try again** and the download page. The log is in
`Logs\MixerCraft.log`. The previous files are put back if unpacking fails.
