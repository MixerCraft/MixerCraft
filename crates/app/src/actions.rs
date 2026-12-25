//! Doing things on Windows for spare buttons: key presses (including media keys) and running files.

use mixercraft_core::KeyCombo;

/// Press a key combination: modifiers down, the key down and up, modifiers up.
#[cfg(windows)]
pub fn send_combo(combo: KeyCombo) -> Result<(), String> {
    use mixercraft_core::keys::is_extended;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
    };

    let key = |vk: u16, up: bool| {
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if is_extended(vk) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    };
    let order = combo.press_order();
    let inputs: Vec<INPUT> = order
        .iter()
        .map(|&vk| key(vk, false))
        .chain(order.iter().rev().map(|&vk| key(vk, true)))
        .collect();
    // SAFETY: `inputs` is a valid slice of fully initialised INPUT structs, and the size matches.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("Windows did not accept the key presses (a program running as administrator can block them)".into())
    }
}

/// Keys can only be sent on Windows.
#[cfg(not(windows))]
pub fn send_combo(_combo: KeyCombo) -> Result<(), String> {
    Err("Sending keys is only available on Windows".into())
}

/// Open a file or start a program, the same as double-clicking it. `args` may be empty.
#[cfg(windows)]
pub fn run_file(path: &str, args: &str) -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{HSTRING, PCWSTR, w};

    let file = std::path::Path::new(path);
    if !file.exists() {
        return Err(format!("“{path}” does not exist"));
    }
    let (path_w, args_w) = (HSTRING::from(path), HSTRING::from(args));
    let dir = file.parent().map(|d| HSTRING::from(d.as_os_str()));
    // SAFETY: all strings are NUL-terminated HSTRINGs that outlive the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &path_w,
            if args.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(args_w.as_ptr())
            },
            dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute reports success with a value greater than 32.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!(
            "Couldn't start “{path}” (details: Windows error {})",
            result.0 as isize
        ))
    }
}

/// Files can only be run on Windows.
#[cfg(not(windows))]
pub fn run_file(_path: &str, _args: &str) -> Result<(), String> {
    Err("Running files is only available on Windows".into())
}

/// Every key (and modifier) that is held down right now, as Win32 virtual-key codes, whichever
/// window has the focus. Used by the key recorder, which has to see keys such as Tab, the
/// function keys and the Windows key that the window toolkit keeps for itself.
#[cfg(windows)]
pub fn pressed_keys() -> Vec<u16> {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    // Skip the mouse buttons (0x01..=0x06): clicking "Stop" must not become part of a combination.
    (0x08_u16..=0xFE)
        .filter(|&vk| {
            // The generic Shift/Ctrl/Alt codes duplicate the left/right ones.
            !matches!(vk, 0x10..=0x12)
                // SAFETY: a plain query with a valid key code.
                && unsafe { GetAsyncKeyState(i32::from(vk)) } < 0
        })
        .collect()
}

/// Keys can only be read on Windows.
#[cfg(not(windows))]
pub fn pressed_keys() -> Vec<u16> {
    Vec::new()
}
