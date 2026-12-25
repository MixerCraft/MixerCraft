//! The sound card side: opening an output stream that plays a [`Mixer`], and a recording stream.
//! Real on Windows (WASAPI through cpal); elsewhere a silent stand-in so the rest can be tested.

use crate::mixer::Mixer;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// An open playback device and the mixer feeding it.
pub struct Output {
    pub mixer: Arc<Mutex<Mixer>>,
    pub rate: u32,
    _stream: Stream,
}

/// Receives captured audio, interleaved, in the format [`Capture`] reports.
pub type Sink = Box<dyn FnMut(&[f32]) + Send>;

/// What to listen to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Mic(String),
    Output(String),
    App(String),
}

/// A running capture; dropping it stops it.
pub struct Capture {
    pub rate: u32,
    pub channels: u16,
    _stream: CaptureStream,
}

/// The recording stops by itself after this long, so a stuck button can't fill the disk.
const MAX_RECORD_SECONDS: f32 = 600.0;

/// A recording in progress, written to a file as it goes.
pub struct Recorder {
    capture: Capture,
    tx: std::sync::mpsc::Sender<Vec<f32>>,
    clock: Arc<Mutex<(crate::live::Timeline, std::time::Instant)>>,
    writer: std::thread::JoinHandle<Result<(PathBuf, f32), String>>,
}

impl Recorder {
    /// Starts recording `source` into `path` (which keeps its old contents until this one is finished).
    pub fn start(source: &Source, path: PathBuf) -> Result<Self, String> {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<f32>>();
        let feed = tx.clone();
        // The rate isn't known until the capture is open, so the clock is set just after.
        let clock = Arc::new(Mutex::new((
            crate::live::Timeline::new(0),
            std::time::Instant::now(),
        )));
        let shared = Arc::clone(&clock);
        let channels = Arc::new(std::sync::atomic::AtomicU16::new(0));
        let ch = Arc::clone(&channels);
        let capture = start_capture(
            source,
            Box::new(move |data: &[f32]| {
                let n = usize::from(ch.load(std::sync::atomic::Ordering::Acquire));
                if n == 0 {
                    return;
                }
                if let Ok(mut c) = shared.lock() {
                    let elapsed = c.1.elapsed().as_secs_f64();
                    let gap = c.0.gap(elapsed, (data.len() / n) as u64);
                    if gap > 0 {
                        let _ = feed.send(vec![0.0; gap as usize * n]);
                    }
                }
                let _ = feed.send(data.to_vec());
            }),
        )?;
        if let Ok(mut c) = clock.lock() {
            *c = (
                crate::live::Timeline::new(capture.rate),
                std::time::Instant::now(),
            );
        }
        channels.store(capture.channels, std::sync::atomic::Ordering::Release);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("Can't create the recordings folder (details: {e})"))?;
        }
        let (rate, n) = (capture.rate, capture.channels);
        let writer = std::thread::Builder::new()
            .name("MixerCraft-record".into())
            .spawn(move || write_wav_from(rx, path, rate, n))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            capture,
            tx,
            clock,
            writer,
        })
    }

    /// Stops recording and finishes the file; returns where it went and how long it is.
    pub fn finish(self) -> Result<(PathBuf, f32), String> {
        let Recorder {
            capture,
            tx,
            clock,
            writer,
        } = self;
        // Silence at the end (the source went quiet) still counts.
        if let Ok(mut c) = clock.lock() {
            let elapsed = c.1.elapsed().as_secs_f64();
            let gap = c.0.gap(elapsed, 0);
            if gap > 0 {
                let _ = tx.send(vec![0.0; gap as usize * usize::from(capture.channels)]);
            }
        }
        // Dropping the capture drops its sender; with ours gone too the writer finishes.
        drop(capture);
        drop(tx);
        writer
            .join()
            .map_err(|_| "The recording stopped unexpectedly".to_string())?
    }
}

/// Windows sound devices.
#[cfg(windows)]
mod imp {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, Sample, SampleFormat, SizedSample};

    pub type Stream = cpal::Stream;

    /// A device by name: the exact name, else one that contains it, else (with a note) the default.
    fn pick(devices: Vec<cpal::Device>, name: &str) -> Option<cpal::Device> {
        let lower = name.to_lowercase();
        let mut partial = None;
        for d in devices {
            let n = d.name().unwrap_or_default();
            if n == name {
                return Some(d);
            }
            if partial.is_none() && n.to_lowercase().contains(&lower) {
                partial = Some(d);
            }
        }
        partial
    }

    /// Find a playback device by name.
    fn output_device(name: &str) -> Result<cpal::Device, String> {
        let host = cpal::default_host();
        if !name.is_empty() {
            if let Ok(list) = host.output_devices()
                && let Some(d) = pick(list.collect(), name)
            {
                return Ok(d);
            }
            log::warn!("Sound: playback device “{name}” not found; using the default");
        }
        host.default_output_device()
            .ok_or_else(|| "there is no playback device".to_string())
    }

    /// Find a recording device by name.
    fn input_device(name: &str) -> Result<cpal::Device, String> {
        let host = cpal::default_host();
        if !name.is_empty() {
            if let Ok(list) = host.input_devices()
                && let Some(d) = pick(list.collect(), name)
            {
                return Ok(d);
            }
            log::warn!("Sound: recording device “{name}” not found; using the default");
        }
        host.default_input_device()
            .ok_or_else(|| "there is no recording device (microphone)".to_string())
    }

    /// `strict`: only the named device will do (never fall back to the speakers, which would play
    /// the microphone out loud).
    pub fn open_output(
        name: &str,
        strict: bool,
        progress: crate::mixer::Progress,
    ) -> Result<Output, String> {
        let device = if strict {
            cpal::default_host()
                .output_devices()
                .ok()
                .and_then(|list| pick(list.collect(), name))
                .ok_or_else(|| format!("the virtual cable “{name}” was not found"))?
        } else {
            output_device(name)?
        };
        let supported = device
            .default_output_config()
            .map_err(|e| format!("Can't use this playback device (details: {e})"))?;
        let (rate, channels) = (supported.sample_rate().0, supported.channels() as usize);
        let config: cpal::StreamConfig = supported.config();
        let mixer = Arc::new(Mutex::new(Mixer::with_progress(progress)));
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build_out::<f32>(&device, &config, &mixer, channels),
            SampleFormat::I16 => build_out::<i16>(&device, &config, &mixer, channels),
            SampleFormat::I32 => build_out::<i32>(&device, &config, &mixer, channels),
            SampleFormat::U16 => build_out::<u16>(&device, &config, &mixer, channels),
            other => Err(format!(
                "This playback format isn't supported (details: {other:?})"
            )),
        }?;
        stream
            .play()
            .map_err(|e| format!("Can't start playback (details: {e})"))?;
        Ok(Output {
            mixer,
            rate,
            _stream: stream,
        })
    }

    /// Open a playback stream for one sample format.
    fn build_out<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        mixer: &Arc<Mutex<Mixer>>,
        channels: usize,
    ) -> Result<cpal::Stream, String> {
        let mixer = Arc::clone(mixer);
        let mut scratch: Vec<f32> = Vec::new();
        device
            .build_output_stream(
                config,
                move |data: &mut [T], _| {
                    scratch.resize(data.len(), 0.0);
                    match mixer.lock() {
                        Ok(mut m) => m.render(&mut scratch, channels),
                        Err(_) => scratch.fill(0.0),
                    }
                    for (o, s) in data.iter_mut().zip(&scratch) {
                        *o = T::from_sample(*s);
                    }
                },
                |e| log::warn!("Sound: playback error: {e}"),
                None,
            )
            .map_err(|e| format!("Can't open the playback device (details: {e})"))
    }

    // The fields are only held so that dropping them stops the capture.
    #[allow(dead_code)]
    pub enum CaptureStream {
        Device(cpal::Stream),
        App(crate::app_capture::AppCapture),
    }

    /// Start listening to a source, passing its samples to `sink`.
    pub fn start_capture(source: &Source, sink: Sink) -> Result<Capture, String> {
        let (device, supported) = match source {
            Source::App(exe) => {
                let app = crate::app_capture::start(exe, sink)?;
                return Ok(Capture {
                    rate: crate::app_capture::RATE,
                    channels: crate::app_capture::CHANNELS,
                    _stream: CaptureStream::App(app),
                });
            }
            Source::Mic(name) => {
                let d = input_device(name)?;
                let c = d
                    .default_input_config()
                    .map_err(|e| format!("Can't use this recording device (details: {e})"))?;
                (d, c)
            }
            // Opening an input stream on a playback device records what it plays ("loopback").
            Source::Output(name) => {
                let d = output_device(name)?;
                let c = d
                    .default_output_config()
                    .map_err(|e| format!("Can't record this playback device (details: {e})"))?;
                (d, c)
            }
        };
        let (rate, channels) = (supported.sample_rate().0, supported.channels());
        let config: cpal::StreamConfig = supported.config();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build_in::<f32>(&device, &config, sink),
            SampleFormat::I16 => build_in::<i16>(&device, &config, sink),
            SampleFormat::I32 => build_in::<i32>(&device, &config, sink),
            SampleFormat::U16 => build_in::<u16>(&device, &config, sink),
            other => Err(format!(
                "This recording format isn't supported (details: {other:?})"
            )),
        }?;
        stream
            .play()
            .map_err(|e| format!("Can't start recording (details: {e})"))?;
        Ok(Capture {
            rate,
            channels,
            _stream: CaptureStream::Device(stream),
        })
    }

    /// Open a capture stream for one sample format.
    fn build_in<T: SizedSample>(
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        mut sink: Sink,
    ) -> Result<cpal::Stream, String>
    where
        f32: FromSample<T>,
    {
        let mut scratch: Vec<f32> = Vec::new();
        device
            .build_input_stream(
                config,
                move |data: &[T], _| {
                    scratch.clear();
                    scratch.extend(data.iter().map(|s| f32::from_sample(*s)));
                    sink(&scratch);
                },
                |e| log::warn!("Sound: recording error: {e}"),
                None,
            )
            .map_err(|e| format!("Can't open the recording device (details: {e})"))
    }
}

/// Stand-ins for platforms other than Windows.
#[cfg(not(windows))]
mod imp {
    use super::*;

    use std::sync::atomic::{AtomicBool, Ordering};

    /// A pretend sound card: it takes the mixer's output at real-time pace and throws it away, so the
    /// playback logic (progress, stopping, finishing) can be tested without any hardware.
    pub struct Stream(Arc<AtomicBool>);

    impl Drop for Stream {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    /// A pretend output that just advances the mixer.
    pub fn open_output(
        _name: &str,
        _strict: bool,
        progress: crate::mixer::Progress,
    ) -> Result<Output, String> {
        let mixer = Arc::new(Mutex::new(Mixer::with_progress(progress)));
        let stop = Arc::new(AtomicBool::new(false));
        let (m, s) = (Arc::clone(&mixer), Arc::clone(&stop));
        std::thread::spawn(move || {
            let mut buf = vec![0.0_f32; 480 * 2];
            while !s.load(Ordering::Relaxed) {
                if let Ok(mut m) = m.lock() {
                    m.render(&mut buf, 2);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        });
        Ok(Output {
            mixer,
            rate: 48_000,
            _stream: Stream(stop),
        })
    }

    pub type CaptureStream = Stream;

    /// A pretend source: a steady quiet tone at real-time pace.
    pub fn start_capture(_source: &Source, mut sink: Sink) -> Result<Capture, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let s = Arc::clone(&stop);
        std::thread::spawn(move || {
            let chunk = vec![0.25_f32; 480 * 2];
            while !s.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(10));
                sink(&chunk);
            }
        });
        Ok(Capture {
            rate: 48_000,
            channels: 2,
            _stream: Stream(stop),
        })
    }
}

use imp::{CaptureStream, Stream};
pub use imp::{open_output, start_capture};

/// Writes chunks of samples to a 16-bit WAV file until the sender is dropped.
pub(crate) fn write_wav_from(
    rx: std::sync::mpsc::Receiver<Vec<f32>>,
    path: PathBuf,
    rate: u32,
    channels: u16,
) -> Result<(PathBuf, f32), String> {
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let part = path.with_extension("wav.part");
    let mut w = hound::WavWriter::create(&part, spec).map_err(|e| {
        format!(
            "Can't create the recording (details: {}: {e})",
            path.display()
        )
    })?;
    let limit = (MAX_RECORD_SECONDS * rate as f32) as u64 * u64::from(channels);
    let mut written = 0_u64;
    for chunk in rx {
        for s in chunk {
            if written >= limit {
                break;
            }
            w.write_sample((s.clamp(-1.0, 1.0) * 32_767.0) as i16)
                .map_err(|e| format!("Can't write the recording (details: {e})"))?;
            written += 1;
        }
    }
    w.finalize()
        .map_err(|e| format!("Can't finish the recording (details: {e})"))?;
    std::fs::rename(&part, &path)
        .map_err(|e| format!("Can't save the recording (details: {e})"))?;
    let seconds = written as f32 / (rate as f32 * f32::from(channels.max(1)));
    Ok((path, seconds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recordings_are_written_as_wav() {
        let dir = std::env::temp_dir().join("MixerCraft-sound-test-record");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("take.wav");
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(vec![0.5_f32; 4_800]).unwrap();
        tx.send(vec![-0.5_f32; 4_800]).unwrap();
        drop(tx);
        let (p, secs) = write_wav_from(rx, path.clone(), 48_000, 1).unwrap();
        assert_eq!(p, path);
        assert!((secs - 0.2).abs() < 0.001);
        let s = crate::decode::load(&path).unwrap();
        assert_eq!((s.rate, s.channels), (48_000, 1));
        assert!((s.data[0] - 0.5).abs() < 0.01 && (s.data[5000] + 0.5).abs() < 0.01);
    }
}
