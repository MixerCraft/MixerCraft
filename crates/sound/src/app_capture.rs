//! Recording one application's sound only (Windows "process loopback", Windows 10 2004 and later).

use crate::device::Sink;
use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
    IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
    IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{BLOB, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{IUnknown, Interface, Ref, implement};

/// Sample rate of captured app audio.
pub const RATE: u32 = 48_000;
/// Captured app audio is stereo.
pub const CHANNELS: u16 = 2;

/// Stops the capture thread when dropped.
pub struct AppCapture {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for AppCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Start capturing what one app plays.
pub fn start(exe: &str, sink: Sink) -> Result<AppCapture, String> {
    let pid = root_process(exe).ok_or_else(|| format!("{exe} isn't running"))?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let (ready_tx, ready_rx) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("MixerCraft-app-capture".into())
        .spawn(move || run(pid, sink, &flag, &ready_tx))
        .map_err(|e| format!("Can't start recording (details: {e})"))?;
    let capture = AppCapture {
        stop,
        thread: Some(thread),
    };
    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(capture),
        Ok(Err(e)) => Err(format!(
            "Can't record {exe}. Recording one app needs Windows 10 version 2004 or later (details: {e})"
        )),
        Err(_) => Err(format!("Can't record {exe}: Windows did not answer")),
    }
}

/// The top process of the app: browsers and Discord play sound from child processes, and capturing
/// the top one takes in the whole family.
fn root_process(exe: &str) -> Option<u32> {
    let mut found: Vec<(u32, u32)> = Vec::new();
    // SAFETY: the snapshot handle is closed below; the entry's size is set as the API requires.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            if String::from_utf16_lossy(&e.szExeFile[..len]).eq_ignore_ascii_case(exe) {
                found.push((e.th32ProcessID, e.th32ParentProcessID));
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    let children = |id: u32| found.iter().filter(|p| p.1 == id).count();
    found
        .iter()
        .filter(|p| !found.iter().any(|q| q.0 == p.1))
        .max_by_key(|p| children(p.0))
        .map(|p| p.0)
}

/// Signals that Windows has finished opening the capture.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(
        &self,
        _operation: Ref<'_, IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// The capture thread.
fn run(pid: u32, mut sink: Sink, stop: &AtomicBool, ready: &mpsc::Sender<Result<(), String>>) {
    // SAFETY: COM is initialised for this thread and released after everything using it is dropped.
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED);
        match open(pid) {
            Ok((client, capture, event)) => {
                let _ = ready.send(Ok(()));
                pump(&capture, event, &mut sink, stop);
                let _ = client.Stop();
                let _ = CloseHandle(event);
            }
            Err(e) => {
                let _ = ready.send(Err(e.message()));
            }
        }
        if com.is_ok() {
            CoUninitialize();
        }
    }
}

/// # Safety
/// COM must be initialised on the calling thread.
unsafe fn open(pid: u32) -> windows::core::Result<(IAudioClient, IAudioCaptureClient, HANDLE)> {
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    // The variant only borrows `params`, so it must never be cleared (which would free the blob).
    let mut variant = ManuallyDrop::new(PROPVARIANT::default());
    // SAFETY: writing the vt and matching blob member of a zeroed PROPVARIANT; `params` outlives
    // the activation, which is waited for below.
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB {
            cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
            pBlobData: (&raw mut params).cast(),
        };
    }
    let (tx, rx) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Done(tx).into();
    let format = WAVEFORMATEX {
        wFormatTag: 3, // 32-bit float
        nChannels: CHANNELS,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 8,
        nBlockAlign: 8,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    // SAFETY: all pointers are to live locals; the result is read only after completion.
    unsafe {
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*variant),
            &handler,
        )?;
        let _ = rx.recv_timeout(Duration::from_secs(4));
        let mut result = windows::core::HRESULT(0);
        let mut unknown: Option<IUnknown> = None;
        operation.GetActivateResult(&mut result, &mut unknown)?;
        result.ok()?;
        let client: IAudioClient = unknown
            .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?
            .cast()?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            2_000_000, // 200 ms
            0,
            &format,
            None,
        )?;
        let event = CreateEventW(None, false, false, None)?;
        client.SetEventHandle(event)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok((client, capture, event))
    }
}

/// # Safety
/// `capture` must belong to a started client that signals `event`.
unsafe fn pump(capture: &IAudioCaptureClient, event: HANDLE, sink: &mut Sink, stop: &AtomicBool) {
    let mut silence = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        // SAFETY: the buffer returned is `frames` stereo floats and is released before the next call.
        unsafe {
            WaitForSingleObject(event, 100);
            while capture.GetNextPacketSize().is_ok_and(|n| n > 0) {
                let mut data = std::ptr::null_mut::<u8>();
                let (mut frames, mut flags) = (0_u32, 0_u32);
                if capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                    .is_err()
                {
                    break;
                }
                let len = frames as usize * usize::from(CHANNELS);
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    silence.clear();
                    silence.resize(len, 0.0);
                    sink(&silence);
                } else {
                    // Copied out byte-wise, so no alignment is assumed.
                    let bytes = std::slice::from_raw_parts(data, len * 4);
                    let samples: Vec<f32> = bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| f32::from_le_bytes(*b))
                        .collect();
                    sink(&samples);
                }
                let _ = capture.ReleaseBuffer(frames);
            }
        }
    }
}
