//! Runs any [`AudioBackend`] on its own thread and exposes it as an `AudioBackend` again.
//!
//! COM objects belong to the thread that created them, and a misbehaving audio device can block a
//! call for a long time. Keeping the backend on a worker thread (created *on* that thread) means the
//! UI thread never touches COM and can give up on a stuck call instead of freezing.
//!
//! Giving up is never permanent. A call that is merely slow (waking from sleep, a device being
//! plugged in) is waited out; a worker that stays stuck, or keeps failing, is replaced by a new one.

use crate::{AudioBackend, AudioError, DeviceInfo, Result, SessionInfo};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Work sent to the audio thread.
type Job = Box<dyn FnOnce(&mut dyn AudioBackend) + Send>;

/// Builds a backend. Called on a worker thread, once per worker.
type Make = dyn Fn() -> Result<Box<dyn AudioBackend>> + Send + Sync;

/// How long a stuck worker is left to recover before it is replaced.
const REPLACE_AFTER: Duration = Duration::from_secs(5);
/// The longest wait between replacements, when new workers get stuck too.
const REPLACE_AFTER_MAX: Duration = Duration::from_secs(5 * 60);
/// Failed listings in a row (about two seconds' worth) before the backend is built afresh.
const FAILURES_BEFORE_REPLACING: u32 = 20;

/// One audio thread and the means to talk to it.
struct Worker {
    jobs: Sender<Job>,
    handle: JoinHandle<()>,
    /// How many jobs this thread has finished.
    done: Arc<AtomicU64>,
    /// How many jobs it has been sent.
    sent: u64,
}

impl Worker {
    /// Start a thread and build a backend on it. The receiver reports how the building went.
    fn start(make: Arc<Make>) -> Result<(Self, Receiver<Result<()>>)> {
        let (jobs, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        let done = Arc::new(AtomicU64::new(0));
        let finished = done.clone();
        let handle = std::thread::Builder::new()
            .name("mixercraft-audio".into())
            .spawn(move || {
                let mut backend = match make() {
                    Ok(b) => {
                        let _ = ready_tx.send(Ok(()));
                        b
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                // Ends when the sender is dropped; `backend` is released on this same thread.
                while let Ok(job) = rx.recv() {
                    job(backend.as_mut());
                    finished.fetch_add(1, Ordering::Release);
                }
            })
            .map_err(|e| AudioError::Os(e.to_string()))?;
        let worker = Self {
            jobs,
            handle,
            done,
            sent: 0,
        };
        Ok((worker, ready_rx))
    }
}

/// Runs an audio backend on its own thread, so a slow driver cannot freeze the window.
pub struct ThreadedBackend {
    make: Arc<Make>,
    worker: Option<Worker>,
    timeout: Duration,
    /// The job that timed out (by its number) and when. Calls fail fast until it finishes.
    stalled: Option<(u64, Instant)>,
    replace_after: Duration,
    /// Listings that have failed in a row.
    failures: u32,
}

impl ThreadedBackend {
    /// Start the worker and build the backend on it. `make` runs on the worker thread, so it may
    /// create thread-bound objects (COM). It runs again if the worker has to be replaced.
    /// Returns an error if the first `make` fails.
    pub fn spawn<F>(make: F) -> Result<Self>
    where
        F: Fn() -> Result<Box<dyn AudioBackend>> + Send + Sync + 'static,
    {
        let make: Arc<Make> = Arc::new(make);
        let (worker, ready) = Worker::start(make.clone())?;
        match ready.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => Ok(Self {
                make,
                worker: Some(worker),
                timeout: Duration::from_secs(2),
                stalled: None,
                replace_after: REPLACE_AFTER,
                failures: 0,
            }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(AudioError::Os(
                "the audio thread did not start in time".into(),
            )),
        }
    }

    /// Change how long to wait for an answer.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Abandon the current worker and start another. An abandoned thread ends by itself once its
    /// call returns. The window does not wait for the new backend to be built.
    fn replace(&mut self) {
        self.failures = 0;
        match Worker::start(self.make.clone()) {
            Ok((worker, _)) => {
                self.worker = Some(worker);
                self.stalled = None;
            }
            Err(_) => self.stalled = Some((u64::MAX, Instant::now())),
        }
    }

    /// Run `f` on the audio thread and wait for its answer.
    fn call<T: Send + 'static>(
        &mut self,
        f: impl FnOnce(&mut dyn AudioBackend) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        if let Some((job, since)) = self.stalled {
            let done = self.worker.as_ref().map(|w| w.done.load(Ordering::Acquire));
            if done.is_some_and(|done| done >= job) {
                // It was only slow.
                self.stalled = None;
            } else if since.elapsed() < self.replace_after {
                return Err(AudioError::Os("the audio thread is not responding".into()));
            } else {
                self.replace_after = (self.replace_after * 2).min(REPLACE_AFTER_MAX);
                self.replace();
            }
        }
        let (tx, rx) = mpsc::channel();
        let job: Job = Box::new(move |b| {
            let _ = tx.send(f(b));
        });
        let worker = self
            .worker
            .as_mut()
            .ok_or_else(|| AudioError::Os("audio thread stopped".into()))?;
        let number = worker.sent + 1;
        let answer = match worker.jobs.send(job) {
            Ok(()) => {
                worker.sent = number;
                rx.recv_timeout(self.timeout)
            }
            Err(_) => Err(mpsc::RecvTimeoutError::Disconnected),
        };
        match answer {
            Ok(r) => r,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.stalled = Some((number, Instant::now()));
                Err(AudioError::Os("an audio call timed out".into()))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                // The thread has gone (its backend could not be built). Try another later.
                self.stalled = Some((u64::MAX, Instant::now()));
                Err(AudioError::Os("audio thread stopped".into()))
            }
        }
    }

    /// Like `call`, for the listings that run all the time: if they keep failing (the Windows Audio
    /// service was restarted, say), the backend is built afresh.
    fn listing<T: Send + 'static>(
        &mut self,
        f: impl FnOnce(&mut dyn AudioBackend) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let result = self.call(f);
        match &result {
            Ok(_) => {
                self.failures = 0;
                self.replace_after = REPLACE_AFTER;
            }
            // While a worker is stalled, replacing it is `call`'s job.
            Err(_) if self.stalled.is_none() => {
                self.failures += 1;
                if self.failures >= FAILURES_BEFORE_REPLACING {
                    self.replace();
                }
            }
            Err(_) => {}
        }
        result
    }
}

impl Drop for ThreadedBackend {
    fn drop(&mut self) {
        // Don't wait forever on a stuck worker.
        if let Some(Worker { jobs, handle, .. }) = self.worker.take() {
            drop(jobs);
            if handle.is_finished() || self.stalled.is_none() {
                let _ = handle.join();
            }
        }
    }
}

impl AudioBackend for ThreadedBackend {
    fn sessions(&mut self) -> Result<Vec<SessionInfo>> {
        self.listing(|b| b.sessions())
    }
    fn devices(&mut self) -> Result<Vec<DeviceInfo>> {
        self.listing(|b| b.devices())
    }
    fn device_peaks(&mut self) -> Result<crate::DevicePeaks> {
        self.call(|b| b.device_peaks())
    }
    fn watch_inputs(&mut self, ids: &[String]) -> Result<()> {
        let ids = ids.to_vec();
        self.call(move |b| b.watch_inputs(&ids))
    }
    fn set_session_volume(&mut self, id: &str, volume: f32) -> Result<()> {
        let id = id.to_owned();
        self.call(move |b| b.set_session_volume(&id, volume))
    }
    fn set_session_mute(&mut self, id: &str, muted: bool) -> Result<()> {
        let id = id.to_owned();
        self.call(move |b| b.set_session_mute(&id, muted))
    }
    fn set_device_volume(&mut self, id: &str, volume: f32) -> Result<()> {
        let id = id.to_owned();
        self.call(move |b| b.set_device_volume(&id, volume))
    }
    fn set_device_mute(&mut self, id: &str, muted: bool) -> Result<()> {
        let id = id.to_owned();
        self.call(move |b| b.set_device_mute(&id, muted))
    }
    fn set_default_device(&mut self, id: &str) -> Result<()> {
        let id = id.to_owned();
        self.call(move |b| b.set_default_device(&id))
    }
    fn foreground_app(&mut self) -> Result<Option<String>> {
        self.call(|b| b.foreground_app())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MockBackend;

    #[test]
    fn calls_round_trip_through_the_worker_thread() {
        let mut b =
            ThreadedBackend::spawn(
                || Ok(Box::new(MockBackend::default()) as Box<dyn AudioBackend>),
            )
            .unwrap();
        b.set_session_volume("spotify.exe", 0.25).unwrap();
        assert_eq!(
            b.sessions()
                .unwrap()
                .iter()
                .find(|s| s.id == "spotify.exe")
                .unwrap()
                .volume,
            0.25
        );
        assert!(matches!(
            b.set_session_mute("nope.exe", true),
            Err(AudioError::NotFound(_))
        ));
    }

    #[test]
    fn backend_is_built_on_the_worker_thread() {
        let main = std::thread::current().id();
        let b = ThreadedBackend::spawn(move || {
            assert_ne!(
                std::thread::current().id(),
                main,
                "must not be built on the caller's thread"
            );
            Ok(Box::new(MockBackend::default()) as Box<dyn AudioBackend>)
        });
        assert!(b.is_ok());
    }

    #[test]
    fn construction_errors_are_reported() {
        let r = ThreadedBackend::spawn(|| Err(AudioError::Os("no audio".into())));
        assert!(matches!(r, Err(AudioError::Os(m)) if m == "no audio"));
    }

    #[test]
    fn a_slow_call_does_not_stop_audio_for_good() {
        let mut b = ThreadedBackend::spawn(|| Ok(Box::new(Hang) as Box<dyn AudioBackend>))
            .unwrap()
            .with_timeout(Duration::from_millis(50));
        assert!(b.sessions().is_err());
        assert!(b.devices().is_err(), "still busy");
        std::thread::sleep(Duration::from_millis(500));
        assert!(b.devices().is_ok(), "the slow call has finished");
    }

    #[test]
    fn a_worker_that_stays_stuck_is_replaced() {
        let built = Arc::new(AtomicU64::new(0));
        let count = built.clone();
        let mut b = ThreadedBackend::spawn(move || {
            // Only the first backend hangs.
            Ok(match count.fetch_add(1, Ordering::SeqCst) {
                0 => Box::new(Hang) as Box<dyn AudioBackend>,
                _ => Box::new(MockBackend::default()),
            })
        })
        .unwrap()
        .with_timeout(Duration::from_millis(50));
        b.replace_after = Duration::from_millis(20);
        assert!(b.sessions().is_err());
        std::thread::sleep(Duration::from_millis(40));
        assert!(!b.sessions().unwrap().is_empty());
        assert_eq!(built.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn listings_that_keep_failing_rebuild_the_backend() {
        let built = Arc::new(AtomicU64::new(0));
        let count = built.clone();
        let mut b = ThreadedBackend::spawn(move || {
            Ok(match count.fetch_add(1, Ordering::SeqCst) {
                0 => Box::new(Broken) as Box<dyn AudioBackend>,
                _ => Box::new(MockBackend::default()),
            })
        })
        .unwrap();
        for _ in 0..FAILURES_BEFORE_REPLACING {
            assert!(b.sessions().is_err());
        }
        assert!(b.sessions().is_ok());
    }

    /// A backend whose first call hangs, like a wedged audio device.
    struct Hang;
    impl AudioBackend for Hang {
        fn sessions(&mut self) -> Result<Vec<SessionInfo>> {
            std::thread::sleep(Duration::from_millis(400));
            Ok(vec![])
        }
        fn devices(&mut self) -> Result<Vec<DeviceInfo>> {
            Ok(vec![])
        }
        fn set_session_volume(&mut self, _: &str, _: f32) -> Result<()> {
            Ok(())
        }
        fn set_session_mute(&mut self, _: &str, _: bool) -> Result<()> {
            Ok(())
        }
        fn set_device_volume(&mut self, _: &str, _: f32) -> Result<()> {
            Ok(())
        }
        fn set_device_mute(&mut self, _: &str, _: bool) -> Result<()> {
            Ok(())
        }
        fn set_default_device(&mut self, _: &str) -> Result<()> {
            Ok(())
        }
        fn foreground_app(&mut self) -> Result<Option<String>> {
            Ok(None)
        }
    }

    /// A backend that has lost its connection to Windows.
    struct Broken;
    impl AudioBackend for Broken {
        fn sessions(&mut self) -> Result<Vec<SessionInfo>> {
            Err(AudioError::Os("service stopped".into()))
        }
        fn devices(&mut self) -> Result<Vec<DeviceInfo>> {
            Err(AudioError::Os("service stopped".into()))
        }
        fn set_session_volume(&mut self, _: &str, _: f32) -> Result<()> {
            Ok(())
        }
        fn set_session_mute(&mut self, _: &str, _: bool) -> Result<()> {
            Ok(())
        }
        fn set_device_volume(&mut self, _: &str, _: f32) -> Result<()> {
            Ok(())
        }
        fn set_device_mute(&mut self, _: &str, _: bool) -> Result<()> {
            Ok(())
        }
        fn set_default_device(&mut self, _: &str) -> Result<()> {
            Ok(())
        }
        fn foreground_app(&mut self) -> Result<Option<String>> {
            Ok(None)
        }
    }

    #[test]
    fn a_hung_call_times_out_and_later_calls_fail_fast() {
        let mut b = ThreadedBackend::spawn(|| Ok(Box::new(Hang) as Box<dyn AudioBackend>))
            .unwrap()
            .with_timeout(Duration::from_millis(50));
        assert!(b.sessions().is_err());
        let t = std::time::Instant::now();
        assert!(
            b.devices().is_err(),
            "stuck flag makes later calls fail immediately"
        );
        assert!(t.elapsed() < Duration::from_millis(40));
    }
}
