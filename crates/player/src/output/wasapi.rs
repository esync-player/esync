//! WASAPI output (Windows).
//!
//! - Shared: 32-bit float at the file's rate; Windows converts to the mix
//!   format, and other apps can play at the same time.
//! - Exclusive: the device is opened at the file's own sample rate and bit
//!   depth (16-bit may be widened into a 24/32-bit container with the values
//!   unchanged), so what reaches the DAC is exactly what's in the file.
//!   If the device refuses, it falls back to shared mode and says why.
//!
//! Event-driven: the render thread sleeps until the device asks for more.

use super::{Backend, DeviceError, OpenRequest, Opened};
use std::time::Instant;
use wasapi::{
    calculate_period_100ns, get_default_device, initialize_mta, AudioClient, AudioRenderClient, Device, Direction, Handle,
    SampleType, StreamMode, WasapiError, WaveFormat,
};

const AUDCLNT_E_DEVICE_INVALIDATED: u32 = 0x8889_0004;
const AUDCLNT_E_UNSUPPORTED_FORMAT: u32 = 0x8889_0008;
const AUDCLNT_E_DEVICE_IN_USE: u32 = 0x8889_000A;
const AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED: u32 = 0x8889_000E;
const AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED: u32 = 0x8889_0019;
const AUDCLNT_E_SERVICE_NOT_RUNNING: u32 = 0x8889_0010;
const E_NOTFOUND: u32 = 0x8007_0490;

/// Exclusive-mode period. Some devices run at the wrong speed below 20 ms.
const EXCLUSIVE_PERIOD_HNS: i64 = 200_000;
/// Shared-mode buffer.
const SHARED_BUFFER_HNS: i64 = 2_000_000;

fn hresult(e: &WasapiError) -> Option<u32> {
    match e {
        WasapiError::Windows(w) => Some(w.code().0 as u32),
        _ => None,
    }
}

fn map_err(e: WasapiError) -> DeviceError {
    match hresult(&e) {
        Some(AUDCLNT_E_DEVICE_INVALIDATED) | Some(AUDCLNT_E_SERVICE_NOT_RUNNING) | Some(E_NOTFOUND) => DeviceError::Lost(e.to_string()),
        _ => DeviceError::Other(e.to_string()),
    }
}

struct Stream {
    client: AudioClient,
    render: AudioRenderClient,
    event: Handle,
    exclusive: bool,
    channels: usize,
    container_bits: u16,
    valid_bits: u16,
    float: bool,
    buffer_frames: usize,
    block_align: usize,
    running: bool,
    /// The song is mono but the device was opened in stereo: each sample
    /// goes to both speakers. (A mono stream on a stereo device can come
    /// out of the left speaker only, e.g. over S/PDIF.)
    dup: bool,
}

/// Mono plays as stereo (both speakers); everything else as it is.
fn device_channels(req: &OpenRequest) -> usize {
    if req.channels == 1 {
        2
    } else {
        req.channels as usize
    }
}

pub struct Wasapi {
    com_ready: bool,
    stream: Option<Stream>,
    device_id: Option<String>,
    last_default_check: Option<Instant>,
    bytes: Vec<u8>,
}

// SAFETY: a `Wasapi` is created empty and moved to the output thread before
// `open` creates any COM object; every COM call happens on that thread,
// which joins the multithreaded apartment.
unsafe impl Send for Wasapi {}

impl Default for Wasapi {
    fn default() -> Self {
        Self::new()
    }
}

impl Wasapi {
    pub fn new() -> Self {
        Self { com_ready: false, stream: None, device_id: None, last_default_check: None, bytes: Vec::new() }
    }

    fn stream(&mut self) -> Result<&mut Stream, DeviceError> {
        self.stream.as_mut().ok_or_else(|| DeviceError::Other("not open".into()))
    }

    fn open_shared(&mut self, device: &Device, req: &OpenRequest) -> Result<Stream, WasapiError> {
        let fmt = WaveFormat::new(32, 32, &SampleType::Float, req.rate as usize, device_channels(req), None);
        let mut client = device.get_iaudioclient()?;
        client.initialize_client(&fmt, &Direction::Render, &StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: SHARED_BUFFER_HNS })?;
        finish(client, false, device_channels(req), 32, 32, true, fmt.get_blockalign() as usize, req.channels == 1)
    }

    fn open_exclusive(&mut self, device: &Device, req: &OpenRequest) -> Result<Stream, String> {
        let src_bits = if req.bits == 0 { 24 } else { req.bits.clamp(16, 32) };
        let candidates: &[(u16, u16)] = match src_bits {
            16 => &[(16, 16), (24, 24), (32, 32)],
            // 24-in-32 first: some drivers accept packed 24-bit but consume it
            // as 32-bit frames (plays 4/3 too fast, garbled).
            17..=24 => &[(32, 24), (24, 24), (32, 32)],
            _ => &[(32, 32)],
        };
        let mut last = String::new();
        for &(container, valid) in candidates {
            let want = WaveFormat::new(container as usize, valid as usize, &SampleType::Int, req.rate as usize, device_channels(req), None);
            let mut client = match device.get_iaudioclient() {
                Ok(c) => c,
                Err(e) => return Err(e.to_string()),
            };
            let fmt = match client.is_supported_exclusive_with_quirks(&want) {
                Ok(f) => f,
                Err(_) => {
                    last = format!("it can't play {} kHz / {}-bit", fmt_khz(req.rate), src_bits);
                    continue;
                }
            };
            let period = client
                .calculate_aligned_period_near(EXCLUSIVE_PERIOD_HNS, Some(128), &fmt)
                .unwrap_or(EXCLUSIVE_PERIOD_HNS);
            let mut res = client.initialize_client(&fmt, &Direction::Render, &StreamMode::EventsExclusive { period_hns: period });
            if let Err(e) = &res {
                if hresult(e) == Some(AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED) {
                    // Microsoft's documented recovery: use the size it suggests.
                    let frames = client.get_buffer_size().unwrap_or(0) as i64;
                    let aligned = calculate_period_100ns(frames, req.rate as i64);
                    client = device.get_iaudioclient().map_err(|e| e.to_string())?;
                    res = client.initialize_client(&fmt, &Direction::Render, &StreamMode::EventsExclusive { period_hns: aligned });
                }
            }
            match res {
                Ok(()) => {
                    let block = fmt.get_blockalign() as usize;
                    let container = fmt.get_bitspersample();
                    // A plain WAVEFORMATEX (no extensible header) carries no
                    // valid-bits field: every bit is valid.
                    let valid = match fmt.get_validbitspersample() {
                        0 => container,
                        v => v,
                    };
                    return finish(client, true, device_channels(req), container, valid, false, block, req.channels == 1)
                        .map_err(|e| e.to_string());
                }
                Err(e) => {
                    last = match hresult(&e) {
                        Some(AUDCLNT_E_DEVICE_IN_USE) => "another app is using the device exclusively".into(),
                        Some(AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED) => {
                            "exclusive mode is turned off for this device in Windows sound settings".into()
                        }
                        Some(AUDCLNT_E_UNSUPPORTED_FORMAT) => format!("it can't play {} kHz / {}-bit", fmt_khz(req.rate), src_bits),
                        _ => e.to_string(),
                    };
                    if hresult(&e) == Some(AUDCLNT_E_DEVICE_IN_USE) || hresult(&e) == Some(AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED) {
                        break;
                    }
                }
            }
        }
        Err(last)
    }
}

fn fmt_khz(rate: u32) -> String {
    let k = rate as f64 / 1000.0;
    if k.fract() == 0.0 {
        format!("{k:.0}")
    } else {
        format!("{k:.1}")
    }
}

#[allow(clippy::too_many_arguments)]
fn finish(
    client: AudioClient,
    exclusive: bool,
    channels: usize,
    container_bits: u16,
    valid_bits: u16,
    float: bool,
    block_align: usize,
    dup: bool,
) -> Result<Stream, WasapiError> {
    let event = client.set_get_eventhandle()?;
    let render = client.get_audiorenderclient()?;
    let buffer_frames = client.get_buffer_size()? as usize;
    Ok(Stream { client, render, event, exclusive, channels, container_bits, valid_bits, float, buffer_frames, block_align, running: false, dup })
}

impl Backend for Wasapi {
    fn open(&mut self, req: &OpenRequest) -> Result<Opened, DeviceError> {
        if !self.com_ready {
            let _ = initialize_mta();
            self.com_ready = true;
        }
        self.close();
        let device = get_default_device(&Direction::Render).map_err(map_err)?;
        let name = device.get_friendlyname().unwrap_or_else(|_| "Speakers".into());
        self.device_id = device.get_id().ok();
        self.last_default_check = Some(Instant::now());

        let mut note = None;
        let stream = if req.exclusive {
            match self.open_exclusive(&device, req) {
                Ok(s) => Some(s),
                Err(why) => {
                    note = Some(format!("Exclusive mode unavailable ({why}), using shared mode."));
                    None
                }
            }
        } else {
            None
        };
        let stream = match stream {
            Some(s) => s,
            None => self.open_shared(&device, req).map_err(map_err)?,
        };
        let opened = Opened {
            device: name,
            rate: req.rate,
            channels: req.channels,
            exclusive: stream.exclusive,
            container_bits: stream.container_bits,
            valid_bits: stream.valid_bits,
            float: stream.float,
            note,
        };
        self.stream = Some(stream);
        Ok(opened)
    }

    fn close(&mut self) {
        if let Some(s) = self.stream.take() {
            let _ = s.client.stop_stream();
        }
    }

    fn wait_writable(&mut self, timeout_ms: u32) -> Result<usize, DeviceError> {
        let s = self.stream()?;
        if !s.running {
            // Not started: no events come, so prefill straight away. Some
            // drivers report a full buffer of padding in exclusive mode even
            // before anything is written, so don't ask there.
            if s.exclusive {
                return Ok(s.buffer_frames);
            }
            let padding = s.client.get_current_padding().map_err(map_err)? as usize;
            return Ok(s.buffer_frames.saturating_sub(padding));
        }
        let free = if s.exclusive {
            0
        } else {
            let padding = s.client.get_current_padding().map_err(map_err)? as usize;
            s.buffer_frames.saturating_sub(padding)
        };
        if free == 0 {
            match s.event.wait_for_event(timeout_ms) {
                Ok(()) => {}
                Err(WasapiError::EventTimeout) => {}
                Err(e) => return Err(map_err(e)),
            }
        }
        if s.exclusive {
            // Exclusive event mode: each event wants exactly one full buffer
            // (drivers may report the padding as full, so don't ask).
            return Ok(s.buffer_frames);
        }
        let padding = s.client.get_current_padding().map_err(map_err)? as usize;
        Ok(s.buffer_frames.saturating_sub(padding))
    }

    fn write(&mut self, samples: &[f32]) -> Result<(), DeviceError> {
        let mut bytes = std::mem::take(&mut self.bytes);
        let s = self.stream()?;
        let copies = if s.dup { 2 } else { 1 };
        let frames = samples.len() * copies / s.channels;
        bytes.clear();
        bytes.reserve(frames * s.block_align);
        let each = samples.iter().flat_map(|x| std::iter::repeat_n(*x, copies));
        if s.float {
            for x in each {
                bytes.extend_from_slice(&x.to_le_bytes());
            }
        } else {
            for x in each {
                let v = crate::decode::to_int(x, s.valid_bits);
                match s.container_bits {
                    16 => bytes.extend_from_slice(&((v >> 16) as i16).to_le_bytes()),
                    24 => bytes.extend_from_slice(&(v >> 8).to_le_bytes()[..3]),
                    _ => bytes.extend_from_slice(&v.to_le_bytes()),
                }
            }
        }
        let r = s.render.write_to_device(frames, &bytes, None).map_err(map_err);
        self.bytes = bytes;
        r
    }

    fn queued(&mut self) -> Result<usize, DeviceError> {
        let s = self.stream()?;
        Ok(s.client.get_current_padding().map_err(map_err)? as usize)
    }

    fn start(&mut self) -> Result<(), DeviceError> {
        let s = self.stream()?;
        s.running = true;
        match s.client.start_stream() {
            Ok(()) => Ok(()),
            // Already running.
            Err(WasapiError::Windows(w)) if w.code().0 as u32 == 0x8889_000B => Ok(()),
            Err(e) => Err(map_err(e)),
        }
    }

    fn stop(&mut self) -> Result<(), DeviceError> {
        let s = self.stream()?;
        s.running = false;
        s.client.stop_stream().map_err(map_err)
    }

    fn reset(&mut self) -> Result<(), DeviceError> {
        let s = self.stream()?;
        s.running = false;
        let _ = s.client.stop_stream();
        s.client.reset_stream().map_err(map_err)
    }

    fn default_changed(&mut self) -> bool {
        let due = self.last_default_check.is_none_or(|t| t.elapsed().as_millis() >= 1000);
        if !due {
            return false;
        }
        self.last_default_check = Some(Instant::now());
        let now = get_default_device(&Direction::Render).ok().and_then(|d| d.get_id().ok());
        now.is_some() && now != self.device_id
    }
}
