// The TV renderer (index.html#tv): an off-screen window that draws the
// visualizer at 1080p, a few seconds ahead of the music (the TV shows it
// that much later), and encodes it to H.264 for the stream.
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import VisCanvas from "./VisCanvas";
import { useVisPrefs } from "./prefs";
import { useLyrics, useSongClock } from "../lyrics/lyrics";
import { tvLyrics } from "../lyrics/tvLyrics";

const W = 1920;
const H = 1080;
const FPS = 60;
const BITRATE = 16_000_000;

type Paint = (g: CanvasRenderingContext2D) => void;
type Sink = (canvas: HTMLCanvasElement, label: string | null, words?: Paint | null) => void;

const report = (e: unknown) => invoke("tv_error", { message: String(e) }).catch(() => {});

/** Draw the frame plus the lyrics and the preset name (when showing) onto a 2D canvas. */
function compositor() {
  const c = document.createElement("canvas");
  c.width = W;
  c.height = H;
  const g = c.getContext("2d", { alpha: false })!;
  return (src: HTMLCanvasElement, label: string | null, words?: Paint | null): HTMLCanvasElement => {
    if (!label && !words) return src;
    g.drawImage(src, 0, 0, W, H);
    words?.(g);
    if (!label) return c;
    g.font = "500 34px 'Segoe UI', Roboto, sans-serif";
    g.fillStyle = "rgba(255,255,255,0.9)";
    g.shadowColor = "rgba(0,0,0,0.9)";
    g.shadowBlur = 8;
    g.fillText(label, 64, H - 64);
    g.shadowBlur = 0;
    return c;
  };
}

/** Batches encoded bytes and sends them to the app ~20 times a second. */
function uplink() {
  let parts: Uint8Array[] = [];
  let sent = 0;
  // Nothing encoded after a few seconds: say so instead of a silent TV.
  const watchdog = window.setTimeout(() => {
    if (!sent && !size) report("The TV picture isn't being drawn: no video after 5 seconds.");
  }, 5000);
  let size = 0;
  const flush = () => {
    if (!size) return;
    const out = new Uint8Array(size);
    let o = 0;
    for (const p of parts) {
      out.set(p, o);
      o += p.length;
    }
    parts = [];
    size = 0;
    sent += out.length;
    invoke("tv_chunk", out).catch(() => {});
  };
  const timer = window.setInterval(flush, 50);
  return {
    push(b: Uint8Array) {
      parts.push(b);
      size += b.length;
    },
    stop() {
      window.clearInterval(timer);
      window.clearTimeout(watchdog);
      flush();
    },
  };
}

/** Hardware H.264 through WebCodecs (preferred: no re-encode in ffmpeg). */
async function webCodecsSink(): Promise<{ sink: Sink; stop: () => void } | null> {
  if (typeof VideoEncoder === "undefined") return null;
  const config: VideoEncoderConfig = {
    codec: "avc1.64002A", // High, level 4.2 (1080p60)
    width: W,
    height: H,
    bitrate: BITRATE,
    framerate: FPS,
    hardwareAcceleration: "prefer-hardware",
    latencyMode: "realtime",
    avc: { format: "annexb" },
  };
  try {
    const s = await VideoEncoder.isConfigSupported(config);
    if (!s.supported) return null;
  } catch {
    return null;
  }
  const up = uplink();
  // The encoder dies with the GPU process (a driver hiccup, a lost
  // graphics context): make a new one and carry on, rather than leave
  // the TV on a frozen picture.
  let fresh = true;
  let failures = 0;
  let closed = false;
  const make = (): VideoEncoder => {
    const e = new VideoEncoder({
      output: (chunk) => {
        failures = 0;
        const b = new Uint8Array(chunk.byteLength);
        chunk.copyTo(b);
        up.push(b);
      },
      error: (err) => {
        if (closed) return;
        failures++;
        if (failures > 5) {
          report(`Video encoder: ${err.message}`);
          return;
        }
        console.warn(`[tv] video encoder failed (${err.message}), starting a new one`);
        window.setTimeout(() => {
          if (closed) return;
          try {
            enc = make();
            fresh = true;
          } catch (e2) {
            report(`Video encoder: ${String(e2)}`);
          }
        }, 500 * failures);
      },
    });
    e.configure(config);
    return e;
  };
  let enc = make();
  const { gop } = await invoke<{ delay_ms: number; gop: number }>("tv_stream_start", { input: "h264", fps: FPS });
  const comp = compositor();
  let t0 = -1;
  let n = 0;
  const sink: Sink = (canvas, label, words) => {
    if (enc.state !== "configured") return;
    const now = performance.now();
    if (t0 < 0) {
      t0 = now;
      // Lets the app work out the TV's lag from its playback position.
      invoke("tv_clock", { t0: performance.timeOrigin + now }).catch(() => {});
    }
    const due = Math.floor(((now - t0) * FPS) / 1000);
    if (n > due) return;
    // ffmpeg numbers the frames it gets at 60 a second, and the music is
    // laid against that count. So every frame time must be filled: a lost
    // one would put the picture (and the TV) 1/60 s later for good, and
    // the TV would run dry and stall. Behind (a slow frame or a stall):
    // repeat this picture, a burst at a time, until caught up.
    if (due - n > FPS * 3) {
      // Hopelessly behind (the encoder can't keep up): give up that time.
      console.warn(`[tv] ${due - n} frames behind, skipping ahead`);
      n = due;
    }
    const src = comp(canvas, label, words);
    for (let k = 0; n <= due && k < 30; k++, n++) {
      if (enc.encodeQueueSize > FPS) break; // swamped: catch up next time
      const f = new VideoFrame(src, { timestamp: Math.round((n * 1e6) / FPS) });
      // A new encoder must start on a key frame.
      enc.encode(f, { keyFrame: fresh || n % gop === 0 });
      fresh = false;
      f.close();
    }
  };
  return {
    sink,
    stop: () => {
      closed = true;
      if (enc.state !== "closed") enc.close();
      up.stop();
    },
  };
}

/** Fallback: MediaRecorder WebM, re-encoded by ffmpeg. */
async function recorderSink(): Promise<{ sink: Sink; stop: () => void }> {
  const comp = document.createElement("canvas");
  comp.width = W;
  comp.height = H;
  const g = comp.getContext("2d", { alpha: false })!;
  const types = ["video/webm;codecs=h264", "video/webm;codecs=vp9", "video/webm;codecs=vp8", "video/webm"];
  const mimeType = types.find((t) => MediaRecorder.isTypeSupported(t)) ?? "";
  await invoke("tv_stream_start", { input: "webm", fps: FPS });
  const up = uplink();
  const rec = new MediaRecorder(comp.captureStream(FPS), { mimeType, videoBitsPerSecond: 25_000_000 });
  rec.ondataavailable = async (e) => {
    if (e.data.size) up.push(new Uint8Array(await e.data.arrayBuffer()));
  };
  rec.onerror = (e) => report(`Recorder: ${String((e as ErrorEvent).message ?? e)}`);
  rec.start(100);
  const draw = compositor();
  return {
    sink: (canvas, label, words) => g.drawImage(draw(canvas, label, words), 0, 0),
    stop: () => {
      if (rec.state !== "inactive") rec.stop();
      up.stop();
    },
  };
}

// One encoder per window, even when React runs effects twice (dev mode).
let starting: Promise<{ sink: Sink; stop: () => void }> | null = null;

export default function TvWindow() {
  const [lead, setLead] = useState<number | null>(null);
  const sink = useRef<Sink | null>(null);
  const calibrating = useRef(false);
  const leadRef = useRef(0);
  if (lead !== null) leadRef.current = lead;
  // The words run as far ahead as the picture, so they meet the sound on the TV.
  const [prefs] = useVisPrefs();
  const clock = useSongClock(lead ?? 0, lead !== null && prefs.lyrics);
  const lyrics = useLyrics(prefs.lyrics ? clock.rel : null);
  const words = useRef<ReturnType<typeof tvLyrics> | null>(null);
  words.current ??= tvLyrics(W, H);

  useEffect(() => {
    document.body.style.background = "#000";
    document.body.style.margin = "0";
    (async () => {
      starting ??= (async () => (await webCodecsSink()) ?? (await recorderSink()))();
      const s = await starting;
      sink.current = s.sink;
      const delay = await invoke<{ delay_ms: number }>("tv_settings");
      setLead(delay.delay_ms);
    })().catch(report);
    const un = listen<number>("tv-delay", (e) => setLead(e.payload));
    // Sync calibration: instead of the visualizer, show white whenever the
    // audio (drawn `lead` ms ahead, as usual) has a beep in it, black
    // otherwise. A camera then compares flash and beep.
    const flash = document.createElement("canvas");
    flash.width = W;
    flash.height = H;
    const g = flash.getContext("2d", { alpha: false })!;
    let timer = 0;
    let pending = false;
    let lit = false;
    const tick = () => {
      if (!calibrating.current) return;
      if (!pending) {
        pending = true;
        invoke<ArrayBuffer>("vis_audio", { leadMs: leadRef.current })
          .then((buf) => {
            const b = new Uint8Array(buf);
            // Last ~5 ms of the left channel: is a beep sounding right now?
            let peak = 0;
            for (let i = 1024 - 220; i < 1024; i++) peak = Math.max(peak, Math.abs(b[i] - 128));
            lit = peak >= 3; // beeps are quiet (-30 dBFS); silence is exactly 128
          })
          .catch(() => {})
          .finally(() => (pending = false));
      }
      g.fillStyle = lit ? "#fff" : "#000";
      g.fillRect(0, 0, W, H);
      sink.current?.(flash, null);
      timer = window.setTimeout(tick, 1000 / 60);
    };
    const unCal = listen<boolean>("tv-calibrate", (e) => {
      calibrating.current = e.payload;
      window.clearTimeout(timer);
      if (e.payload) tick();
    });
    // The window closing ends the stream (the app stops ffmpeg).
    return () => {
      un.then((f) => f());
      unCal.then((f) => f());
      window.clearTimeout(timer);
    };
  }, []);

  return (
    <div style={{ position: "fixed", inset: 0, background: "#000" }}>
      {lead !== null && (
        <VisCanvas role="tv" showName={false} fixedSize={{ w: W, h: H }} leadMs={lead} onFrame={(c, label) => !calibrating.current && sink.current?.(c, label, words.current!(lyrics, clock.now()))} />
      )}
    </div>
  );
}
