//! Audio devices.

use serde::Serialize;

#[cfg(windows)]
pub mod wasapi;

#[cfg(not(windows))]
pub mod system;

pub mod null;

/// What the engine asks a backend to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenRequest {
    pub rate: u32,
    pub channels: u16,
    /// Source bits (0 = floating point source).
    pub bits: u16,
    /// Exclusive, bit-perfect mode.
    pub exclusive: bool,
}

/// What the backend actually opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Opened {
    pub device: String,
    pub rate: u32,
    pub channels: u16,
    pub exclusive: bool,
    /// Bits per sample on the wire: container and the bits that carry audio.
    pub container_bits: u16,
    pub valid_bits: u16,
    pub float: bool,
    /// Why exclusive mode wasn't used, when it was asked for.
    pub note: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum DeviceError {
    /// The device went away (unplugged, disabled, default changed).
    #[error("audio device lost: {0}")]
    Lost(String),
    #[error("{0}")]
    Other(String),
}

pub trait Backend: Send {
    fn open(&mut self, req: &OpenRequest) -> Result<Opened, DeviceError>;
    fn close(&mut self);
    /// Wait for the device to want more audio. Returns how many frames can
    /// be written now. In exclusive mode the whole amount must be written.
    fn wait_writable(&mut self, timeout_ms: u32) -> Result<usize, DeviceError>;
    /// Write interleaved frames (at most what `wait_writable` returned).
    fn write(&mut self, samples: &[f32]) -> Result<(), DeviceError>;
    /// Frames written but not yet heard.
    fn queued(&mut self) -> Result<usize, DeviceError>;
    fn start(&mut self) -> Result<(), DeviceError>;
    fn stop(&mut self) -> Result<(), DeviceError>;
    /// Stop and throw away what's queued (for seeks).
    fn reset(&mut self) -> Result<(), DeviceError>;
    /// The default device changed since `open` (shared mode follows it).
    fn default_changed(&mut self) -> bool {
        false
    }
}

static BEFORE_PLAYING: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// Something the system wants done just before sound starts (iPhone and
/// iPad: taking over the speaker, which stops other apps' music).
pub fn before_playing(f: fn()) {
    let _ = BEFORE_PLAYING.set(f);
}

#[cfg(not(windows))]
fn about_to_play() {
    if let Some(f) = BEFORE_PLAYING.get() {
        f();
    }
}

/// The platform's audio output.
pub fn system_backend() -> Box<dyn Backend> {
    #[cfg(windows)]
    {
        Box::new(wasapi::Wasapi::new())
    }
    #[cfg(not(windows))]
    {
        Box::new(system::System::new())
    }
}
