//! Audio playback for eSync.
//!
//! - [`decode`]: any file Symphonia reads (FLAC, ALAC, WAV, AIFF, MP3, AAC,
//!   Ogg Vorbis) as interleaved `f32`. Integer sources are carried exactly, so
//!   16- and 24-bit audio comes back out bit for bit.
//! - [`queue`]: the play queue with shuffle that never repeats a song until
//!   every other one has played.
//! - [`dsp`]: 10-band equalizer, ReplayGain and volume.
//! - [`output`]: WASAPI on Windows, shared (mixed with other apps) or
//!   exclusive (bit-perfect, at the file's own rate and bit depth).
//! - [`engine`]: ties them together. Tracks are decoded back to back into one
//!   stream, so albums play without gaps.
//! - [`blend`]: crossfades, and the DJ talking over the ends of songs.

pub mod analyze;
pub mod blend;
pub mod decode;
pub mod dsp;
pub mod engine;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod listen;
pub mod output;
pub mod pipe;
pub mod queue;
pub mod vis;

pub use engine::{Player, PlayerSettings, Status};
pub use symphonia;

use serde::{Deserialize, Serialize};

/// The PCM format of a stretch of audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Format {
    pub rate: u32,
    pub channels: u16,
    /// Bits per sample of the source: 16 or 24 for most FLAC, 0 for lossy
    /// formats that decode to floating point.
    pub bits: u16,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("can't play this file: {0}")]
    Decode(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
