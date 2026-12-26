//! MixerCraft's own shortcut in the Start menu, for people who want to find it there.
//!
//! It is an ordinary `.lnk` file in the signed-in user's Start menu folder, made through the same
//! Windows interface installers use. Nothing else on the computer is changed, and no script or
//! other program is run to make it.

use std::path::PathBuf;

const FILE: &str = "MixerCraft.lnk";

/// Where the shortcut goes: `…\Start Menu\Programs\MixerCraft.lnk` for this user.
fn place() -> Option<PathBuf> {
    let data = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(data)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join(FILE),
    )
}

/// Whether the shortcut is there now.
pub fn in_start_menu() -> bool {
    place().is_some_and(|p| p.is_file())
}

/// Take the shortcut away.
pub fn remove() -> Result<(), String> {
    match place() {
        Some(file) if file.is_file() => std::fs::remove_file(file).map_err(|e| e.to_string()),
        _ => Ok(()),
    }
}

/// Make the shortcut, or remake it so that it points at this copy of the program.
#[cfg(windows)]
pub fn add() -> Result<(), String> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        IPersistFile,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    let file = place().ok_or("Windows didn't say where your Start menu is")?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let folder = program.parent().ok_or("The program has no folder")?;
    let made = || -> windows::core::Result<()> {
        // SAFETY: the usual COM calls; every string outlives the call that reads it. COM may
        // already be set up on this thread, which is fine.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(program.as_os_str()))?;
            link.SetWorkingDirectory(&HSTRING::from(folder.as_os_str()))?;
            link.SetDescription(&HSTRING::from("MixerCraft"))?;
            link.cast::<IPersistFile>()?
                .Save(&HSTRING::from(file.as_os_str()), true)
        }
    };
    made().map_err(|e| format!("Windows wouldn't make the shortcut. Details: {e}"))
}

/// There is no Start menu to add to away from Windows.
#[cfg(not(windows))]
pub fn add() -> Result<(), String> {
    Err("Shortcuts can only be made on Windows".into())
}
