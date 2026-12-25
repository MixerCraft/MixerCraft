//! Crash handling and the MIDI probe. The logs themselves live in `logger`.
//!
//! * A panic hook and (on Windows) an unhandled-exception filter write a crash report to
//!   `Logs\MixerCraft-crash.log` before the process dies (an access violation is `0xc0000005`).
//! * `MIXERCRAFT_SAFE=1` starts with the mock audio backend, no MIDI scanning and no plugins, to
//!   bisect a crash.

/// Start logging and record crashes (with a message box on Windows).
pub fn init(logs_dir: &std::path::Path) {
    crate::logger::init(logs_dir);
    std::panic::set_hook(Box::new(|info| {
        let report = format!(
            "PANIC: {info}\n{}",
            std::backtrace::Backtrace::force_capture()
        );
        crate::logger::crash(&report);
        eprintln!("{report}");
        // Only the main thread: a failed background task must not pop up a modal box.
        if std::thread::current().name() == Some("main") {
            let log = crate::logger::path(crate::logger::Which::Crash).map_or(String::new(), |p| {
                format!("\n\nFull details: {}", p.display())
            });
            show_error_box(&format!(
                "MixerCraft ran into a problem and has to close.\n\nStart it again. If it keeps happening, send the crash log to the developer.{log}"
            ));
        }
    }));
    #[cfg(windows)]
    install_crash_filter();
    crate::log_info!("Safe mode: {}", if safe_mode() { "on" } else { "off" });
}

/// A step of starting up (an information-level log line).
pub fn step(msg: &str) {
    crate::log_info!("{msg}");
}

/// Safe mode (`MIXERCRAFT_SAFE=1`) runs without audio, MIDI, plugins or icons, to isolate a fault.
pub fn safe_mode() -> bool {
    std::env::var("MIXERCRAFT_SAFE").is_ok_and(|v| !v.is_empty() && v != "0")
}

/// Log hardware faults, which never reach Rust's panic handler.
#[cfg(windows)]
fn install_crash_filter() {
    use windows::Win32::System::Diagnostics::Debug::{
        EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
    };

    unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
        // SAFETY: Windows passes a valid EXCEPTION_POINTERS to the filter.
        let (code, addr, detail) = unsafe {
            info.as_ref()
                .and_then(|i| i.ExceptionRecord.as_ref())
                .map(|r| {
                    (
                        r.ExceptionCode.0,
                        r.ExceptionAddress as usize,
                        (r.ExceptionInformation[0], r.ExceptionInformation[1]),
                    )
                })
                .unwrap_or((0, 0, (0, 0)))
        };
        // For an access violation: information[0] is 0=read / 1=write / 8=execute, [1] the address touched.
        crate::logger::crash(&format!(
            "exception {code:#x} at {addr:#x} (access kind {}, target {:#x})\n{}",
            detail.0,
            detail.1,
            std::backtrace::Backtrace::force_capture()
        ));
        0 // EXCEPTION_CONTINUE_SEARCH: let Windows terminate the process as usual
    }
    // SAFETY: installs a process-wide filter once, at startup.
    unsafe {
        SetUnhandledExceptionFilter(Some(filter));
    }
}

/// What Windows itself says about MIDI devices, asked two independent ways, so "my device isn't
/// found" can be traced to the device, the driver, the API, or this app.
#[derive(Clone, Debug)]
pub struct MidiProbe {
    /// The classic WinMM API (what `midir`, MIDIMaster and most tools use).
    pub winmm_inputs: Vec<String>,
    pub winmm_outputs: Vec<String>,
    /// The newer WinRT API (Windows.Devices.Midi), which can see devices WinMM does not.
    pub winrt_inputs: Result<Vec<String>, String>,
    pub winrt_outputs: Result<Vec<String>, String>,
}

impl Default for MidiProbe {
    fn default() -> Self {
        Self {
            winmm_inputs: Vec::new(),
            winmm_outputs: Vec::new(),
            winrt_inputs: Ok(Vec::new()),
            winrt_outputs: Ok(Vec::new()),
        }
    }
}

impl MidiProbe {
    /// A plain-language reading of the probe.
    pub fn verdict(&self) -> String {
        let winrt = self.winrt_inputs.as_ref().map_or(0, Vec::len);
        match (self.winmm_inputs.len(), winrt) {
            (0, 0) => "Windows lists no MIDI input devices at all. Check the USB cable and port, that the device is powered, and that no other program (MIDI Mixer, MIDIMaster, a DAW) has taken it over; try unplugging and replugging it.".into(),
            (0, _) => "Windows shows the device through its newer MIDI API but not the classic one MixerCraft currently uses. Please report this: it means MixerCraft needs to use the newer API.".into(),
            (n, _) => format!("Windows lists {n} MIDI input device(s). If your device is among them, MixerCraft should see it."),
        }
    }
}

/// Ask Windows which MIDI devices it can see, for the Diagnostics tab.
#[cfg(windows)]
pub fn probe_midi() -> MidiProbe {
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Devices::Midi::{MidiInPort, MidiOutPort};
    use windows::Win32::Media::Audio::{
        MIDIINCAPSW, MIDIOUTCAPSW, midiInGetDevCapsW, midiInGetNumDevs, midiOutGetDevCapsW,
        midiOutGetNumDevs,
    };
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    /// Turn a fixed-size Windows string into a `String`.
    fn name(wide: &[u16]) -> String {
        String::from_utf16_lossy(wide)
            .trim_end_matches('\0')
            .to_string()
    }

    // SAFETY: plain WinMM queries into correctly sized, zero-initialised structs.
    let (winmm_inputs, winmm_outputs) = unsafe {
        let ins = (0..midiInGetNumDevs())
            .filter_map(|i| {
                let mut caps = MIDIINCAPSW::default();
                (midiInGetDevCapsW(
                    i as usize,
                    &mut caps,
                    std::mem::size_of::<MIDIINCAPSW>() as u32,
                ) == 0)
                    .then(|| {
                        let wide = caps.szPname; // copy out of the packed struct before borrowing
                        name(&wide)
                    })
            })
            .collect();
        let outs = (0..midiOutGetNumDevs())
            .filter_map(|i| {
                let mut caps = MIDIOUTCAPSW::default();
                (midiOutGetDevCapsW(
                    i as usize,
                    &mut caps,
                    std::mem::size_of::<MIDIOUTCAPSW>() as u32,
                ) == 0)
                    .then(|| {
                        let wide = caps.szPname; // copy out of the packed struct before borrowing
                        name(&wide)
                    })
            })
            .collect();
        (ins, outs)
    };

    // SAFETY: this thread is dedicated to the probe, so initialising COM here is self-contained.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let winrt =
        |selector: windows::core::Result<windows::core::HSTRING>| -> Result<Vec<String>, String> {
            let selector = selector.map_err(|e| e.to_string())?;
            let found = DeviceInformation::FindAllAsyncAqsFilter(&selector)
                .and_then(|op| op.join())
                .map_err(|e| e.to_string())?;
            Ok(found
                .into_iter()
                .filter_map(|d| d.Name().ok())
                .map(|n| n.to_string())
                .collect())
        };
    MidiProbe {
        winmm_inputs,
        winmm_outputs,
        winrt_inputs: winrt(MidiInPort::GetDeviceSelector()),
        winrt_outputs: winrt(MidiOutPort::GetDeviceSelector()),
    }
}

/// Other platforms have no Windows MIDI information to report.
#[cfg(not(windows))]
pub fn probe_midi() -> MidiProbe {
    MidiProbe {
        winrt_inputs: Err("not Windows".into()),
        winrt_outputs: Err("not Windows".into()),
        ..MidiProbe::default()
    }
}

/// Run the probe on its own thread (WinRT calls block), logging the answer to the startup log.
pub fn probe_midi_async(slot: std::sync::Arc<std::sync::Mutex<Option<MidiProbe>>>) {
    let _ = std::thread::Builder::new()
        .name("mixercraft-midi-probe".into())
        .spawn(move || {
            let probe = probe_midi();
            step(&format!(
                "MIDI check. Details: winmm in={:?} out={:?}; winrt in={:?} out={:?}",
                probe.winmm_inputs, probe.winmm_outputs, probe.winrt_inputs, probe.winrt_outputs
            ));
            if let Ok(mut s) = slot.lock() {
                *s = Some(probe);
            }
        });
}

/// A native error box, so a crash is visible even without a console (release builds have none).
#[cfg(windows)]
fn show_error_box(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::{HSTRING, w};
    // SAFETY: both strings outlive the call; a null owner window is allowed.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("MixerCraft stopped"),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Other platforms rely on the log and the console.
#[cfg(not(windows))]
fn show_error_box(_text: &str) {}
