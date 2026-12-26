//! The programs that have a window on the desktop, and bringing one of them to the front.

/// A program with at least one window.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    /// Its file name in lower case, such as `obs64.exe`. This is what a button step stores.
    pub exe: String,
    /// The full path, for its icon.
    pub path: Option<String>,
    /// The title of its front window.
    pub title: String,
}

/// Every program with a window, one entry each, sorted by file name.
pub fn programs() -> Vec<Program> {
    let mut list: Vec<Program> = Vec::new();
    for window in platform::windows() {
        // Windows come front first, so the first title seen is the front one.
        if !list.iter().any(|p| p.exe == window.program.exe) {
            list.push(window.program);
        }
    }
    list.sort_by(|a, b| a.exe.cmp(&b.exe));
    list
}

/// Bring a program's window to the front. When one of its windows is already in front, the next
/// one is shown, so pressing again steps through them.
pub fn show(exe: &str) -> Result<(), String> {
    let windows: Vec<platform::Window> = platform::windows()
        .into_iter()
        .filter(|w| w.program.exe == exe)
        .collect();
    let Some(front) = windows.first() else {
        let name = exe.trim_end_matches(".exe");
        return Err(format!("{name} has no window open to switch to"));
    };
    let target = match windows.last() {
        Some(last) if platform::is_in_front(front) => last,
        _ => front,
    };
    platform::bring_forward(target)
}

#[cfg(windows)]
mod platform {
    use super::Program;
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
        VK_MENU,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GetForegroundWindow, GetWindow, GetWindowLongPtrW,
        GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE,
        SetForegroundWindow, ShowWindow, WS_EX_TOOLWINDOW,
    };
    use windows::core::{BOOL, PWSTR};

    /// One window, with the program it belongs to.
    pub struct Window {
        handle: HWND,
        pub program: Program,
    }

    /// The windows a person would call "open", front to back: what the taskbar would list.
    pub fn windows() -> Vec<Window> {
        let mut handles: Vec<HWND> = Vec::new();
        // SAFETY: the callback only pushes into `handles`, which outlives the call.
        let _ = unsafe {
            EnumWindows(
                Some(collect),
                LPARAM(std::ptr::from_mut(&mut handles) as isize),
            )
        };
        handles.into_iter().filter_map(describe).collect()
    }

    /// Skip hidden, helper and nameless windows; describe the rest.
    fn describe(handle: HWND) -> Option<Window> {
        // SAFETY: plain queries about a window; each tolerates a window that has since closed.
        unsafe {
            if !IsWindowVisible(handle).as_bool() {
                return None;
            }
            // Dialogs belong to another window, and tool windows are not listed by Windows either.
            if GetWindow(handle, GW_OWNER).is_ok_and(|owner| !owner.is_invalid())
                || GetWindowLongPtrW(handle, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
            {
                return None;
            }
            // A "cloaked" window is visible in name only (another virtual desktop, or asleep).
            let mut cloaked = 0u32;
            let asked = DwmGetWindowAttribute(
                handle,
                DWMWA_CLOAKED,
                std::ptr::from_mut(&mut cloaked).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            if asked.is_ok() && cloaked != 0 {
                return None;
            }
            let mut title = [0u16; 256];
            let length = GetWindowTextW(handle, &mut title);
            if length <= 0 {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(handle, Some(&mut pid));
            if pid == std::process::id() {
                return None;
            }
            let path = program_path(pid)?;
            let exe = path.rsplit(['\\', '/']).next()?.to_lowercase();
            Some(Window {
                handle,
                program: Program {
                    exe,
                    path: Some(path),
                    title: String::from_utf16_lossy(&title[..length as usize]),
                },
            })
        }
    }

    /// The full path of a process's program file, if Windows lets us ask.
    fn program_path(pid: u32) -> Option<String> {
        // SAFETY: the handle is closed before returning; the buffer length is passed with it.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buffer = [0u16; 1024];
            let mut length = buffer.len() as u32;
            let read = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut length,
            );
            let _ = CloseHandle(process);
            read.ok()?;
            Some(String::from_utf16_lossy(&buffer[..length as usize]))
        }
    }

    pub fn is_in_front(window: &Window) -> bool {
        // SAFETY: a plain query.
        unsafe { GetForegroundWindow() == window.handle }
    }

    /// Show a window, un-minimising it if need be.
    pub fn bring_forward(window: &Window) -> Result<(), String> {
        let alt = |flags: KEYBD_EVENT_FLAGS| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_MENU,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        // SAFETY: the window handle may be stale, which these calls report rather than crash on.
        unsafe {
            if IsIconic(window.handle).as_bool() {
                let _ = ShowWindow(window.handle, SW_RESTORE);
            }
            // Windows only lets a program in the background change the front window just after
            // input of its own, so tap Alt (which by itself does nothing) first.
            SendInput(
                &[alt(KEYBD_EVENT_FLAGS(0)), alt(KEYEVENTF_KEYUP)],
                std::mem::size_of::<INPUT>() as i32,
            );
            if SetForegroundWindow(window.handle).as_bool() {
                Ok(())
            } else {
                Err("Windows wouldn't bring that window to the front".into())
            }
        }
    }

    /// Called by Windows once for each top-level window, front to back.
    unsafe extern "system" fn collect(handle: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the vector passed to `EnumWindows` by `windows`.
        let handles = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
        handles.push(handle);
        true.into()
    }
}

/// Made-up windows, for building and testing away from Windows.
#[cfg(not(windows))]
mod platform {
    use super::Program;

    pub struct Window {
        pub program: Program,
    }

    pub fn windows() -> Vec<Window> {
        [
            ("chrome.exe", "Google Chrome"),
            ("discord.exe", "Discord"),
            ("obs64.exe", "OBS Studio"),
        ]
        .into_iter()
        .map(|(exe, title)| Window {
            program: Program {
                exe: exe.into(),
                path: None,
                title: title.into(),
            },
        })
        .collect()
    }

    pub fn is_in_front(_: &Window) -> bool {
        false
    }

    pub fn bring_forward(_: &Window) -> Result<(), String> {
        Ok(())
    }
}
