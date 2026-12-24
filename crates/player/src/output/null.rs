//! An output without a device: plays silently in real time (for systems
//! without WASAPI), or as fast as possible while recording everything it is
//! given (for tests).

use super::{Backend, DeviceError, OpenRequest, Opened};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What a recording [`Null`] received: each opened format, then the samples.
#[derive(Debug, Default, Clone)]
pub struct Recording {
    pub opens: Vec<OpenRequest>,
    pub samples: Vec<f32>,
}

pub struct Null {
    realtime: bool,
    rate: u32,
    started: Option<Instant>,
    played_before: u64,
    written: u64,
    pub recording: Option<Arc<Mutex<Recording>>>,
}

impl Null {
    pub fn realtime() -> Self {
        Self { realtime: true, rate: 44_100, started: None, played_before: 0, written: 0, recording: None }
    }

    pub fn recorder() -> (Self, Arc<Mutex<Recording>>) {
        let rec = Arc::new(Mutex::new(Recording::default()));
        (Self { realtime: false, rate: 44_100, started: None, played_before: 0, written: 0, recording: Some(rec.clone()) }, rec)
    }

    /// Records like [`Null::recorder`] but takes audio at real-time speed,
    /// like a device.
    pub fn realtime_recorder() -> (Self, Arc<Mutex<Recording>>) {
        let (mut n, r) = Self::recorder();
        n.realtime = true;
        (n, r)
    }

    fn played(&self) -> u64 {
        if !self.realtime {
            return self.written;
        }
        let now = self.started.map_or(0, |t| (t.elapsed().as_secs_f64() * self.rate as f64) as u64);
        // Real devices take audio a period (10 ms) at a time, so their
        // buffer is often exactly full.
        let period = (self.rate as u64 / 100).max(1);
        let now = now / period * period;
        (self.played_before + now).min(self.written)
    }
}

impl Backend for Null {
    fn open(&mut self, req: &OpenRequest) -> Result<Opened, DeviceError> {
        self.rate = req.rate;
        self.written = 0;
        self.played_before = 0;
        self.started = None;
        if let Some(r) = &self.recording {
            r.lock().unwrap().opens.push(*req);
        }
        Ok(Opened {
            device: "No audio device".into(),
            rate: req.rate,
            channels: req.channels,
            exclusive: req.exclusive,
            container_bits: 32,
            valid_bits: 32,
            float: true,
            note: None,
        })
    }

    fn close(&mut self) {
        self.started = None;
    }

    fn wait_writable(&mut self, timeout_ms: u32) -> Result<usize, DeviceError> {
        let cap = self.rate as u64 / 5; // 200 ms buffer
        let queued = self.written - self.played();
        if queued >= cap && self.realtime {
            std::thread::sleep(Duration::from_millis(timeout_ms.min(10) as u64));
        }
        let queued = self.written - self.played();
        Ok(cap.saturating_sub(queued) as usize)
    }

    fn write(&mut self, samples: &[f32]) -> Result<(), DeviceError> {
        if let Some(r) = &self.recording {
            r.lock().unwrap().samples.extend_from_slice(samples);
        }
        // Channel count isn't tracked here; tests use stereo.
        self.written += samples.len() as u64 / 2;
        Ok(())
    }

    fn queued(&mut self) -> Result<usize, DeviceError> {
        Ok((self.written - self.played()) as usize)
    }

    fn start(&mut self) -> Result<(), DeviceError> {
        if self.started.is_none() {
            self.started = Some(Instant::now());
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), DeviceError> {
        self.played_before = self.played();
        self.started = None;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), DeviceError> {
        self.stop()?;
        self.written = 0;
        self.played_before = 0;
        Ok(())
    }
}
