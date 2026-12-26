//! Monitor brightness, set over DDC/CI: the control channel a desktop monitor offers down its video
//! cable.
//!
//! Talking to a monitor is slow (tens of milliseconds a message), so all of it happens on a thread
//! of its own. The rest of the program only sees the list below, which is updated at once when a
//! fader moves; the thread then sends the newest value and skips the ones it was too slow for.
//!
//! Laptop screens do not speak DDC/CI, so they are not listed.

use std::sync::mpsc::{Receiver, Sender, channel};

/// One monitor whose brightness can be set.
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// Stable for as long as the monitor stays on the same output: `display1`.
    pub id: String,
    /// What the mixer calls it.
    pub name: String,
    /// 0 (darkest) to 1 (brightest).
    pub brightness: f32,
    /// The brightness to go back to, while the monitor is turned down by a mute button.
    before_dimming: Option<f32>,
}

impl Monitor {
    fn new(id: String, name: String, brightness: f32) -> Self {
        Self {
            id,
            name,
            brightness,
            before_dimming: None,
        }
    }

    /// Whether a mute button has turned it down.
    pub fn dimmed(&self) -> bool {
        self.before_dimming.is_some()
    }
}

/// What the program asks of the thread.
enum Request {
    /// Look for monitors again.
    Scan,
    /// Set a monitor's brightness, 0 to 1.
    Set(String, f32),
}

/// The monitors found, and the thread that talks to them.
pub struct Monitors {
    list: Vec<Monitor>,
    requests: Sender<Request>,
    found: Receiver<Vec<Monitor>>,
    last_scan: std::time::Instant,
}

/// Looking again is slow and can make some screens flicker, so it is not done more often than this.
const SCAN_AT_MOST_EVERY: std::time::Duration = std::time::Duration::from_secs(15);

impl Monitors {
    /// Start the thread and have it look for monitors.
    pub fn start() -> Self {
        let (requests, inbox) = channel();
        let (outbox, found) = channel();
        let spawned = std::thread::Builder::new()
            .name("monitors".into())
            .spawn(move || serve(&inbox, &outbox));
        if let Err(e) = spawned {
            crate::log_warn!("Monitor brightness isn't available. Details: {e}");
        }
        let _ = requests.send(Request::Scan);
        Self {
            list: Vec::new(),
            requests,
            found,
            last_scan: std::time::Instant::now(),
        }
    }

    /// Every monitor found.
    pub fn all(&self) -> &[Monitor] {
        &self.list
    }

    /// One monitor by id.
    pub fn get(&self, id: &str) -> Option<&Monitor> {
        self.list.iter().find(|m| m.id == id)
    }

    /// Set a monitor's brightness. A turned-down monitor comes back up.
    pub fn set(&mut self, id: &str, brightness: f32) {
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            m.brightness = brightness.clamp(0.0, 1.0);
            m.before_dimming = None;
            let _ = self.requests.send(Request::Set(m.id.clone(), m.brightness));
        }
    }

    /// Turn a monitor right down, or put it back as it was.
    pub fn set_dimmed(&mut self, id: &str, dim: bool) {
        let Some(m) = self.list.iter_mut().find(|m| m.id == id) else {
            return;
        };
        match (dim, m.before_dimming) {
            (true, None) => {
                m.before_dimming = Some(m.brightness);
                m.brightness = 0.0;
            }
            (false, Some(before)) => {
                m.before_dimming = None;
                m.brightness = before;
            }
            _ => return,
        }
        let _ = self.requests.send(Request::Set(m.id.clone(), m.brightness));
    }

    /// Look for monitors again, if it has not been done recently.
    pub fn rescan(&mut self) {
        if self.last_scan.elapsed() >= SCAN_AT_MOST_EVERY {
            self.last_scan = std::time::Instant::now();
            let _ = self.requests.send(Request::Scan);
        }
    }

    /// Take in what the thread has found. Call once a frame.
    pub fn poll(&mut self) {
        while let Ok(mut list) = self.found.try_recv() {
            // A monitor that is turned down stays turned down across a new look.
            for m in &mut list {
                if let Some(old) = self.get(&m.id) {
                    m.before_dimming = old.before_dimming;
                }
            }
            self.list = list;
        }
    }
}

/// The thread: wait for requests, keep only the newest value for each monitor, and carry them out.
/// It ends when the program drops [`Monitors`].
fn serve(inbox: &Receiver<Request>, outbox: &Sender<Vec<Monitor>>) {
    let mut screens = platform::Screens::new();
    while let Ok(first) = inbox.recv() {
        let mut scan = false;
        let mut set: Vec<(String, f32)> = Vec::new();
        for request in std::iter::once(first).chain(inbox.try_iter()) {
            match request {
                Request::Scan => scan = true,
                Request::Set(id, value) => {
                    set.retain(|(other, _)| *other != id);
                    set.push((id, value));
                }
            }
        }
        if scan {
            let list = screens
                .scan()
                .into_iter()
                .map(|(id, name, value)| Monitor::new(id, name, value))
                .collect();
            if outbox.send(list).is_err() {
                return;
            }
        }
        for (id, value) in set {
            screens.set(&id, value);
        }
    }
}

#[cfg(windows)]
mod platform {
    use windows::Win32::Devices::Display::{
        DestroyPhysicalMonitor, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
        GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
    };
    use windows::Win32::Foundation::{HANDLE, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
    };
    use windows::core::BOOL;

    /// An open monitor and the range of brightness values it accepts.
    struct Screen {
        id: String,
        handle: HANDLE,
        min: u32,
        max: u32,
    }

    /// The monitors held open. Their handles are given back when this is dropped.
    #[derive(Default)]
    pub struct Screens(Vec<Screen>);

    impl Screens {
        pub fn new() -> Self {
            Self::default()
        }

        /// Close what was open, then list `(id, name, brightness)` for each monitor that answers.
        pub fn scan(&mut self) -> Vec<(String, String, f32)> {
            self.close();
            let mut outputs: Vec<HMONITOR> = Vec::new();
            // SAFETY: the callback only pushes into `outputs`, which outlives the call.
            let _ = unsafe {
                EnumDisplayMonitors(
                    None,
                    None,
                    Some(collect),
                    LPARAM(std::ptr::from_mut(&mut outputs) as isize),
                )
            };
            let mut found = Vec::new();
            for output in outputs {
                self.open(output, &mut found);
            }
            found.sort_by(|a, b| a.0.cmp(&b.0));
            found
        }

        /// Open the monitor or monitors shown by one Windows display output.
        fn open(&mut self, output: HMONITOR, found: &mut Vec<(String, String, f32)>) {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            // SAFETY: `info` is large enough for the size it declares.
            let known = unsafe {
                GetMonitorInfoW(output, std::ptr::from_mut(&mut info).cast::<MONITORINFO>())
            };
            if !known.as_bool() {
                return;
            }
            // The output's name is like `\\.\DISPLAY2`.
            let end = info.szDevice.iter().position(|c| *c == 0).unwrap_or(0);
            let device = String::from_utf16_lossy(&info.szDevice[..end]);
            let number = device.trim_start_matches(|c: char| !c.is_ascii_digit());

            let mut count = 0u32;
            // SAFETY: `count` receives the number of physical monitors.
            if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(output, &mut count) }.is_err() {
                return;
            }
            let mut physical = vec![PHYSICAL_MONITOR::default(); count as usize];
            // SAFETY: the slice has room for the number Windows just reported.
            if unsafe { GetPhysicalMonitorsFromHMONITOR(output, &mut physical) }.is_err() {
                return;
            }
            for (index, monitor) in physical.iter().enumerate() {
                let handle = monitor.hPhysicalMonitor;
                let (mut min, mut now, mut max) = (0u32, 0u32, 0u32);
                // SAFETY: the handle is open and the three values are ours.
                let answered =
                    unsafe { GetMonitorBrightness(handle, &mut min, &mut now, &mut max) } != 0;
                if !answered || max <= min {
                    // No DDC/CI (or a laptop panel): give the handle straight back.
                    // SAFETY: opened above and not kept.
                    let _ = unsafe { DestroyPhysicalMonitor(handle) };
                    continue;
                }
                let (id, name) = if index == 0 {
                    (format!("display{number}"), format!("Monitor {number}"))
                } else {
                    let part = index + 1;
                    (
                        format!("display{number}.{part}"),
                        format!("Monitor {number} ({part})"),
                    )
                };
                let value = now.saturating_sub(min) as f32 / (max - min) as f32;
                found.push((id.clone(), name, value.clamp(0.0, 1.0)));
                self.0.push(Screen {
                    id,
                    handle,
                    min,
                    max,
                });
            }
        }

        /// Set one monitor, 0 to 1.
        pub fn set(&mut self, id: &str, value: f32) {
            let Some(s) = self.0.iter().find(|s| s.id == id) else {
                return;
            };
            let raw = s.min + (value * (s.max - s.min) as f32).round() as u32;
            // SAFETY: the handle stays open while the screen is in the list.
            if unsafe { SetMonitorBrightness(s.handle, raw) } == 0 {
                crate::log_warn!("A monitor didn't accept a new brightness ({id})");
            }
        }

        fn close(&mut self) {
            for s in self.0.drain(..) {
                // SAFETY: each handle was opened by `open` and is closed once.
                let _ = unsafe { DestroyPhysicalMonitor(s.handle) };
            }
        }
    }

    impl Drop for Screens {
        fn drop(&mut self) {
            self.close();
        }
    }

    /// Called by Windows once for each display output.
    unsafe extern "system" fn collect(
        output: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // SAFETY: `data` is the vector passed to `EnumDisplayMonitors` by `scan`.
        let outputs = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
        outputs.push(output);
        true.into()
    }
}

/// A stand-in with one monitor, for building and testing away from Windows.
#[cfg(not(windows))]
mod platform {
    pub struct Screens;

    impl Screens {
        pub fn new() -> Self {
            Self
        }

        pub fn scan(&mut self) -> Vec<(String, String, f32)> {
            vec![("display1".into(), "Monitor 1".into(), 0.7)]
        }

        pub fn set(&mut self, _: &str, _: f32) {}
    }
}
