//! The Windows backend: Core Audio (WASAPI) session and endpoint APIs.
//!
//! Application sessions are read from **every active playback device**, not just the default one:
//! with virtual devices (RØDE Connect, VoiceMeeter, ...) an app is often routed away from the default,
//! and volume/mute then apply to all of an app's sessions wherever they play.
//!
//! Create the backend on the thread that will use it (see `ThreadedBackend`).

use crate::{AudioBackend, AudioError, DeviceInfo, Flow, Peaks, Result, SessionInfo};
use core::ffi::c_void;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, DEVICE_STATE_ACTIVE, ERole, IAudioClient, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    eCapture, eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, PWSTR};

/// The peaks of a meter: left and right, or the one level of a mono source.
///
/// # Safety
/// `meter` must be a live COM interface.
unsafe fn channel_peaks(meter: &IAudioMeterInformation) -> Peaks {
    // SAFETY: the caller guarantees `meter` is live; the buffer outlives the call.
    unsafe {
        let n = meter.GetMeteringChannelCount().unwrap_or(0) as usize;
        if n >= 2 {
            let mut buf = vec![0.0_f32; n];
            if meter.GetChannelsPeakValues(&mut buf).is_ok() {
                return Peaks::stereo(buf[0].clamp(0.0, 1.0), buf[1].clamp(0.0, 1.0));
            }
        }
        let p = meter.GetPeakValue().unwrap_or(0.0).clamp(0.0, 1.0);
        if n == 1 {
            Peaks::mono(p)
        } else {
            Peaks::stereo(p, p)
        }
    }
}

/// Wrap a Windows error.
fn os(e: windows::core::Error) -> AudioError {
    AudioError::Os(e.to_string())
}

/// A silent recording stream that keeps a microphone's level meter alive. Nothing is ever read from it.
struct Keeper {
    client: IAudioClient,
}

impl Drop for Keeper {
    fn drop(&mut self) {
        // SAFETY: stopping a stream this object started.
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

/// The Windows audio backend.
pub struct Wasapi {
    keepers: std::collections::HashMap<String, Option<Keeper>>,
    watched: Vec<String>,
    enumerator: Option<IMMDeviceEnumerator>,
    /// We initialised COM on this thread, so we must uninitialise it (after releasing interfaces).
    com_initialised: bool,
}

impl Drop for Wasapi {
    fn drop(&mut self) {
        // Release every COM interface *before* CoUninitialize, never after.
        self.keepers.clear();
        self.enumerator = None;
        if self.com_initialised {
            // SAFETY: balances the successful CoInitializeEx in `new`, on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

impl Wasapi {
    /// Call on the thread that will use it; the thread must not already be in a single-threaded COM apartment.
    pub fn new() -> Result<Self> {
        // SAFETY: plain COM initialisation. S_OK / S_FALSE both mean "initialised, balance it".
        let com_initialised = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
        // SAFETY: COM is initialised (or already was, in a compatible mode).
        let created: windows::core::Result<IMMDeviceEnumerator> =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) };
        match created {
            Ok(enumerator) => Ok(Self {
                keepers: std::collections::HashMap::new(),
                watched: Vec::new(),
                enumerator: Some(enumerator),
                com_initialised,
            }),
            Err(e) => {
                if com_initialised {
                    // SAFETY: balances the CoInitializeEx above.
                    unsafe { CoUninitialize() };
                }
                Err(os(e))
            }
        }
    }

    /// The Windows object that lists devices.
    fn enumerator(&self) -> &IMMDeviceEnumerator {
        self.enumerator
            .as_ref()
            .expect("enumerator lives until drop")
    }

    /// Look a device up by its Windows id.
    fn device_by_id(&self, id: &str) -> Result<IMMDevice> {
        let wide = to_wide(id);
        // SAFETY: `wide` is NUL-terminated and outlives the call.
        unsafe { self.enumerator().GetDevice(PCWSTR(wide.as_ptr())) }
            .map_err(|_| AudioError::NotFound(id.into()))
    }

    /// Every active playback device.
    fn render_devices(&self) -> Result<Vec<IMMDevice>> {
        let mut out = Vec::new();
        // SAFETY: COM calls on live objects.
        unsafe {
            let list = self
                .enumerator()
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                .map_err(os)?;
            for i in 0..list.GetCount().map_err(os)? {
                if let Ok(d) = list.Item(i) {
                    out.push(d);
                }
            }
        }
        Ok(out)
    }

    /// Calls `f` for every application session on every playback device.
    fn for_each_session<T>(
        &self,
        mut f: impl FnMut(&IAudioSessionControl2, &str, u32) -> Option<T>,
    ) -> Result<Vec<T>> {
        let mut out = Vec::new();
        for device in self.render_devices()? {
            // SAFETY: COM calls on live objects; every interface is released when dropped.
            unsafe {
                // A device that can't give us sessions (disabled mid-scan, driver trouble) is skipped, not fatal.
                let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let Ok(sessions) = manager.GetSessionEnumerator() else {
                    continue;
                };
                for i in 0..sessions.GetCount().unwrap_or(0) {
                    let Ok(control) = sessions.GetSession(i) else {
                        continue;
                    };
                    let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                        continue;
                    };
                    let pid = control2.GetProcessId().unwrap_or(0);
                    let id = if control2.IsSystemSoundsSession() == S_OK {
                        "system sounds".to_string()
                    } else {
                        exe_name(pid)
                    };
                    if let Some(v) = f(&control2, &id, pid) {
                        out.push(v);
                    }
                }
            }
        }
        Ok(out)
    }
}

impl AudioBackend for Wasapi {
    fn sessions(&mut self) -> Result<Vec<SessionInfo>> {
        let all = self.for_each_session(|control, id, pid| {
            // SAFETY: COM calls on a live session control.
            unsafe {
                let volume = control.cast::<ISimpleAudioVolume>().ok()?;
                let peaks = control
                    .cast::<IAudioMeterInformation>()
                    .ok()
                    .map_or_else(Peaks::default, |m| channel_peaks(&m));
                let display = control
                    .GetDisplayName()
                    .ok()
                    .and_then(take_pwstr)
                    .filter(|s| !s.is_empty());
                Some(SessionInfo {
                    id: id.to_string(),
                    name: if id == "system sounds" {
                        "System Sounds".into()
                    } else {
                        display.unwrap_or_else(|| pretty_name(id))
                    },
                    pid,
                    exe_path: exe_path(pid),
                    volume: volume.GetMasterVolume().unwrap_or(1.0),
                    muted: volume.GetMute().map(|b| b.as_bool()).unwrap_or(false),
                    peak: peaks.loudest(),
                    peaks,
                })
            }
        })?;
        // One entry per application, however many devices or sessions it has.
        let mut merged: Vec<SessionInfo> = Vec::new();
        for s in all {
            match merged.iter_mut().find(|m| m.id == s.id) {
                Some(m) => {
                    m.peak = m.peak.max(s.peak);
                    m.peaks = m.peaks.with(s.peaks);
                    m.muted &= s.muted;
                }
                None => merged.push(s),
            }
        }
        Ok(merged)
    }

    fn devices(&mut self) -> Result<Vec<DeviceInfo>> {
        let mut out = Vec::new();
        for (flow, kind) in [(Flow::Output, eRender), (Flow::Input, eCapture)] {
            // SAFETY: COM calls on live objects.
            unsafe {
                let default_id = self
                    .enumerator()
                    .GetDefaultAudioEndpoint(kind, eConsole)
                    .ok()
                    .and_then(|d| d.GetId().ok())
                    .and_then(take_pwstr);
                let list = self
                    .enumerator()
                    .EnumAudioEndpoints(kind, DEVICE_STATE_ACTIVE)
                    .map_err(os)?;
                for i in 0..list.GetCount().map_err(os)? {
                    let Ok(dev) = list.Item(i) else { continue };
                    let Some(id) = dev.GetId().ok().and_then(take_pwstr) else {
                        continue;
                    };
                    let endpoint = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok();
                    out.push(DeviceInfo {
                        name: friendly_name(&dev).unwrap_or_else(|| id.clone()),
                        flow,
                        is_default: default_id.as_deref() == Some(id.as_str()),
                        volume: endpoint
                            .as_ref()
                            .and_then(|e| e.GetMasterVolumeLevelScalar().ok())
                            .unwrap_or(0.0),
                        muted: endpoint
                            .as_ref()
                            .and_then(|e| e.GetMute().ok())
                            .is_some_and(|b| b.as_bool()),
                        id,
                    });
                }
            }
        }
        Ok(out)
    }

    fn watch_inputs(&mut self, ids: &[String]) -> Result<()> {
        // Let go of microphones nobody needs, so Windows' "microphone in use" light goes out.
        self.keepers.retain(|id, _| ids.contains(id));
        let changed = self.watched != ids;
        self.watched = ids.to_vec();
        let mut first_error = None;
        for id in ids {
            // A device that failed is tried again only when the list changes.
            let missing = match self.keepers.get(id) {
                None => true,
                Some(None) => changed,
                Some(Some(_)) => false,
            };
            if !missing {
                continue;
            }
            let made = self.device_by_id(id).and_then(|dev| {
                // SAFETY: COM calls on live objects; the mix format is freed after use.
                unsafe {
                    let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).map_err(os)?;
                    let fmt = client.GetMixFormat().map_err(os)?;
                    let init =
                        client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 10_000_000, 0, fmt, None);
                    CoTaskMemFree(Some(fmt as *const c_void));
                    init.map_err(os)?;
                    client.Start().map_err(os)?;
                    Ok(Keeper { client })
                }
            });
            match made {
                Ok(k) => {
                    self.keepers.insert(id.clone(), Some(k));
                }
                Err(e) => {
                    self.keepers.insert(id.clone(), None);
                    first_error.get_or_insert(e);
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    fn device_peaks(&mut self) -> Result<crate::DevicePeaks> {
        let mut out = Vec::new();
        for kind in [eRender, eCapture] {
            // SAFETY: COM calls on live objects.
            unsafe {
                let Ok(list) = self
                    .enumerator()
                    .EnumAudioEndpoints(kind, DEVICE_STATE_ACTIVE)
                else {
                    continue;
                };
                for i in 0..list.GetCount().unwrap_or(0) {
                    let Ok(dev) = list.Item(i) else { continue };
                    let Some(id) = dev.GetId().ok().and_then(take_pwstr) else {
                        continue;
                    };
                    if let Ok(meter) = dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None) {
                        out.push((id, channel_peaks(&meter)));
                    }
                }
            }
        }
        Ok(out)
    }

    fn set_session_volume(&mut self, id: &str, volume: f32) -> Result<()> {
        let hits = self.for_each_session(|control, sid, _| {
            if sid != id {
                return None;
            }
            // SAFETY: COM call on a live session control.
            unsafe {
                control
                    .cast::<ISimpleAudioVolume>()
                    .ok()?
                    .SetMasterVolume(volume.clamp(0.0, 1.0), std::ptr::null())
                    .ok()
            }
        })?;
        if hits.is_empty() {
            Err(AudioError::NotFound(id.into()))
        } else {
            Ok(())
        }
    }

    fn set_session_mute(&mut self, id: &str, muted: bool) -> Result<()> {
        let hits = self.for_each_session(|control, sid, _| {
            if sid != id {
                return None;
            }
            // SAFETY: COM call on a live session control.
            unsafe {
                control
                    .cast::<ISimpleAudioVolume>()
                    .ok()?
                    .SetMute(muted, std::ptr::null())
                    .ok()
            }
        })?;
        if hits.is_empty() {
            Err(AudioError::NotFound(id.into()))
        } else {
            Ok(())
        }
    }

    fn set_device_volume(&mut self, id: &str, volume: f32) -> Result<()> {
        let dev = self.device_by_id(id)?;
        // SAFETY: COM calls on live objects.
        unsafe {
            let ep: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).map_err(os)?;
            ep.SetMasterVolumeLevelScalar(volume.clamp(0.0, 1.0), std::ptr::null())
                .map_err(os)
        }
    }

    fn set_device_mute(&mut self, id: &str, muted: bool) -> Result<()> {
        let dev = self.device_by_id(id)?;
        // SAFETY: COM calls on live objects.
        unsafe {
            let ep: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).map_err(os)?;
            ep.SetMute(muted, std::ptr::null()).map_err(os)
        }
    }

    fn set_default_device(&mut self, id: &str) -> Result<()> {
        // There is no documented API for this. Every volume tool uses the same undocumented
        // `IPolicyConfig` COM interface.
        // SAFETY: COM calls; the device id is NUL-terminated and outlives the calls.
        unsafe {
            let policy: IPolicyConfig =
                CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL).map_err(os)?;
            let wide = to_wide(id);
            for role in [eConsole, eMultimedia, eCommunications] {
                policy
                    .set_default_endpoint(PCWSTR(wide.as_ptr()), role)
                    .map_err(os)?;
            }
        }
        Ok(())
    }

    fn foreground_app(&mut self) -> Result<Option<String>> {
        // SAFETY: plain Win32 queries.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_invalid() {
                return Ok(None);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == std::process::id() {
                return Ok(None);
            }
            Ok(Some(exe_name(pid)))
        }
    }
}

// ---- IPolicyConfig (undocumented) ----

/// The Windows object that can change the default device.
const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// The COM interface for setting the default device.
#[repr(transparent)]
#[derive(Clone, PartialEq, Eq)]
struct IPolicyConfig(IUnknown);

// SAFETY: the vtable below matches the layout of the Windows 7+ `IPolicyConfig` interface.
unsafe impl Interface for IPolicyConfig {
    type Vtable = IPolicyConfig_Vtbl;
    const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
}

impl IPolicyConfig {
    unsafe fn set_default_endpoint(
        &self,
        device_id: PCWSTR,
        role: ERole,
    ) -> windows::core::Result<()> {
        // SAFETY: caller guarantees `device_id` is a valid NUL-terminated string.
        unsafe {
            (Interface::vtable(self).SetDefaultEndpoint)(Interface::as_raw(self), device_id, role)
                .ok()
        }
    }
}

/// Only the position of each slot matters; the ones we never call take opaque pointers.
#[repr(C)]
#[allow(non_snake_case)]
struct IPolicyConfig_Vtbl {
    base__: IUnknown_Vtbl,
    GetMixFormat: unsafe extern "system" fn(*mut c_void, PCWSTR, *mut c_void) -> HRESULT,
    GetDeviceFormat: unsafe extern "system" fn(*mut c_void, PCWSTR, i32, *mut c_void) -> HRESULT,
    ResetDeviceFormat: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    SetDeviceFormat:
        unsafe extern "system" fn(*mut c_void, PCWSTR, *mut c_void, *mut c_void) -> HRESULT,
    GetProcessingPeriod:
        unsafe extern "system" fn(*mut c_void, PCWSTR, i32, *mut i64, *mut i64) -> HRESULT,
    SetProcessingPeriod: unsafe extern "system" fn(*mut c_void, PCWSTR, *mut i64) -> HRESULT,
    GetShareMode: unsafe extern "system" fn(*mut c_void, PCWSTR, *mut c_void) -> HRESULT,
    SetShareMode: unsafe extern "system" fn(*mut c_void, PCWSTR, *mut c_void) -> HRESULT,
    GetPropertyValue:
        unsafe extern "system" fn(*mut c_void, PCWSTR, *const c_void, *mut c_void) -> HRESULT,
    SetPropertyValue:
        unsafe extern "system" fn(*mut c_void, PCWSTR, *const c_void, *const c_void) -> HRESULT,
    SetDefaultEndpoint: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT,
    SetEndpointVisibility: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT,
}

// ---- helpers ----

/// Text as a NUL-terminated UTF-16 string for Windows.
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Reads a COM-allocated wide string and frees it.
fn take_pwstr(p: PWSTR) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: `p` came from a COM call that transfers ownership of a NUL-terminated string.
    unsafe {
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// The name Windows shows for a device.
fn friendly_name(dev: &IMMDevice) -> Option<String> {
    // SAFETY: COM calls on live objects; the PROPVARIANT is read-only here.
    unsafe {
        let store = dev.OpenPropertyStore(STGM_READ).ok()?;
        let value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        take_pwstr(PropVariantToStringAlloc(&value).ok()?)
    }
}

/// Full path of a process's executable.
fn exe_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    // SAFETY: the handle is closed before returning; the buffer length is passed in/out.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Lower-cased executable file name of a process ("spotify.exe"), or "pid N" if it can't be read.
fn exe_name(pid: u32) -> String {
    if pid == 0 {
        return "system sounds".into();
    }
    match exe_path(pid) {
        Some(path) => path
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&path)
            .to_lowercase(),
        None => format!("pid {pid}"),
    }
}

/// "spotify.exe" -> "Spotify".
fn pretty_name(exe: &str) -> String {
    let stem = exe.strip_suffix(".exe").unwrap_or(exe);
    let mut c = stem.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}
