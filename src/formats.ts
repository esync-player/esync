import type { CopyFormat, Track } from "./api";

export interface FormatInfo {
  value: CopyFormat;
  label: string;
  group: "Original" | "Lossless" | "MP3" | "AAC" | "Opus";
  /** Average bit rate of a lossy format, for size estimates. */
  kbps?: number;
  help: string;
}

const LOSSY_NOTE = "Lossless songs are converted; songs that are already MP3, AAC or Ogg are copied as they are.";

export const FORMATS: FormatInfo[] = [
  { value: "off", group: "Original", label: "Original files (no conversion)", help: "Songs are copied exactly as they are in your library." },
  { value: "flac_cd", group: "Lossless", label: "CD-quality FLAC (16-bit / 44.1 kHz)", help: "Hi-res FLAC is converted to CD quality, which the iPod's DAC can fully play. It usually saves half the space or more. CD-quality files and lossy files are copied as is." },
  { value: "mp3_320", group: "MP3", kbps: 320, label: "MP3 320 kbps", help: `The highest MP3 quality, about a third of a CD-quality FLAC. ${LOSSY_NOTE}` },
  { value: "mp3", group: "MP3", kbps: 245, label: "MP3 about 245 kbps (V0)", help: `Sounds the same as the original to almost everyone. ${LOSSY_NOTE}` },
  { value: "mp3_v2", group: "MP3", kbps: 190, label: "MP3 about 190 kbps (V2)", help: `Very good quality, a good balance of size and sound. ${LOSSY_NOTE}` },
  { value: "mp3_v5", group: "MP3", kbps: 130, label: "MP3 about 130 kbps (V5)", help: `Good for earbuds and the car, about half the size of V0. ${LOSSY_NOTE}` },
  { value: "mp3_v7", group: "MP3", kbps: 100, label: "MP3 about 100 kbps (V7)", help: `The smallest MP3s; fine for casual listening. ${LOSSY_NOTE}` },
  { value: "aac_256", group: "AAC", kbps: 256, label: "AAC 256 kbps (.m4a)", help: `Apple's format at iTunes Store quality. ${LOSSY_NOTE}` },
  { value: "aac_192", group: "AAC", kbps: 192, label: "AAC 192 kbps (.m4a)", help: `Very good quality in less space than MP3 at the same sound. ${LOSSY_NOTE}` },
  { value: "aac_128", group: "AAC", kbps: 128, label: "AAC 128 kbps (.m4a)", help: `Good quality in little space. ${LOSSY_NOTE}` },
  { value: "opus", group: "Opus", kbps: 160, label: "Opus 160 kbps", help: `Excellent quality. Opus uses more of the iPod's battery than MP3 or AAC. ${LOSSY_NOTE}` },
  { value: "opus_128", group: "Opus", kbps: 128, label: "Opus 128 kbps", help: `Very good quality. Opus uses more of the iPod's battery than MP3 or AAC. ${LOSSY_NOTE}` },
  { value: "opus_96", group: "Opus", kbps: 96, label: "Opus 96 kbps", help: `Good quality in very little space. Opus uses more of the iPod's battery than MP3 or AAC. ${LOSSY_NOTE}` },
  { value: "opus_64", group: "Opus", kbps: 64, label: "Opus 64 kbps", help: `The smallest option, still pleasant on earbuds. Opus uses more of the iPod's battery than MP3 or AAC. ${LOSSY_NOTE}` },
];

export function formatInfo(f: CopyFormat): FormatInfo {
  return FORMATS.find((x) => x.value === f) ?? FORMATS[0];
}

const LOSSLESS = new Set(["FLAC", "WAV", "AIFF", "AIF", "WV", "APE", "ALAC"]);

/** Roughly how big a song will be on the iPod in this format. */
export function estimateSize(t: Track, format: CopyFormat): number {
  const lossless = LOSSLESS.has(t.codec.toUpperCase());
  if (!lossless || format === "off") return t.size;
  if (format === "flac_cd") {
    const bits = Math.max(t.bits || 16, 16);
    const rate = Math.max(t.sample_rate || 44100, 44100);
    if (bits <= 16 && rate <= 48000 && t.codec.toUpperCase() === "FLAC") return t.size;
    return (t.size * 16 * 44100) / (bits * rate);
  }
  const kbps = formatInfo(format).kbps ?? 0;
  return t.duration_ms ? (t.duration_ms / 1000) * kbps * 125 : t.size / 4;
}
