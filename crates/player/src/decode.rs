//! Decode a file to interleaved `f32` with Symphonia.
//!
//! Integer sources (FLAC, ALAC, WAV, AIFF) are widened to 32-bit and divided
//! by 2³¹, which `f32` represents exactly for anything up to 24 bits, so the
//! output stage can turn them back into the original integers unchanged.

use crate::{Error, Format, Result};
use std::fs::File;
use std::path::Path;
use symphonia::core::audio::{AudioBufferRef, SampleBuffer};
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTagKey, Value};
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

/// ReplayGain values from the file's tags, in dB.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ReplayGain {
    pub track_gain: Option<f32>,
    pub album_gain: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_peak: Option<f32>,
}

pub struct Decoder {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track_id: u32,
    pub format: Format,
    /// Total frames, when the container says.
    pub total_frames: Option<u64>,
    pub codec: String,
    pub replay_gain: ReplayGain,
    /// Frames to drop from the front of the next decoded packets (after an
    /// accurate seek lands mid-packet).
    skip: u64,
    int_buf: Option<SampleBuffer<i32>>,
    float_buf: Option<SampleBuffer<f32>>,
}

fn codec_name(c: symphonia::core::codecs::CodecType) -> &'static str {
    use symphonia::core::codecs::*;
    match c {
        CODEC_TYPE_FLAC => "FLAC",
        CODEC_TYPE_ALAC => "ALAC",
        CODEC_TYPE_MP3 => "MP3",
        CODEC_TYPE_AAC => "AAC",
        CODEC_TYPE_VORBIS => "Vorbis",
        CODEC_TYPE_PCM_S16LE | CODEC_TYPE_PCM_S24LE | CODEC_TYPE_PCM_S32LE | CODEC_TYPE_PCM_F32LE => "WAV",
        CODEC_TYPE_PCM_S16BE | CODEC_TYPE_PCM_S24BE | CODEC_TYPE_PCM_S32BE => "AIFF",
        _ => "Audio",
    }
}

fn parse_gain(v: &Value) -> Option<f32> {
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Float(f) => return Some(*f as f32),
        other => other.to_string(),
    };
    s.trim().trim_end_matches("dB").trim_end_matches("db").trim().parse().ok()
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let fmt_opts = FormatOptions { enable_gapless: true, ..Default::default() };
        let mut probed = symphonia::default::get_probe()
            .format(&hint, mss, &fmt_opts, &MetadataOptions::default())
            .map_err(|e| Error::Decode(e.to_string()))?;
        let mut reader = probed.format;
        let track = reader
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| Error::Decode("no audio track".into()))?;
        let params = track.codec_params.clone();
        let track_id = track.id;
        let decoder = symphonia::default::get_codecs()
            .make(&params, &DecoderOptions::default())
            .map_err(|e| Error::Decode(e.to_string()))?;
        let rate = params.sample_rate.ok_or_else(|| Error::Decode("unknown sample rate".into()))?;
        let channels = params.channels.map(|c| c.count() as u16).unwrap_or(2);
        let bits = params.bits_per_sample.unwrap_or(0) as u16;

        let mut rg = ReplayGain::default();
        let mut scan = |tags: &[symphonia::core::meta::Tag]| {
            for t in tags {
                let slot = match t.std_key {
                    Some(StandardTagKey::ReplayGainTrackGain) => &mut rg.track_gain,
                    Some(StandardTagKey::ReplayGainAlbumGain) => &mut rg.album_gain,
                    Some(StandardTagKey::ReplayGainTrackPeak) => &mut rg.track_peak,
                    Some(StandardTagKey::ReplayGainAlbumPeak) => &mut rg.album_peak,
                    _ => continue,
                };
                if slot.is_none() {
                    *slot = parse_gain(&t.value);
                }
            }
        };
        if let Some(m) = probed.metadata.get() {
            if let Some(rev) = m.current() {
                scan(rev.tags());
            }
        }
        if let Some(rev) = reader.metadata().current() {
            scan(rev.tags());
        }

        Ok(Self {
            reader,
            decoder,
            track_id,
            format: Format { rate, channels, bits },
            total_frames: params.n_frames,
            codec: codec_name(params.codec).to_string(),
            replay_gain: rg,
            skip: 0,
            int_buf: None,
            float_buf: None,
        })
    }

    pub fn duration_ms(&self) -> Option<u64> {
        self.total_frames.map(|n| n * 1000 / self.format.rate as u64)
    }

    /// Seek to `ms`. Returns the frame position actually reached.
    pub fn seek(&mut self, ms: u64) -> Result<u64> {
        let time = Time::new(ms / 1000, (ms % 1000) as f64 / 1000.0);
        let seeked = self
            .reader
            .seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track_id) })
            .map_err(|e| Error::Decode(e.to_string()))?;
        self.decoder.reset();
        self.skip = seeked.required_ts.saturating_sub(seeked.actual_ts);
        Ok(seeked.required_ts)
    }

    /// Decode the next stretch of audio into `out` (interleaved). Returns
    /// `false` at the end of the file.
    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        out.clear();
        loop {
            let packet = match self.reader.next_packet() {
                Ok(p) => p,
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(false),
                Err(SymError::ResetRequired) => return Ok(false),
                Err(e) => return Err(Error::Decode(e.to_string())),
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(d) => d,
                // A damaged packet: skip it rather than stop the song.
                Err(SymError::DecodeError(_)) => continue,
                Err(e) => return Err(Error::Decode(e.to_string())),
            };
            let frames = decoded.frames();
            if frames == 0 {
                continue;
            }
            let ch = decoded.spec().channels.count();
            let spec = *decoded.spec();
            match decoded {
                AudioBufferRef::F32(_) | AudioBufferRef::F64(_) => {
                    let buf = self.float_buf.get_or_insert_with(|| SampleBuffer::new(frames as u64, spec));
                    if buf.capacity() < frames * ch {
                        *buf = SampleBuffer::new(frames as u64, spec);
                    }
                    buf.copy_interleaved_ref(decoded);
                    out.extend_from_slice(buf.samples());
                }
                _ => {
                    let buf = self.int_buf.get_or_insert_with(|| SampleBuffer::new(frames as u64, spec));
                    if buf.capacity() < frames * ch {
                        *buf = SampleBuffer::new(frames as u64, spec);
                    }
                    buf.copy_interleaved_ref(decoded);
                    out.extend(buf.samples().iter().map(|&s| s as f32 / 2_147_483_648.0));
                }
            }
            if self.skip > 0 {
                let drop = (self.skip as usize).min(out.len() / ch);
                out.drain(..drop * ch);
                self.skip -= drop as u64;
                if out.is_empty() {
                    continue;
                }
            }
            return Ok(true);
        }
    }
}

/// Turn a sample produced by [`Decoder`] back into a `bits`-bit integer
/// (left-aligned in an `i32`, as WASAPI's containers want it).
#[inline]
pub fn to_int(sample: f32, bits: u16) -> i32 {
    let v = (sample as f64 * 2_147_483_648.0).round().clamp(i32::MIN as f64, i32::MAX as f64) as i64;
    let shift = 32 - bits.clamp(8, 32) as u32;
    ((v >> shift) << shift) as i32
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Write a PCM WAV file; samples are interleaved integers of `bits` bits.
    pub fn write_wav(path: &Path, rate: u32, channels: u16, bits: u16, samples: &[i32]) {
        let bps = bits / 8;
        let data_len = samples.len() as u32 * bps as u32;
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data_len).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&channels.to_le_bytes());
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * channels as u32 * bps as u32).to_le_bytes());
        b.extend_from_slice(&(channels * bps).to_le_bytes());
        b.extend_from_slice(&bits.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data_len.to_le_bytes());
        for &s in samples {
            b.extend_from_slice(&s.to_le_bytes()[..bps as usize]);
        }
        std::fs::write(path, b).unwrap();
    }

    pub fn ramp(n: usize, channels: u16, bits: u16, seed: i32) -> Vec<i32> {
        let max = (1i64 << (bits - 1)) - 1;
        (0..n * channels as usize)
            .map(|i| ((i as i64 * 7919 + seed as i64 * 104729) % (2 * max) - max) as i32)
            .collect()
    }

    fn decode_all(path: &Path) -> (Decoder, Vec<f32>) {
        let mut d = Decoder::open(path).unwrap();
        let mut all = Vec::new();
        let mut buf = Vec::new();
        while d.next_chunk(&mut buf).unwrap() {
            all.extend_from_slice(&buf);
        }
        (d, all)
    }

    #[test]
    fn integer_audio_round_trips_exactly() {
        for bits in [16u16, 24] {
            let dir = tempfile::tempdir().unwrap();
            let p = dir.path().join("t.wav");
            let src = ramp(10_000, 2, bits, 3);
            write_wav(&p, 96_000, 2, bits, &src);
            let (d, pcm) = decode_all(&p);
            assert_eq!(d.format, Format { rate: 96_000, channels: 2, bits });
            assert_eq!(pcm.len(), src.len());
            for (a, &b) in pcm.iter().zip(&src) {
                assert_eq!(to_int(*a, bits) >> (32 - bits), b, "{bits}-bit sample changed");
            }
        }
    }

    #[test]
    fn seek_lands_on_the_exact_frame() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("t.wav");
        let src = ramp(48_000 * 3, 2, 16, 1);
        write_wav(&p, 48_000, 2, 16, &src);
        let mut d = Decoder::open(&p).unwrap();
        let pos = d.seek(1500).unwrap();
        assert_eq!(pos, 72_000);
        let mut buf = Vec::new();
        assert!(d.next_chunk(&mut buf).unwrap());
        assert_eq!(to_int(buf[0], 16) >> 16, src[72_000 * 2]);
        assert_eq!(d.duration_ms(), Some(3000));
    }
}
