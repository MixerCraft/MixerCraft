//! Runs any [`AudioBackend`] on its own thread and exposes it as an `AudioBackend` again.
//!
//! COM objects belong to the thread that created them, and a misbehaving audio device can block a
//! call for a long time. Keeping the backend on a worker thread (created *on* that thread) means the
//! UI thread never touches COM and can give up on a stuck call instead of freezing.

use crate::{AudioBackend, AudioError, DeviceInfo, Result, SessionInfo};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

/// Work sent to the audio thread.
type Job = Box<dyn FnOnce(&mut dyn AudioBackend) + Send>;

/// Runs an audio backend on its own thread, so a slow driver cannot freeze the window.
pub struct ThreadedBackend {
    jobs: Option<Sender<Job>>,
    worker: Option<JoinHandle<()>>,
    timeout: Duration,
    /// Set after a call times out: the worker is presumed stuck, so later calls fail fast.
    stuck: AtomicBool,
}

impl ThreadedBackend {
    /// Start the worker and build the backend on it. `make` runs on the worker thread, so it may
    /// create thread-bound objects (COM). Returns an error if `make` fails.
    pub fn spawn<F>(make: F) -> Result<Self>
    where
        F: FnOnce() -> Result<Box<dyn AudioBackend>> + Send + 'static,
    {
        let (jobs, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        let worker = std::thread::Builder::new()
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
                }
            })
            .map_err(|e| AudioError::Os(e.to_string()))?;

        match ready_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => Ok(Self {
                jobs: Some(jobs),
                worker: Some(worker),
                timeout: Duration::from_secs(2),
                stuck: AtomicBool::new(false),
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

    /// Run `f` on the audio thread and wait for its answer.
    fn call<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut dyn AudioBackend) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        if self.stuck.load(Ordering::Relaxed) {
            return Err(AudioError::Os("the audio thread is not responding".into()));
        }
        let (tx, rx) = mpsc::channel();
        let job: Job = Box::new(move |b| {
            let _ = tx.send(f(b));
        });
        self.jobs
            .as_ref()
            .ok_or_else(|| AudioError::Os("audio thread stopped".into()))?
            .send(job)
            .map_err(|_| AudioError::Os("audio thread stopped".into()))?;
        match rx.recv_timeout(self.timeout) {
            Ok(r) => r,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.stuck.store(true, Ordering::Relaxed);
                Err(AudioError::Os(
                    "an audio call timed out; audio control is paused".into(),
                ))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(AudioError::Os("audio thread stopped".into()))
            }
        }
    }
}

impl Drop for ThreadedBackend {
    fn drop(&mut self) {
        drop(self.jobs.take());
        // Don't wait forever on a stuck worker.
        if let Some(w) = self.worker.take()
            && (w.is_finished() || !self.stuck.load(Ordering::Relaxed))
        {
            let _ = w.join();
        }
    }
}

impl AudioBackend for ThreadedBackend {
    fn sessions(&mut self) -> Result<Vec<SessionInfo>> {
        self.call(|b| b.sessions())
    }
    fn devices(&mut self) -> Result<Vec<DeviceInfo>> {
        self.call(|b| b.devices())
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
