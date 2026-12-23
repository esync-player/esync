//! Decode a file to interleaved `f32` with Symphonia.
//!
//! Integer sources (FLAC, ALAC, WAV, AIFF) are widened to 32-bit and divided
//! by 2³¹, which `f32` represents exactly for anything up to 24 bits, so the
//! output stage can turn them back into the original integers unchanged.

use crate::{Error, Format, Result};
use std::fs::File;
use std::path::Path;
use std::sync::OnceLock;
use symphonia::core::audio::{AsAudioBufferRef, AudioBuffer, AudioBufferRef, Channels, SampleBuffer, Signal, SignalSpec};
use symphonia::core::codecs::{
    CodecDescriptor, CodecParameters, CodecRegistry, DecoderOptions, FinalizeResult, CODEC_TYPE_NULL, CODEC_TYPE_OPUS,
};
use symphonia::core::errors::{unsupported_error, Error as SymError, Result as SymResult};
use symphonia::core::formats::{FormatOptions, FormatReader, Packet, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::{MetadataOptions, StandardTagKey, Value};
use symphonia::core::probe::Hint;
use symphonia::core::support_codec;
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
        CODEC_TYPE_OPUS => "Opus",
        CODEC_TYPE_PCM_S16LE | CODEC_TYPE_PCM_S24LE | CODEC_TYPE_PCM_S32LE | CODEC_TYPE_PCM_F32LE => "WAV",
        CODEC_TYPE_PCM_S16BE | CODEC_TYPE_PCM_S24BE | CODEC_TYPE_PCM_S32BE => "AIFF",
        _ => "Audio",
    }
}

fn codecs() -> &'static CodecRegistry {
    static REGISTRY: OnceLock<CodecRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut reg = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut reg);
        reg.register_all::<OpusCodec>();
        reg
    })
}

/// Pure-Rust Opus decoder for Symphonia (Ogg `.opus` and Matroska/WebM).
struct OpusCodec {
    params: CodecParameters,
    decoder: opus_rs::OpusDecoder,
    buf: AudioBuffer<f32>,
    pcm: Vec<f32>,
    rate: u32,
    channels: usize,
    /// Fallback pre-skip when the container didn't put `OpusHead` delay on `CodecParameters`.
    extra_skip: usize,
    /// Linear output gain from `OpusHead` (Q7.8 dB).
    gain: f32,
}

impl OpusCodec {
    /// RFC 6716 caps one Opus packet at 120 ms (5,760 frames at 48 kHz).
    const MAX_FRAMES: usize = 5760;
}

impl symphonia::core::codecs::Decoder for OpusCodec {
    fn try_new(params: &CodecParameters, _opts: &DecoderOptions) -> SymResult<Self> {
        let extra = params.extra_data.as_deref().unwrap_or(&[]);
        let has_head = extra.len() >= 12 && &extra[..8] == b"OpusHead";

        let ch_mask = params
            .channel_layout
            .map(|l| l.into_channels())
            .or(params.channels)
            .or_else(|| {
                if !has_head {
                    return None;
                }
                match extra[9] {
                    1 => Some(Channels::FRONT_LEFT),
                    2 => Some(Channels::FRONT_LEFT | Channels::FRONT_RIGHT),
                    _ => None,
                }
            });
        let Some(ch_mask) = ch_mask else {
            return unsupported_error("opus: missing channel count");
        };
        let channels = ch_mask.count();
        if !(1..=2).contains(&channels) {
            return unsupported_error("opus: only mono and stereo are supported");
        }

        // Opus always decodes at 48 kHz unless one of its internal rates was
        // requested. (Some files name the rate of the original recording, such
        // as 44.1 kHz, which the decoder can't produce.)
        let rate = match params.sample_rate {
            Some(r @ (8_000 | 12_000 | 16_000 | 24_000 | 48_000)) => r,
            _ => 48_000,
        };

        let head_skip = if has_head { u16::from_le_bytes([extra[10], extra[11]]) as usize } else { 0 };
        let extra_skip = head_skip * rate as usize / 48_000;
        let gain = if has_head && extra.len() >= 18 {
            let q78 = i16::from_le_bytes([extra[16], extra[17]]);
            if q78 == 0 { 1.0 } else { 10f32.powf(q78 as f32 / (20.0 * 256.0)) }
        } else {
            1.0
        };

        let decoder = opus_rs::OpusDecoder::new(rate as i32, channels)
            .map_err(|_| SymError::DecodeError("opus: failed to initialize decoder"))?;
        let mut norm_params = params.clone();
        norm_params.with_sample_rate(rate).with_channels(ch_mask);
        let spec = SignalSpec::new(rate, ch_mask);
        let buf = AudioBuffer::new(Self::MAX_FRAMES as u64, spec);
        Ok(Self {
            params: norm_params,
            decoder,
            buf,
            pcm: vec![0.0; Self::MAX_FRAMES * channels],
            rate,
            channels,
            extra_skip,
            gain,
        })
    }

    fn supported_codecs() -> &'static [CodecDescriptor] {
        &[support_codec!(CODEC_TYPE_OPUS, "opus", "Opus")]
    }

    fn reset(&mut self) {
        if let Ok(fresh) = opus_rs::OpusDecoder::new(self.rate as i32, self.channels) {
            self.decoder = fresh;
        }
        self.extra_skip = 0;
    }

    fn codec_params(&self) -> &CodecParameters {
        &self.params
    }

    fn decode(&mut self, packet: &Packet) -> SymResult<AudioBufferRef<'_>> {
        let frames = self
            .decoder
            .decode(&packet.data, Self::MAX_FRAMES, &mut self.pcm)
            .map_err(|_| SymError::DecodeError("opus: packet decode failed"))?;
        if (self.buf.capacity()) < frames {
            let spec = *self.buf.spec();
            self.buf = AudioBuffer::new(frames as u64, spec);
        }
        self.buf.clear();
        self.buf.render_reserved(Some(frames));
        let gain = self.gain;
        match self.channels {
            1 => {
                let dst = self.buf.chan_mut(0);
                if gain == 1.0 {
                    dst.copy_from_slice(&self.pcm[..frames]);
                } else {
                    for (d, &s) in dst.iter_mut().zip(&self.pcm[..frames]) {
                        *d = s * gain;
                    }
                }
            }
            2 => {
                let (l, r) = self.buf.chan_pair_mut(0, 1);
                if gain == 1.0 {
                    for (i, pair) in self.pcm[..frames * 2].as_chunks::<2>().0.iter().enumerate() {
                        l[i] = pair[0];
                        r[i] = pair[1];
                    }
                } else {
                    for (i, pair) in self.pcm[..frames * 2].as_chunks::<2>().0.iter().enumerate() {
                        l[i] = pair[0] * gain;
                        r[i] = pair[1] * gain;
                    }
                }
            }
            _ => unreachable!(),
        }
        let want_start = packet.trim_start() as usize + self.extra_skip;
        self.extra_skip = want_start.saturating_sub(frames);
        let trim_start = want_start.min(frames);
        let trim_end = (packet.trim_end() as usize).min(frames - trim_start);
        if trim_start > 0 || trim_end > 0 {
            self.buf.trim(trim_start, trim_end);
        }
        Ok(self.buf.as_audio_buffer_ref())
    }

    fn finalize(&mut self) -> FinalizeResult {
        FinalizeResult::default()
    }

    fn last_decoded(&self) -> AudioBufferRef<'_> {
        self.buf.as_audio_buffer_ref()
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

/// Where the player gets a song's bytes. Normally the file on disk; the
/// phone app installs one that streams a song from Google Drive while it
/// downloads (see [`set_opener`]).
pub type Opener = dyn Fn(&Path) -> std::io::Result<Box<dyn MediaSource>> + Send + Sync;

static OPENER: std::sync::OnceLock<Box<Opener>> = std::sync::OnceLock::new();

/// Install the source the player opens songs from. Only the first call counts.
pub fn set_opener(f: Box<Opener>) {
    let _ = OPENER.set(f);
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Self> {
        Self::from_source(path, Box::new(File::open(path)?))
    }

    /// Open a song to play it: through the installed opener (which may
    /// fetch it first), else from disk.
    pub fn open_to_play(path: &Path) -> Result<Self> {
        match OPENER.get() {
            Some(open) => Self::from_source(path, open(path)?),
            None => Self::open(path),
        }
    }

    fn from_source(path: &Path, source: Box<dyn MediaSource>) -> Result<Self> {
        let mss = MediaSourceStream::new(source, Default::default());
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
        let decoder = codecs()
            .make(&params, &DecoderOptions::default())
            .map_err(|e| Error::Decode(e.to_string()))?;
        let dec_params = decoder.codec_params();
        let rate = dec_params
            .sample_rate
            .or(params.sample_rate)
            .ok_or_else(|| Error::Decode("unknown sample rate".into()))?;
        let channels = params
            .channels
            .or(dec_params.channels)
            .map(|c| c.count() as u16)
            .unwrap_or(2);
        let bits = params.bits_per_sample.or(dec_params.bits_per_sample).unwrap_or(0) as u16;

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

    /// Write a big-endian PCM AIFF file (`FORM`/`AIFF` with `COMM` and `SSND`).
    fn write_aiff(path: &Path, rate: u32, channels: u16, bits: u16, samples: &[i32]) {
        let bps = (bits / 8) as usize;
        let frames = (samples.len() / channels as usize) as u32;
        let data_len = samples.len() as u32 * bps as u32;
        // 80-bit IEEE 754 extended float for `rate`.
        let shift = rate.leading_zeros();
        let exp = (16383 + 31 - shift) as u16;
        let mant = (rate as u64) << (32 + shift);
        let mut rate80 = [0u8; 10];
        rate80[..2].copy_from_slice(&exp.to_be_bytes());
        rate80[2..].copy_from_slice(&mant.to_be_bytes());

        let ssnd_len = 8 + data_len;
        let form_len = 4 + (8 + 18) + (8 + ssnd_len);
        let mut b = Vec::with_capacity(8 + form_len as usize);
        b.extend_from_slice(b"FORM");
        b.extend_from_slice(&form_len.to_be_bytes());
        b.extend_from_slice(b"AIFF");
        b.extend_from_slice(b"COMM");
        b.extend_from_slice(&18u32.to_be_bytes());
        b.extend_from_slice(&channels.to_be_bytes());
        b.extend_from_slice(&frames.to_be_bytes());
        b.extend_from_slice(&bits.to_be_bytes());
        b.extend_from_slice(&rate80);
        b.extend_from_slice(b"SSND");
        b.extend_from_slice(&ssnd_len.to_be_bytes());
        b.extend_from_slice(&0u32.to_be_bytes()); // offset
        b.extend_from_slice(&0u32.to_be_bytes()); // blockSize
        for &s in samples {
            let be = s.to_be_bytes();
            b.extend_from_slice(&be[4 - bps..]);
        }
        std::fs::write(path, b).unwrap();
    }

    fn ogg_crc(bytes: &[u8]) -> u32 {
        let mut crc = 0u32;
        for &b in bytes {
            crc ^= (b as u32) << 24;
            for _ in 0..8 {
                crc = if crc & 0x8000_0000 != 0 { (crc << 1) ^ 0x04C1_1DB7 } else { crc << 1 };
            }
        }
        crc
    }

    fn push_ogg_page(out: &mut Vec<u8>, flags: u8, granule: u64, seq: u32, packet: &[u8]) {
        let start = out.len();
        let mut lacing = Vec::with_capacity(packet.len() / 255 + 1);
        let mut rem = packet.len();
        while rem >= 255 {
            lacing.push(255u8);
            rem -= 255;
        }
        lacing.push(rem as u8);
        out.extend_from_slice(b"OggS");
        out.push(0);
        out.push(flags);
        out.extend_from_slice(&granule.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&seq.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.push(lacing.len() as u8);
        out.extend_from_slice(&lacing);
        out.extend_from_slice(packet);
        let crc = ogg_crc(&out[start..]);
        out[start + 22..start + 26].copy_from_slice(&crc.to_le_bytes());
    }

    /// Encode interleaved 48 kHz `f32` audio into an Ogg `.opus` file.
    fn write_ogg_opus(path: &Path, channels: u8, pre_skip: u16, samples: &[f32]) {
        let ch = channels as usize;
        let total_frames = samples.len() / ch;
        let mut enc = opus_rs::OpusEncoder::new(48_000, ch, opus_rs::Application::Audio).unwrap();
        let mut ogg = Vec::new();

        // Page 0: OpusHead.
        let mut head = Vec::with_capacity(19);
        head.extend_from_slice(b"OpusHead");
        head.push(1);
        head.push(channels);
        head.extend_from_slice(&pre_skip.to_le_bytes());
        head.extend_from_slice(&48_000u32.to_le_bytes());
        head.extend_from_slice(&0i16.to_le_bytes());
        head.push(0);
        push_ogg_page(&mut ogg, 0x02, 0, 0, &head);

        // Page 1: OpusTags with a ReplayGain tag.
        let mut tags = Vec::new();
        tags.extend_from_slice(b"OpusTags");
        let vendor = b"rbsync-test";
        tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        tags.extend_from_slice(vendor);
        let comment = b"REPLAYGAIN_TRACK_GAIN=-3.5 dB";
        tags.extend_from_slice(&1u32.to_le_bytes());
        tags.extend_from_slice(&(comment.len() as u32).to_le_bytes());
        tags.extend_from_slice(comment);
        push_ogg_page(&mut ogg, 0x00, 0, 1, &tags);

        // Prepend `pre_skip` silent frames and pad the last 20 ms (960-frame) packet.
        const FRAME: usize = 960;
        let wanted_granule = pre_skip as u64 + total_frames as u64;
        let mut padded = vec![0.0f32; pre_skip as usize * ch];
        padded.extend_from_slice(samples);
        let rem = (padded.len() / ch) % FRAME;
        if rem != 0 {
            padded.resize(padded.len() + (FRAME - rem) * ch, 0.0);
        }

        let n_packets = (padded.len() / ch) / FRAME;
        let mut pkt = [0u8; 1276];
        let mut encoded_frames = 0u64;
        for (seq, (idx, chunk)) in (2u32..).zip(padded.chunks_exact(FRAME * ch).enumerate()) {
            let len = enc.encode(chunk, FRAME, &mut pkt).unwrap();
            encoded_frames += FRAME as u64;
            let last = idx + 1 == n_packets;
            let granule = if last { wanted_granule } else { encoded_frames };
            push_ogg_page(&mut ogg, if last { 0x04 } else { 0x00 }, granule, seq, &pkt[..len]);
        }
        std::fs::write(path, ogg).unwrap();
    }

    /// Stereo pulse of `notes` (Hz) struck `bpm` times per minute, for DJ mood analysis tests.
    fn pulse_stereo(rate: u32, secs: usize, bpm: f32, notes: &[f32]) -> Vec<f32> {
        let frames = rate as usize * secs;
        let beat = (60.0 / bpm * rate as f32) as usize;
        let mut out = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f32 / rate as f32;
            let env = (-((i % beat) as f32 / rate as f32) * 8.0).exp();
            let s = 0.5 * env * notes.iter().map(|f| (2.0 * std::f32::consts::PI * f * t).sin()).sum::<f32>() / notes.len() as f32;
            out.push(s);
            out.push(s);
        }
        out
    }

    #[test]
    fn aiff_decodes_seeks_and_analyzes() {
        let dir = tempfile::tempdir().unwrap();
        for bits in [16u16, 24] {
            let p = dir.path().join(format!("exact-{bits}.aiff"));
            let src = ramp(12_000, 2, bits, 7);
            write_aiff(&p, 44_100, 2, bits, &src);
            let (d, pcm) = decode_all(&p);
            assert_eq!(d.codec, "AIFF");
            assert_eq!(d.format, Format { rate: 44_100, channels: 2, bits });
            assert_eq!(pcm.len(), src.len());
            for (a, &b) in pcm.iter().zip(&src) {
                assert_eq!(to_int(*a, bits) >> (32 - bits), b, "{bits}-bit AIFF sample changed");
            }
        }

        // Seek and DJ mood analysis on a 12-second 120 BPM C-major AIFF song.
        let song = dir.path().join("song.aiff");
        let float_pcm = pulse_stereo(44_100, 12, 120.0, &[261.6, 329.6, 392.0, 523.3]);
        let int_pcm: Vec<i32> = float_pcm.iter().map(|&x| (x * 32767.0).round() as i32).collect();
        write_aiff(&song, 44_100, 2, 16, &int_pcm);

        let mut d = Decoder::open(&song).unwrap();
        assert_eq!(d.seek(2000).unwrap(), 88_200);
        let mut chunk = Vec::new();
        assert!(d.next_chunk(&mut chunk).unwrap());
        assert_eq!(to_int(chunk[0], 16) >> 16, int_pcm[88_200 * 2]);

        let feat = crate::analyze::analyze(&song).unwrap();
        assert!((feat.tempo - 120.0).abs() < 4.0, "{feat:?}");
        assert!(feat.brightness > 150.0, "{feat:?}");
        assert!(feat.loudness_db > -30.0, "{feat:?}");
    }

    #[test]
    fn opus_with_an_odd_rate_still_opens() {
        use symphonia::core::codecs::Decoder as _;
        for (asked, got) in [(Some(44_100), 48_000), (None, 48_000), (Some(24_000), 24_000)] {
            let mut p = CodecParameters::new();
            p.for_codec(CODEC_TYPE_OPUS).with_channels(Channels::FRONT_LEFT | Channels::FRONT_RIGHT);
            p.sample_rate = asked;
            let d = OpusCodec::try_new(&p, &DecoderOptions::default()).unwrap();
            assert_eq!(d.codec_params().sample_rate, Some(got));
        }
    }

    #[test]
    fn opus_decodes_seeks_and_analyzes() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("song.opus");
        let float_pcm = pulse_stereo(48_000, 12, 120.0, &[261.6, 329.6, 392.0, 523.3]);
        write_ogg_opus(&song, 2, 312, &float_pcm);

        let (mut d, decoded) = decode_all(&song);
        assert_eq!(d.codec, "Opus");
        assert_eq!(d.format.rate, 48_000);
        assert_eq!(d.format.channels, 2);
        assert_eq!(d.replay_gain.track_gain, Some(-3.5));
        // Gapless pre-skip and end-granule trimming leave the exact frame count.
        assert_eq!(decoded.len(), float_pcm.len());
        let rms = (decoded.iter().map(|x| x * x).sum::<f32>() / decoded.len() as f32).sqrt();
        assert!(rms > 0.03, "decoded Opus was too quiet: rms={rms}");

        assert!(d.seek(3000).is_ok());
        let mut chunk = Vec::new();
        assert!(d.next_chunk(&mut chunk).unwrap());
        assert!(!chunk.is_empty());

        let feat = crate::analyze::analyze(&song).unwrap();
        assert!((feat.tempo - 120.0).abs() < 5.0, "{feat:?}");
        assert!(feat.brightness > 150.0, "{feat:?}");
        assert!(feat.loudness_db > -35.0, "{feat:?}");
    }
}
