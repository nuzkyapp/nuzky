import { projectDuration } from "./project";
import { US } from "./time";
import type { AudioLoudness, Canvas, Delivery, EncoderChoice, ExportModels, ExportRequest, FormatOffer, Project, TimeRange, VideoCodec } from "./types";

// What an export can be and what it starts from, for the desktop's export dialog and the phone's export screen
// (mobile/src/editor/export), so nothing here may reach for Tauri, the page or the store.

export const RESOLUTIONS = [
  { id: 720, label: "720p" },
  { id: 1080, label: "1080p" },
  { id: 1440, label: "1440p" },
  { id: 2160, label: "4K" },
];
export const FRAME_RATES = [24, 25, 30, 50, 60];
const NAMES: Record<number, string> = { 720: "HD", 1080: "FHD", 1440: "2K", 2160: "4K" };
/** What the shorter side `short` is called, short enough for a chip. */
export const resolutionName = (short: number) => NAMES[short] ?? `${short}p`;
/** A part starts this long, from the playhead, when no clip is selected. */
const PART_US = 10 * US;
/** The shortest part, a few frames at any frame rate an export offers. */
export const MIN_PART_US = 100_000;
export const NO_SOUND = "Nothing on the timeline makes a sound. Unmute a track or add a clip with sound.";
/**
 * The files the sound alone goes into, as `AudioFormat` in the engine's export.rs writes them, named by the extension.
 * `bytesPerSecond` is exact for WAV; FLAC keeps about 60 % of it for speech and music, M4A and MP3 are 192 kbps.
 */
export const AUDIO_FORMATS = [
  { id: "wav", label: "WAV", facts: "WAV · 24-bit · 48 kHz stereo", file: "WAV audio", bytesPerSecond: 48_000 * 2 * 3, exact: true },
  { id: "flac", label: "FLAC", facts: "FLAC · 24-bit · 48 kHz stereo", file: "FLAC audio", bytesPerSecond: 48_000 * 2 * 3 * 0.6, exact: false },
  { id: "m4a", label: "M4A", facts: "M4A · AAC 192 kbps · 48 kHz stereo", file: "M4A audio", bytesPerSecond: 192_000 / 8, exact: false },
  { id: "mp3", label: "MP3", facts: "MP3 · 192 kbps · 48 kHz stereo", file: "MP3 audio", bytesPerSecond: 192_000 / 8, exact: false },
] as const;
export type AudioFormat = (typeof AUDIO_FORMATS)[number]["id"];
export const LOUDNESS: { id: AudioLoudness; label: string; title?: string }[] = [
  { id: "project", label: "As in project" },
  { id: "podcast", label: "Podcast −16", title: "Up to −16 LUFS, as podcast apps expect" },
  { id: "social", label: "Social −14", title: "Up to −14 LUFS, where YouTube, Instagram and TikTok play" },
];
type PerQuality = Record<ExportRequest["quality"], number>;
/**
 * The formats of a video, as `VideoCodec` in the engine's encoder.rs. `software` and `hardware` are the bits per pixel
 * of each frame its encoders typically write; the real size depends on how much the picture moves, but not from most
 * hardware encoders of an MP4, which the engine gives this very bit rate.
 */
export const FORMATS: { id: VideoCodec; label: string; about: string; ext: "mp4" | "mov"; software: PerQuality; hardware: PerQuality }[] = [
  { id: "h264", label: "H.264", about: "MP4 · plays everywhere", ext: "mp4", software: { high: 0.12, recommended: 0.07, small: 0.035 }, hardware: { high: 0.26, recommended: 0.15, small: 0.085 } },
  { id: "hevc", label: "HEVC", about: "MP4 · newer devices", ext: "mp4", software: { high: 0.085, recommended: 0.05, small: 0.025 }, hardware: { high: 0.19, recommended: 0.11, small: 0.056 } },
  { id: "av1", label: "AV1", about: "MP4 · newest devices", ext: "mp4", software: { high: 0.11, recommended: 0.058, small: 0.028 }, hardware: { high: 0.19, recommended: 0.11, small: 0.056 } },
  { id: "prores_422", label: "ProRes 422", about: "MOV · for editing", ext: "mov", software: { high: 2, recommended: 1.2, small: 0.8 }, hardware: { high: 2, recommended: 1.2, small: 0.8 } },
  { id: "prores_4444", label: "ProRes 4444", about: "MOV · transparent background", ext: "mov", software: { high: 2.8, recommended: 2.8, small: 2.8 }, hardware: { high: 2.8, recommended: 2.8, small: 2.8 } },
];
/** The same for a hardware encoder that keeps a quality instead (`FormatOffer.byQuality`), AMD's and Intel's on Linux. */
const BY_QUALITY: Partial<Record<VideoCodec, PerQuality>> = {
  h264: { high: 0.12, recommended: 0.07, small: 0.035 },
  hevc: { high: 0.12, recommended: 0.067, small: 0.037 },
};
export const formatOf = (id: VideoCodec) => FORMATS.find((f) => f.id === id)!;
export const isProres = (id: VideoCodec) => formatOf(id).ext === "mov";
/** The flavour of ProRes 422 each quality writes. */
export const PRORES_422: Record<ExportRequest["quality"], string> = { high: "ProRes 422 HQ", recommended: "ProRes 422", small: "ProRes 422 LT" };
/** The least and the most megabits per second the bit rate is set to, as the engine's `check_options` takes it. */
export const MIN_MBPS = 0.1;
export const maxMbps = (id: VideoCodec) => (id === "av1" ? 100 : 500);
/** The bit rate set by hand as the format `id` takes it; null where it sets its own. */
export const bitrateFor = (id: VideoCodec, bitrate: number | null | undefined) => (bitrate && !isProres(id) ? Math.min(bitrate, maxMbps(id) * 1e6) : null);

/** The format the video goes out in: HDR is always HEVC. */
export const codecOf = (options: Pick<ExportRequest, "codec" | "hdr">): VideoCodec => (options.hdr ? "hevc" : options.codec);

/** Whether a hardware encoder writes it, as `Target::encoder` in the engine picks it; `offer` is what this computer has. */
export function inHardware(options: Pick<ExportRequest, "codec" | "hdr" | "encoder">, offer: FormatOffer | undefined) {
  if (!offer?.hardware || !offer.software) return !!offer?.hardware;
  return options.encoder === "auto" ? !options.hdr && options.codec !== "h264" : options.encoder === "hardware";
}

/** Bits per second of the picture: those set by hand, else what the format typically takes. */
export function videoBps(w: number, h: number, options: Pick<ExportRequest, "fps" | "quality" | "codec" | "hdr" | "encoder" | "bitrate">, offer?: FormatOffer) {
  const codec = codecOf(options);
  const byHand = bitrateFor(codec, options.bitrate);
  if (byHand) return byHand;
  const format = formatOf(codec);
  const hardware = (offer?.byQuality && BY_QUALITY[codec]) || format.hardware;
  return w * h * options.fps * (inHardware(options, offer) ? hardware : format.software)[options.quality];
}

/** The size of a file of `durationUs`, its sound at 192 kbps in MP4 and as 24-bit PCM in MOV. */
export function estimateBytes(w: number, h: number, options: Parameters<typeof videoBps>[2], durationUs: number, offer?: FormatOffer) {
  const sound = isProres(codecOf(options)) ? 48_000 * 2 * 24 : 192_000;
  return ((videoBps(w, h, options, offer) + sound) * (durationUs / US)) / 8;
}

/**
 * What each preset fixes, as `Delivery` in the engine's export.rs, which refuses anything else with it. `fps: null`
 * keeps the frame rate free, starting from the project's: YouTube wants the rate the video was shot at.
 */
export const PRESETS: { id: Delivery; label: string; ratio: [number, number]; resolution: number; fps: number | null }[] = [
  { id: "reels", label: "Reels & TikTok", ratio: [9, 16], resolution: 1080, fps: 30 },
  { id: "shorts", label: "YouTube Shorts", ratio: [9, 16], resolution: 1080, fps: null },
  { id: "youtube_1080p", label: "YouTube 1080p", ratio: [16, 9], resolution: 1080, fps: null },
  { id: "youtube_4k", label: "YouTube 4K", ratio: [16, 9], resolution: 2160, fps: null },
  { id: "instagram_feed", label: "Instagram feed", ratio: [4, 5], resolution: 1080, fps: 30 },
  { id: "square", label: "Square", ratio: [1, 1], resolution: 1080, fps: 30 },
];
/** The format of every export until someone picks another. */
const H264 = { codec: "h264", encoder: "auto", bitrate: null } satisfies Partial<ExportRequest>;
export const presetOf = (id: Delivery) => PRESETS.find((p) => p.id === id)!;
export const fits = (id: Delivery, canvas: { width: number; height: number }) => {
  const [w, h] = presetOf(id).ratio;
  return canvas.width * h === canvas.height * w;
};
/** The settings a preset sets when picked: its own size and frame rate, the project's rate where it keeps one, in H.264. */
export function presetOptions(id: Delivery, canvas: Canvas): Partial<ExportRequest> {
  const { resolution, fps } = presetOf(id);
  return { resolution, fps: fps ?? (FRAME_RATES.includes(canvas.fps) ? canvas.fps : 30), quality: "recommended", preset: id, ...H264 };
}
/** The size of the video a preset writes, "1080 × 1920", with the frame rate it fixes. */
export function presetSize({ ratio: [width, height], resolution, fps }: (typeof PRESETS)[number]) {
  const { w, h } = outputSize({ width, height }, resolution);
  return `${w} × ${h}${fps ? ` · ${fps} fps` : ""}`;
}

/** Output size for a short side, keeping the canvas aspect and even dimensions. */
export function outputSize(canvas: Pick<Canvas, "width" | "height">, shortSide: number) {
  const short = Math.min(canvas.width, canvas.height);
  const long = Math.round((Math.max(canvas.width, canvas.height) * shortSide) / short / 2) * 2;
  return canvas.width <= canvas.height ? { w: shortSide, h: long } : { w: long, h: shortSide };
}

/** 1m05s, a time in a file name. */
const stamp = (us: number) => `${Math.floor(us / US / 60)}m${String(Math.floor(us / US) % 60).padStart(2, "0")}s`;
/** `name` with the times of `part`, for the file of a part. */
export const partName = (name: string, part: TimeRange | null) => (part ? `${name} ${stamp(part.startUs)}-${stamp(part.endUs)}` : name);

/** `part` inside a video `duration` long, at least `MIN_PART_US` where the video is. */
export function fitPart(part: TimeRange, duration: number): TimeRange {
  const endUs = Math.min(part.endUs, duration);
  const startUs = Math.max(0, Math.min(part.startUs, endUs - MIN_PART_US));
  return { startUs, endUs: Math.min(duration, Math.max(endUs, startUs + MIN_PART_US)) };
}

/** What the part starts as: the time the selected clips take on the timeline, else 10 s from the playhead. */
export function defaultPart(project: Project, selection: string[], timeUs: number): TimeRange {
  const duration = projectDuration(project);
  const picked = project.tracks.flatMap((t) => t.clips).filter((c) => selection.includes(c.id));
  if (picked.length) {
    return fitPart({ startUs: Math.min(...picked.map((c) => c.startUs)), endUs: Math.max(...picked.map((c) => c.startUs + c.durationUs)) }, duration);
  }
  const startUs = Math.max(0, Math.min(timeUs, duration - PART_US));
  return fitPart({ startUs, endUs: startUs + PART_US }, duration);
}

/** Whether a clip with sound plays inside the timeline on an unmuted track above zero volume, as the engine's `heard_clips` asks. */
export function heard(project: Project) {
  const end = projectDuration(project);
  const withSound = new Set(project.assets.filter((a) => a.hasAudio && a.kind !== "image").map((a) => a.id));
  const plays = (c: Project["tracks"][number]["clips"][number]) =>
    c.content.type === "media" && c.content.volume > 0 && withSound.has(c.content.assetId) && c.startUs < end && c.startUs + c.durationUs > 0;
  return project.tracks.some((t) => !t.muted && t.kind !== "text" && t.clips.some(plays));
}

/** What the export remembers for the next one. */
export type SavedOptions = Partial<
  Pick<ExportRequest, "quality" | "srt" | "chapters" | "hdr" | "codec" | "encoder" | "bitrate"> & { resolution: number | null; preset: Delivery | null }
>;

/** The format, encoder and bit rate the last export used. */
export function savedFormat(saved: SavedOptions | null): Pick<ExportRequest, "codec" | "encoder" | "bitrate"> {
  const encoders: EncoderChoice[] = ["auto", "hardware", "software"];
  return {
    codec: FORMATS.find((f) => f.id === saved?.codec)?.id ?? "h264",
    encoder: encoders.find((e) => e === saved?.encoder) ?? "auto",
    bitrate: typeof saved?.bitrate === "number" ? saved.bitrate : null,
  };
}

/**
 * A canvas that exports at its own resolution: one whose quality someone chose for the project, or one above 1080p,
 * when an export resolution matches it.
 */
export function ownResolution(canvas: Canvas) {
  const short = Math.min(canvas.width, canvas.height);
  return (canvas.qualityChosen || short > 1080) && RESOLUTIONS.some((r) => r.id === short);
}

/** The settings the last export used, or the project's own; `asked`'s preset where the video fits it. */
export function startOptions(canvas: Canvas, saved: SavedOptions | null, asked: Delivery | null): ExportRequest {
  const short = Math.min(canvas.width, canvas.height);
  // The .srt and chapters files are the export screen's own choice, so the export from the phone's page stays the video alone.
  const fallback: ExportRequest = {
    resolution: RESOLUTIONS.some((r) => r.id === short) ? short : 1080,
    fps: FRAME_RATES.includes(canvas.fps) ? canvas.fps : 30,
    quality: "recommended",
    preset: null,
    srt: false,
    chapters: false,
    hdr: false,
    ...H264,
    audioOnly: false,
    audioLoudness: "project",
  };
  // A project made in 4K, or whose quality was chosen, exports at it: the remembered resolution, and a preset of
  // another resolution or frame rate, are for the others.
  const own = ownResolution(canvas);
  const options = { ...fallback, ...(!own && saved?.resolution && { resolution: saved.resolution }), ...(saved?.quality && { quality: saved.quality }) };
  // The preset comes back where it applies; a project in another format starts from its own settings.
  const preset =
    asked ??
    PRESETS.find((p) => p.id === saved?.preset && (!own || (p.resolution === short && (!canvas.qualityChosen || p.fps === null || p.fps === canvas.fps))))?.id;
  return preset && fits(preset, canvas) ? { ...options, ...presetOptions(preset, canvas), quality: options.quality } : options;
}

/**
 * `options` with `patch`: another resolution or a frame rate the preset fixes is no longer the preset; quality and the
 * format may change within it. A quality takes the place of a bit rate set by hand, and another format starts with its
 * own encoder.
 */
export function changeOptions(options: ExportRequest, patch: Partial<ExportRequest>): ExportRequest {
  const next = {
    ...options,
    ...(patch.quality && { bitrate: null }),
    ...(patch.codec && { encoder: "auto" as const, ...(isProres(patch.codec) && { bitrate: null }) }),
    ...patch,
  };
  const preset = next.preset && presetOf(next.preset);
  if (preset && (next.resolution !== preset.resolution || (preset.fps !== null && next.fps !== preset.fps))) next.preset = null;
  return next;
}

/**
 * What to remember of `next`, which `patch` made. A project's own resolution (4K, or the quality chosen for it) is not a
 * choice to remember for the others; one picked for the export is.
 */
export function rememberOptions(canvas: Canvas, next: ExportRequest, patch: Partial<ExportRequest>, saved: SavedOptions | null): SavedOptions {
  const resolution = patch.resolution ?? (ownResolution(canvas) ? saved?.resolution : next.resolution);
  return { resolution, quality: next.quality, preset: next.preset ?? null, srt: next.srt, chapters: next.chapters, hdr: next.hdr, codec: next.codec, encoder: next.encoder, bitrate: next.bitrate };
}

/** What Export downloads before it renders, as the clips' backgrounds, a person in a 3D graphic, eye contact, split sound, enhanced clips and cut out objects need it. */
export function downloadNote({ background, eyes, separation, enhance, object, sizeMb }: ExportModels) {
  const models = [background && "person", eyes && "face", separation && "voice separation", enhance && "enhancing", object && "object"].filter((m) => m !== false);
  const what =
    models.length > 1
      ? `the ${models.slice(0, -1).join(", ")} and ${models.at(-1)} models the video needs`
      : background
        ? "the person model the video needs"
        : eyes
          ? "the face models eye contact needs"
          : enhance
            ? "the model enhanced clips need"
            : object
              ? "the model a cut out object needs"
              : "the voice separation model the split sound needs";
  return `Export first downloads ${what} (${sizeMb} MB, once).`;
}
