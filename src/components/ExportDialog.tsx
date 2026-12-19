import { useEffect, useRef, useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { AlertCircle, AlertTriangle, AudioLines, CheckCircle2, ChevronDown, Sun, X } from "lucide-react";
import { api, errorText, plainError } from "../lib/api";
import { formatLabel } from "../lib/presets";
import { closeExport, useCover } from "../lib/cover";
import { askExportPath } from "../lib/exportFolder";
import { useChapterList } from "../lib/chapters";
import { cancelExport, copyError, failedText, ranText, runBeforeExport, skippedText, usePlugins, type PassReport } from "../lib/plugins";
import { currentEpoch, projectDuration, stopAiRun, useEditor } from "../lib/store";
import { CoverExport } from "./cover/CoverExport";
import { TimelineExport } from "./TimelineExport";
import { LogsButton } from "./Feedback";
import { FormatShape } from "./home/Home";
import { US, clock, formatTime, lengthText, parseClock } from "../lib/time";
import type { AudioLoudness, Canvas, Delivery, ExportModels, ExportRequest, Project, RecapInfo, TimeRange } from "../lib/types";
import { Button, Checkbox, IconButton, Menu, type MenuEntry, Notice, NumberInput, ProgressBar, Segmented, trapTab } from "./ui";

export const RESOLUTIONS = [
  { id: 720, label: "720p" },
  { id: 1080, label: "1080p" },
  { id: 1440, label: "1440p" },
  { id: 2160, label: "4K" },
];
export const FRAME_RATES = [24, 25, 30, 50, 60];
export const QUALITIES: { id: ExportRequest["quality"]; label: string; bitsPerPixel: number }[] = [
  { id: "high", label: "High", bitsPerPixel: 0.12 },
  { id: "recommended", label: "Recommended", bitsPerPixel: 0.07 },
  { id: "small", label: "Smaller file", bitsPerPixel: 0.035 },
];
const AUDIO_BPS = 192_000;
/** HDR's HEVC against H.264 at the same quality: half the video bits on a 20 s camera clip at 1080p. */
const HDR_BITS = 0.5;
const STORAGE_KEY = "nuzky.export";
const NO_CAPTIONS = "No captions yet. Make them in the Captions tab first.";
const NO_CHAPTERS = "No chapters yet. Suggest them in the Transcript tab first.";
const WHOLE_ONLY = "Saved only with the whole video.";
/** A part starts this long, from the playhead, when no clip is selected. */
const PART_US = 10 * US;
/** The shortest part, a few frames at any frame rate the dialog offers. */
const MIN_PART_US = 100_000;
const NO_SOUND = "Nothing on the timeline makes a sound. Unmute a track or add a clip with sound.";
/**
 * The files the sound alone goes into, as `AudioFormat` in the engine's export.rs writes them, named by the extension.
 * `bytesPerSecond` is exact for WAV; FLAC keeps about 60 % of it for speech and music, M4A and MP3 are 192 kbps.
 */
const AUDIO_FORMATS = [
  { id: "wav", label: "WAV", facts: "WAV · 24-bit · 48 kHz stereo", file: "WAV audio", bytesPerSecond: 48_000 * 2 * 3, exact: true },
  { id: "flac", label: "FLAC", facts: "FLAC · 24-bit · 48 kHz stereo", file: "FLAC audio", bytesPerSecond: 48_000 * 2 * 3 * 0.6, exact: false },
  { id: "m4a", label: "M4A", facts: "M4A · AAC 192 kbps · 48 kHz stereo", file: "M4A audio", bytesPerSecond: 192_000 / 8, exact: false },
  { id: "mp3", label: "MP3", facts: "MP3 · 192 kbps · 48 kHz stereo", file: "MP3 audio", bytesPerSecond: 192_000 / 8, exact: false },
] as const;
type AudioFormat = (typeof AUDIO_FORMATS)[number]["id"];
const LOUDNESS: { id: AudioLoudness; label: string; title?: string }[] = [
  { id: "project", label: "As in project" },
  { id: "podcast", label: "Podcast −16", title: "Levelled to −16 LUFS, as podcast apps expect" },
  { id: "social", label: "Social −14", title: "Levelled to −14 LUFS, where YouTube, Instagram and TikTok play" },
];
const AUDIO_KEY = "nuzky.export.audio";

/** The format and loudness the last export of the sound alone used. */
function savedAudio(): { format: AudioFormat; loudness: AudioLoudness } {
  try {
    const saved = JSON.parse(localStorage.getItem(AUDIO_KEY) ?? "null") as { format?: string; loudness?: string } | null;
    return {
      format: AUDIO_FORMATS.find((f) => f.id === saved?.format)?.id ?? "wav",
      loudness: LOUDNESS.find((l) => l.id === saved?.loudness)?.id ?? "project",
    };
  } catch {
    return { format: "wav", loudness: "project" };
  }
}

/** Whether the files a question named ("reel.srt and reel.chapters.txt") end with the chapters file of `video`. */
const namesChapters = (names: string, video: string) => {
  const chapters = `${fileName(video).replace(/\.[^.]*$/, "")}.chapters.txt`;
  return names === chapters || names.endsWith(` and ${chapters}`);
};

/** "off" when the recap ends without its nuzky.app card. */
const RECAP_END_CARD_KEY = "nuzky.recap.endCard";
/**
 * What each preset fixes, as `Delivery` in the engine's export.rs, which refuses anything else with it. `fps: null`
 * keeps the frame rate free, starting from the project's: YouTube wants the rate the video was shot at.
 */
const PRESETS: { id: Delivery; label: string; ratio: [number, number]; resolution: number; fps: number | null }[] = [
  { id: "reels", label: "Reels & TikTok", ratio: [9, 16], resolution: 1080, fps: 30 },
  { id: "shorts", label: "YouTube Shorts", ratio: [9, 16], resolution: 1080, fps: null },
  { id: "youtube_1080p", label: "YouTube 1080p", ratio: [16, 9], resolution: 1080, fps: null },
  { id: "youtube_4k", label: "YouTube 4K", ratio: [16, 9], resolution: 2160, fps: null },
  { id: "instagram_feed", label: "Instagram feed", ratio: [4, 5], resolution: 1080, fps: 30 },
  { id: "square", label: "Square", ratio: [1, 1], resolution: 1080, fps: 30 },
];
const presetOf = (id: Delivery) => PRESETS.find((p) => p.id === id)!;
const fits = (id: Delivery, canvas: Canvas) => {
  const [w, h] = presetOf(id).ratio;
  return canvas.width * h === canvas.height * w;
};
function blockedReason(id: Delivery | null | undefined, canvas: Canvas) {
  if (!id || fits(id, canvas)) return null;
  const { label, ratio } = presetOf(id);
  return `${label} needs a ${ratio.join(":")} video. Switch Ratio under the preview to ${ratio.join(":")}.`;
}
/** The settings a preset sets when picked: its own size and frame rate, the project's rate where it keeps one. */
function presetOptions(id: Delivery, canvas: Canvas): Partial<ExportRequest> {
  const { resolution, fps } = presetOf(id);
  return { resolution, fps: fps ?? (FRAME_RATES.includes(canvas.fps) ? canvas.fps : 30), quality: "recommended", preset: id };
}

/** Output size for a short side, keeping the canvas aspect and even dimensions. */
export function outputSize(canvas: Canvas, shortSide: number) {
  const short = Math.min(canvas.width, canvas.height);
  const long = Math.round((Math.max(canvas.width, canvas.height) * shortSide) / short / 2) * 2;
  return canvas.width <= canvas.height ? { w: shortSide, h: long } : { w: long, h: shortSide };
}

/** Typical H.264 bitrates at these CRFs, and HEVC's for HDR; real size depends on how much the picture moves. */
export function estimateBytes(w: number, h: number, fps: number, quality: ExportRequest["quality"], durationUs: number, hdr = false) {
  const bpp = QUALITIES.find((q) => q.id === quality)!.bitsPerPixel * (hdr ? HDR_BITS : 1);
  return ((w * h * fps * bpp + AUDIO_BPS) * (durationUs / US)) / 8;
}

const fileName = (path: string) => path.split(/[\\/]/).pop() || path;
/** The project's name as a file name. */
const safeName = (name: string) => name.replace(/[\\/:*?"<>|]+/g, "-").trim() || "Nuzky export";
/** 0:12.40: the part's ends in hundredths, so a typed hundredth is not dropped. */
const partTime = (us: number) => clock(us, 2);
/** 1m05s, a time in a file name. */
const stamp = (us: number) => `${Math.floor(us / US / 60)}m${String(Math.floor(us / US) % 60).padStart(2, "0")}s`;

/** `part` inside a video `duration` long, at least `MIN_PART_US` where the video is. */
function fitPart(part: TimeRange, duration: number): TimeRange {
  const endUs = Math.min(part.endUs, duration);
  const startUs = Math.max(0, Math.min(part.startUs, endUs - MIN_PART_US));
  return { startUs, endUs: Math.min(duration, Math.max(endUs, startUs + MIN_PART_US)) };
}

/** What the part starts as: the time the selected clips take on the timeline, else 10 s from the playhead. */
function defaultPart(project: Project, selection: string[], timeUs: number): TimeRange {
  const duration = projectDuration(project);
  const picked = project.tracks.flatMap((t) => t.clips).filter((c) => selection.includes(c.id));
  if (picked.length) {
    return fitPart({ startUs: Math.min(...picked.map((c) => c.startUs)), endUs: Math.max(...picked.map((c) => c.startUs + c.durationUs)) }, duration);
  }
  const startUs = Math.max(0, Math.min(timeUs, duration - PART_US));
  return fitPart({ startUs, endUs: startUs + PART_US }, duration);
}

/** Whether a clip with sound plays inside the timeline on an unmuted track above zero volume, as the engine's `heard_clips` asks. */
function heard(project: Project) {
  const end = projectDuration(project);
  const withSound = new Set(project.assets.filter((a) => a.hasAudio && a.kind !== "image").map((a) => a.id));
  const plays = (c: Project["tracks"][number]["clips"][number]) =>
    c.content.type === "media" && c.content.volume > 0 && withSound.has(c.content.assetId) && c.startUs < end && c.startUs + c.durationUs > 0;
  return project.tracks.some((t) => !t.muted && t.kind !== "text" && t.clips.some(plays));
}

export function formatBytes(b: number) {
  if (b >= 1e9) return `${(b / 1e9).toFixed(1)} GB`;
  return `${Math.max(1, Math.round(b / 1e6))} MB`;
}

function savedOptions() {
  try {
    return JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "null") as Partial<ExportRequest> | null;
  } catch {
    return null;
  }
}

/**
 * A canvas that exports at its own resolution: one whose quality someone chose in the top bar, or one above 1080p,
 * when an export resolution matches it.
 */
function ownResolution(canvas: Canvas) {
  const short = Math.min(canvas.width, canvas.height);
  return (canvas.qualityChosen || short > 1080) && RESOLUTIONS.some((r) => r.id === short);
}

/** The settings the last export used, or the project's own; `asked`'s preset where the video fits it. */
export function loadOptions(canvas: Canvas, asked: Delivery | null): ExportRequest {
  const short = Math.min(canvas.width, canvas.height);
  // The .srt and chapters files are the dialog's own choice, so the export from the phone stays the video alone.
  const fallback: ExportRequest = {
    resolution: RESOLUTIONS.some((r) => r.id === short) ? short : 1080,
    fps: FRAME_RATES.includes(canvas.fps) ? canvas.fps : 30,
    quality: "recommended",
    preset: null,
    srt: false,
    chapters: false,
    hdr: false,
    audioOnly: false,
    audioLoudness: "project",
  };
  try {
    const saved = savedOptions();
    // A project made in 4K, or whose quality was chosen, exports at it: the remembered resolution, and a preset of
    // another resolution or frame rate, are for the others.
    const own = ownResolution(canvas);
    const options = { ...fallback, ...(!own && saved?.resolution && { resolution: saved.resolution }), ...(saved?.quality && { quality: saved.quality }) };
    // The preset comes back where it applies; a project in another format starts from its own settings.
    const preset =
      asked ??
      PRESETS.find((p) => p.id === saved?.preset && (!own || (p.resolution === short && (!canvas.qualityChosen || p.fps === null || p.fps === canvas.fps))))?.id;
    return preset && fits(preset, canvas) ? { ...options, ...presetOptions(preset, canvas), quality: options.quality } : options;
  } catch {
    return fallback;
  }
}

/**
 * Export… after the save panel: the plugins the user turned on for export run first, then the video exports what they
 * left. Resolves whether the export started; Cancel export while the plugins run starts none.
 */
export async function exportVideo(path: string, options: ExportRequest, epoch: string | undefined, replace: boolean, credits: boolean, captions = false, chapters = false) {
  useEditor.setState({ exportJobId: null });
  if (!(await runBeforeExport())) return false;
  useEditor.setState({ exportJobId: await api.startExport(path, options, epoch, replace, credits, captions, chapters) });
  return true;
}

/**
 * The person and face models exporting the open project downloads first, asked again when the project changes and when
 * a download ends; null until known for the project open now.
 */
function useExportModels(asked: boolean) {
  const project = useEditor((s) => s.snap?.project);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const ended = useEditor((s) => Object.values(s.jobs).filter((j) => (j.kind === "export" || j.kind === "vision-models") && j.status !== "running").length);
  const [known, setKnown] = useState<{ epoch: string | undefined; models: ExportModels | null }>({ epoch: undefined, models: null });
  useEffect(() => {
    if (!asked || !project) return;
    let live = true;
    const asking = currentEpoch();
    api.exportModels(asking).then(
      (models) => live && asking === currentEpoch() && setKnown({ epoch: asking, models }),
      () => live && setKnown({ epoch: asking, models: null }),
    );
    return () => {
      live = false;
    };
  }, [asked, project, ended]);
  const models = asked && known.epoch === epoch ? known.models : null;
  return models?.background || models?.eyes ? models : null;
}

/** What Export downloads before it renders, as the clips' backgrounds and eye contact need it. */
function downloadNote({ background, eyes, sizeMb }: ExportModels) {
  const what = background && eyes ? "the person and face models the backgrounds and eye contact need" : background ? "the person model the backgrounds need" : "the face models eye contact needs";
  return `Export first downloads ${what} (${sizeMb} MB, once).`;
}

function usePluginBeforeExport() {
  const name = usePlugins((s) => (s.exportWaits ? (s.pass === "export" ? (s.list?.find((p) => p.id === s.running)?.name ?? "") : "") : null));
  const index = usePlugins((s) => s.step?.index ?? 0);
  const total = usePlugins((s) => s.step?.total ?? 0);
  const progress = useEditor((s) =>
    name ? (Object.values(s.jobs).find((j) => j.kind === "agent" && j.status === "running" && j.label === "Running a plugin")?.progress ?? 0) : 0,
  );
  return name === null ? null : { name, index, total, progress };
}

function PassNotes({ report }: { report: PassReport }) {
  if (!report.results.length && !report.skipped) return null;
  return (
    <ul className="flex flex-col gap-1.5" aria-label="Plugins before export">
      {report.results.map((r, i) =>
        r.did === "failed" ? (
          <li key={i} className="flex items-start gap-1.5 text-[12px] text-fg">
            <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
            <span className="min-w-0 flex-1">{failedText(r, "")}</span>
            <Button variant="ghost" className="-my-1 h-6 shrink-0 px-1.5 text-[12px] text-accent! hover:text-accent!" onClick={() => copyError(r.error)}>
              Copy error
            </Button>
          </li>
        ) : (
          <li key={i} className="pl-5 text-[12px] text-muted">
            {ranText(r, "")}
          </li>
        ),
      )}
      {report.skipped && (
        <li className="flex items-start gap-1.5 text-[12px] text-fg">
          <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
          {skippedText(report.skipped, "")}
        </li>
      )}
    </ul>
  );
}

export function ExportDialog() {
  const open = useEditor((s) => s.exportOpen);
  const before = usePluginBeforeExport();
  const report = usePlugins((s) => s.report);
  const project = useEditor((s) => s.snap?.project);
  const jobId = useEditor((s) => s.exportJobId);
  const job = useEditor((s) => (s.exportJobId ? s.jobs[s.exportJobId] : undefined));
  const [options, setOptions] = useState<ExportRequest | null>(null);
  /** The video, its sound alone, the cut for another editor, the cover or a recap: in the cover editor the dialog opens on the cover. */
  const [what, setWhat] = useState<"video" | "audio" | "timeline" | "cover" | "recap">("video");
  const [audio, setAudio] = useState(savedAudio);
  /** The whole timeline, or only `part` of it, goes into the video or the sound alone. */
  const [range, setRange] = useState<"whole" | "part">("whole");
  const [part, setPart] = useState<TimeRange>({ startUs: 0, endUs: 0 });
  const audioFormat = AUDIO_FORMATS.find((f) => f.id === audio.format)!;
  const chooseAudio = (patch: Partial<typeof audio>) => {
    const next = { ...audio, ...patch };
    setAudio(next);
    localStorage.setItem(AUDIO_KEY, JSON.stringify(next));
  };
  const askedRecap = useEditor((s) => s.exportRecap);
  /** The AI run the recap shows, or null for everything cut since the import. */
  const [recapRun, setRecapRun] = useState<string | null>(null);
  const [recap, setRecap] = useState<{ info: RecapInfo | null; error: string | null }>({ info: null, error: null });
  const [endCard, setEndCard] = useState(() => localStorage.getItem(RECAP_END_CARD_KEY) !== "off");
  /** AI runs kept in the project's versions, newest first, for Shows. */
  const [runs, setRuns] = useState<{ runId: string; label: string; atMs: number }[]>([]);
  const [runMenu, setRunMenu] = useState<{ x: number; y: number; width: number; keyboard: boolean } | null>(null);
  const runButton = useRef<HTMLButtonElement>(null);
  /** What the Cover side would write, for the line under the title. */
  const [coverFacts, setCoverFacts] = useState("");
  /** What the Timeline side would write, for the line under the title. */
  const [timelineFacts, setTimelineFacts] = useState("");
  const [error, setError] = useState<string | null>(null);
  /** The file asked for already exists; Replace exports over it. */
  const [exists, setExists] = useState<string | null>(null);
  /** The credits file the video's CC BY sounds and footage bring is already there; Replace writes over it. */
  const [creditsExist, setCreditsExist] = useState<string | null>(null);
  /** The .srt files are already there ("reel.cs.srt and reel.en.srt"); Replace writes over them. */
  const [captionsExist, setCaptionsExist] = useState<{ names: string; many: boolean } | null>(null);
  /** The .srt files the captions would be saved as beside the video; none without captions. */
  const [captionNames, setCaptionNames] = useState<string[]>([]);
  const chapterList = useChapterList();
  /** The .srt files Export .srt only saved. */
  const [savedCaptions, setSavedCaptions] = useState<string[] | null>(null);
  /**
   * `what` the export `job` writes, once it started. `srt`: Export .srt only, which saves the captions alone. `captions`: the .srt files
   * going beside the video, `chapters` the chapters file.
   */
  const last = useRef<{ what: "video" | "audio" | "recap"; job?: string | null; srt: boolean; path: string; replace: boolean; credits: boolean; captions: string[]; chapters: boolean; replaceCaptions: boolean; replaceChapters: boolean; part: TimeRange | null } | null>(null);
  const startedAt = useRef(0);
  const dialog = useRef<HTMLDivElement>(null);
  const [presetMenu, setPresetMenu] = useState<{ x: number; y: number; width: number; keyboard: boolean } | null>(null);
  const presetButton = useRef<HTMLButtonElement>(null);
  /** Why this video cannot export in HDR; null when it can, undefined while its clips are being looked at. */
  const [hdrUnavailable, setHdrUnavailable] = useState<string | null | undefined>(undefined);
  const running = job?.status === "running";
  const download = useExportModels(open && what === "video");

  // Options start from the project each time the dialog opens; preset, resolution, quality, .srt and HDR are remembered.
  useEffect(() => {
    const { snap, exportPreset } = useEditor.getState();
    if (open && snap) {
      const saved = savedOptions();
      setOptions({ ...loadOptions(snap.project.canvas, exportPreset), srt: saved?.srt === true, chapters: saved?.chapters === true, hdr: saved?.hdr === true });
    }
    if (open && exportPreset) useEditor.setState({ exportPreset: null });
    // Reopened on an export it started, the dialog shows what that export writes, so Retry writes the same.
    const { exportJobId, selection, timeUs } = useEditor.getState();
    const reopened = exportJobId && last.current?.job === exportJobId ? last.current : null;
    if (open) setWhat(useCover.getState().open ? "cover" : (reopened?.what ?? "video"));
    // Each export starts from the whole video; a part starts on the selected clips or at the playhead.
    if (open && snap) {
      setRange(reopened?.part ? "part" : "whole");
      setPart(reopened?.part ?? defaultPart(snap.project, selection, timeUs));
    }
  }, [open]);

  // A run card's Export recap opens the dialog on the recap of its run.
  useEffect(() => {
    if (!open || !askedRecap) return;
    setWhat("recap");
    setRecapRun(askedRecap.runId);
    useEditor.setState({ exportRecap: null });
  }, [open, askedRecap]);

  useEffect(() => {
    if (!open || what !== "recap") return;
    let live = true;
    setRecap({ info: null, error: null });
    api.recapInfo(recapRun, currentEpoch()).then(
      (info) => live && setRecap({ info, error: null }),
      (e) => live && setRecap({ info: null, error: errorText(e) }),
    );
    return () => {
      live = false;
    };
  }, [open, what, recapRun]);

  useEffect(() => {
    if (!open || what !== "recap") return;
    let live = true;
    api.listVersions(200).then(
      (versions) => {
        const seen = new Set<string>();
        const found = versions.flatMap((v) => (v.runId && !seen.has(v.runId) && seen.add(v.runId) ? [{ runId: v.runId, label: v.label, atMs: v.atMs }] : []));
        if (live) setRuns(found.slice(0, 8));
      },
      () => live && setRuns([]),
    );
    return () => {
      live = false;
    };
  }, [open, what]);

  // The .srt files beside a video named after the project, asked again when the captions tracks change.
  const captionTracks = useEditor((s) =>
    s.snap?.project.tracks
      .filter((t) => t.kind === "text" && t.name === "Captions")
      .map((t) => `${t.id}:${t.translation ?? ""}:${t.clips.length}`)
      .join(),
  );
  const projectName = project?.name;
  useEffect(() => {
    if (!open || projectName === undefined) return;
    let live = true;
    api.captionFiles(`${safeName(projectName)}.mp4`).then(
      (files) => live && setCaptionNames(files.map(fileName)),
      () => live && setCaptionNames([]),
    );
    return () => {
      live = false;
    };
  }, [open, projectName, captionTracks]);

  // Whether the clips the video shows were filmed in HDR, asked again when what it shows changes.
  const shownMedia = useEditor((s) =>
    s.snap?.project.tracks
      .filter((t) => !t.hidden)
      .flatMap((t) => t.clips.map((c) => (c.content.type === "media" ? `${c.content.assetId}:${c.content.log ?? ""}` : "")))
      .join(),
  );
  useEffect(() => {
    if (!open || shownMedia === undefined) return;
    let live = true;
    api.exportHdrUnavailable().then(
      (why) => live && setHdrUnavailable(why),
      (e) => live && setHdrUnavailable(plainError(errorText(e))),
    );
    return () => {
      live = false;
    };
  }, [open, shownMedia]);

  const close = closeExport;
  useEffect(() => {
    if (open) return;
    setError(null);
    setExists(null);
    setCreditsExist(null);
    setCaptionsExist(null);
    setSavedCaptions(null);
  }, [open]);

  const ready = open && options !== null;
  useEffect(() => {
    if (!ready) return;
    // Closing returns focus to what opened the dialog: Export, the top bar job or a toast.
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialog.current?.querySelector<HTMLElement>("[data-autofocus]")?.focus();
    return () => opener?.focus();
  }, [ready]);

  useEffect(() => {
    if (!open) return;
    // Esc closes the dialog; while an export runs, Cancel export and Keep editing say what happens to it.
    const onKey = (e: KeyboardEvent) => {
      // The preset and run menus close on their own Esc, and the dialog stays; a time being typed goes back to what it was.
      if (e.key !== "Escape" || presetMenu || runMenu || (e.target instanceof HTMLInputElement && e.target.type === "text")) return;
      e.stopPropagation();
      if ((!running && !before) || what === "cover" || what === "timeline") close();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }); // re-bound each render so `close` sees the current job

  const jobFailed = job?.status === "failed" ? job.message : null;
  // A file that appeared at the destination while rendering is asked about like one that was there before.
  const appeared = !exists && jobFailed?.startsWith("OUTPUT_EXISTS") && last.current ? last.current.path : null;
  const replacing = exists ?? appeared;
  const asking = creditsExist ?? captionsExist?.names ?? (replacing && fileName(replacing));
  const askingMany = !creditsExist && !!captionsExist?.many;
  // The question replaces the buttons that were focused, so focus moves to its safe answer.
  useEffect(() => {
    if (asking) dialog.current?.querySelector<HTMLElement>("[data-autofocus]")?.focus();
  }, [asking]);

  if (!open || !project || !options) return null;
  const duration = projectDuration(project);
  /** The part that goes into the file, kept inside the video when it got shorter meanwhile; null for all of it. */
  const span = range === "part" ? fitPart(part, duration) : null;
  const length = span ? span.endUs - span.startUs : duration;
  const size = outputSize(project.canvas, options.resolution);
  const setOption = (patch: Partial<ExportRequest>) => {
    const next = { ...options, ...patch };
    // Another resolution or a frame rate the preset fixes is no longer the preset; quality may change within it.
    const preset = next.preset && presetOf(next.preset);
    if (preset && (next.resolution !== preset.resolution || (preset.fps !== null && next.fps !== preset.fps))) next.preset = null;
    setOptions(next);
    // A project's own resolution (4K, or the quality chosen in the top bar) is not a choice to remember for the others;
    // one picked here is.
    const resolution = patch.resolution ?? (ownResolution(project.canvas) ? savedOptions()?.resolution : next.resolution);
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ resolution, quality: next.quality, preset: next.preset ?? null, srt: next.srt, chapters: next.chapters, hdr: next.hdr }));
  };
  // A remembered HDR applies only to a video that can export in HDR.
  const hdr = options.hdr && hdrUnavailable === null;
  const blocked = blockedReason(options.preset, project.canvas);
  const presetItem = (p: (typeof PRESETS)[number]): MenuEntry => {
    const reason = blockedReason(p.id, project.canvas);
    const size = outputSize({ ...project.canvas, width: p.ratio[0], height: p.ratio[1] }, p.resolution);
    return {
      label: p.label,
      icon: <FormatShape width={p.ratio[0]} height={p.ratio[1]} size={14} />,
      shortcut: reason ? `Needs ${p.ratio.join(":")}` : `${size.w}×${size.h}${p.fps ? ` · ${p.fps} fps` : ""}`,
      checked: options.preset === p.id,
      disabled: reason,
      run: () => options.preset !== p.id && setOption(presetOptions(p.id, project.canvas)),
    };
  };
  const group = (items: MenuEntry[]): MenuEntry[] => (items.length ? ["separator", ...items] : []);
  const presetItems: MenuEntry[] = [
    { label: "Custom", checked: !options.preset, run: () => setOption({ preset: null }) },
    ...group(PRESETS.filter((p) => fits(p.id, project.canvas)).map(presetItem)),
    ...group(PRESETS.filter((p) => !fits(p.id, project.canvas)).map(presetItem)),
  ];

  const failedWith = (e: unknown, path: string) => {
    const text = errorText(e);
    const captions = /^CAPTIONS_EXIST: (.+) already exist(s?)/.exec(text);
    if (text.startsWith("DESTINATION_EXISTS")) setExists(path);
    else if (text.startsWith("CREDITS_EXIST")) setCreditsExist(/^CREDITS_EXIST: (.+) already exists/.exec(text)?.[1] ?? "The credits file");
    else if (captions) setCaptionsExist({ names: captions[1], many: captions[2] === "" });
    else setError(text);
  };
  const reset = () => {
    setError(null);
    setExists(null);
    setCreditsExist(null);
    setCaptionsExist(null);
    setSavedCaptions(null);
  };
  /** Another file of the sound alone is another export: the question or failure of the one before goes with it. */
  const chooseSound = (patch: Partial<typeof audio>) => {
    reset();
    last.current = null;
    if (jobId && !running) useEditor.setState({ exportJobId: null });
    chooseAudio(patch);
  };

  /**
   * `epoch`: the project the export was asked for, taken before any wait. `replace`: overwriting the file was confirmed;
   * `credits`, `replaceCaptions` and `replaceChapters`: overwriting the credits, .srt or chapters files beside it was,
   * which is asked on its own. `kind`: what goes into `path`; Replace and Retry write what was asked about, whichever
   * side is picked meanwhile, and the dialog turns to it.
   */
  const run = async (path: string, replace: boolean, credits = false, replaceCaptions = false, replaceChapters = false, epoch = currentEpoch(), kind = what) => {
    reset();
    if (kind === "cover" || kind === "timeline") return;
    setWhat(kind);
    const srt = kind === "video" && !span && options.srt && captionNames.length > 0;
    const chapters = kind === "video" && !span && options.chapters && !noChapters;
    const started = { what: kind, srt: false, path, replace, credits, captions: [] as string[], chapters, replaceCaptions, replaceChapters, part: kind === "recap" ? null : span, job: null as string | null };
    last.current = started;
    try {
      if (kind === "recap") {
        startedAt.current = Date.now();
        useEditor.setState({ exportJobId: await api.startRecap(path, recapRun, endCard, epoch, replace) });
      } else {
        if (srt) started.captions = (await api.captionFiles(path)).map(fileName);
        const request =
          kind === "audio"
            ? { ...options, preset: null, srt: false, chapters: false, hdr: false, audioOnly: true, audioLoudness: audio.loudness, range: span }
            : { ...options, srt, chapters, hdr, range: span };
        if (await exportVideo(path, request, epoch, replace, credits, replaceCaptions, replaceChapters)) startedAt.current = Date.now();
      }
      started.job = useEditor.getState().exportJobId;
    } catch (e) {
      failedWith(e, path);
    }
  };

  /** Export .srt only: the captions alone, as one file or one per language. */
  const saveCaptions = async (path: string, replace: boolean, epoch = currentEpoch()) => {
    reset();
    useEditor.setState({ exportJobId: null });
    last.current = { what: "video", srt: true, path, replace, credits: false, captions: [], chapters: false, replaceCaptions: replace, replaceChapters: false, part: null };
    try {
      setSavedCaptions(await api.exportCaptions(path, replace, epoch));
    } catch (e) {
      failedWith(e, path);
    }
  };

  const pickAndRun = async () => {
    const epoch = currentEpoch();
    const ext = what === "audio" ? audio.format : "mp4";
    const named = span ? `${safeName(project.name)} ${stamp(span.startUs)}-${stamp(span.endUs)}` : safeName(project.name);
    const name = what === "recap" ? `${safeName(project.name)} recap.mp4` : `${named}.${ext}`;
    const picked = await askExportPath(name, [what === "audio" ? { name: audioFormat.file, extensions: [audio.format] } : { name: "MP4 video", extensions: ["mp4"] }]);
    if (!picked) return;
    const path = picked.endsWith(`.${ext}`) ? picked : `${picked}.${ext}`;
    // The save dialog asked before replacing the name it returned, not one with the extension added.
    await run(path, path === picked, false, false, false, epoch);
  };

  const pickAndSaveCaptions = async () => {
    const epoch = currentEpoch();
    const picked = await askExportPath(`${safeName(project.name)}.srt`, [{ name: "SRT captions", extensions: ["srt"] }]);
    if (!picked) return;
    const path = /\.srt$/i.test(picked) ? picked : `${picked}.srt`;
    // The save dialog asked only about the name it returned: one file per language is asked about here.
    const files = await api.captionFiles(path).catch(() => []);
    await saveCaptions(path, files.length === 1 && files[0] === picked, epoch);
  };

  const eta = (() => {
    if (!running || !job || job.progress < 0.03 || !startedAt.current) return null;
    const elapsed = (Date.now() - startedAt.current) / 1000;
    const left = (elapsed / job.progress) * (1 - job.progress);
    return left < 60 ? `${Math.ceil(left)} s left` : `${Math.ceil(left / 60)} min left`;
  })();
  const failed = asking || before ? null : (error ?? jobFailed);
  const settingsLocked = running || !!before || job?.status === "done" || !!savedCaptions;
  const hasCaptions = captionNames.length > 0;
  const noChapters = !chapterList.list?.chapters.length ? NO_CHAPTERS : (chapterList.list.problem ?? null);
  const info = recap.info;
  const recapBlocked =
    what !== "recap"
      ? null
      : !info
        ? recap.error
          ? "This recap cannot be made."
          : "Counting what was cut…"
        : info.cuts === 0
          ? "Nothing was cut out, so a recap has nothing to show."
          : null;
  const exportBlocked = what === "recap" ? recapBlocked : what === "audio" ? (heard(project) ? null : NO_SOUND) : blocked;
  const runLabel = (r: { label: string; atMs: number }) =>
    `${r.label} · ${new Date(r.atMs).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
  const shownRun = runs.find((r) => r.runId === recapRun);
  const runItems: MenuEntry[] = [
    { label: "Everything cut since import", checked: recapRun === null, run: () => setRecapRun(null) },
    ...group(runs.map((r) => ({ label: runLabel(r), checked: recapRun === r.runId, run: () => setRecapRun(r.runId) }))),
  ];

  const rangeRows = (
    <>
      <span className="text-right text-[13px] text-muted">Range</span>
      <Segmented
        label="Range"
        value={range}
        onChange={setRange}
        options={[
          { id: "whole", label: "Whole video" },
          { id: "part", label: "Part", title: "Only the part between Start and End" },
        ]}
      />
      {span && (
        // Enter or Esc in a time field leaves it; the keys go back to the dialog.
        <div className="col-start-2 -mt-1 flex items-center gap-2.5 text-[12px] text-muted" onBlur={(e) => !e.relatedTarget && dialog.current?.focus()}>
          <label className="flex items-center gap-1.5">
            Start
            <NumberInput label="Start of the part" value={span.startUs} min={0} max={span.endUs - MIN_PART_US} step={100_000} format={partTime} parse={parseClock} onChange={(startUs) => setPart({ ...span, startUs })} className="w-[84px]" />
          </label>
          <label className="flex items-center gap-1.5">
            End
            <NumberInput label="End of the part" value={span.endUs} min={span.startUs + MIN_PART_US} max={duration} step={100_000} format={partTime} parse={parseClock} onChange={(endUs) => setPart({ ...span, endUs })} className="w-[84px]" />
          </label>
          <span className="tabular text-fg">{lengthText(length)}</span>
        </div>
      )}
    </>
  );

  return (
    <div
      data-scrim
      data-exit className="fixed inset-0 z-[100] flex items-center justify-center scrim-in bg-black/55"
      onPointerDown={(e) => e.target === e.currentTarget && close()}
    >
      <div
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-labelledby="export-title"
        tabIndex={-1}
        onKeyDown={trapTab}
        className="overlay overlay-solid w-[500px] rounded-[20px] p-6 outline-none dialog-in"
      >
        <div className="mb-5 flex items-start justify-between gap-3">
          <div className="flex min-w-0 flex-col gap-1">
            <h2 id="export-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
              {what === "video" ? "Export video" : what === "audio" ? "Export audio" : what === "timeline" ? "Export timeline" : what === "recap" ? "Export recap" : "Export cover"}
            </h2>
            <p className="tabular text-[12px] text-muted">
              {what === "video"
                ? `MP4 · ${hdr ? "HEVC HDR" : "H.264"} + AAC · ${formatLabel(project.canvas.width, project.canvas.height)} · ${size.w}×${size.h} · ${formatTime(length)}`
                : what === "audio"
                  ? `${audioFormat.facts} · ${formatTime(length)}`
                  : what === "timeline"
                    ? timelineFacts
                    : what === "recap"
                      ? "MP4 · H.264 + AAC · 9:16"
                      : coverFacts}
            </p>
          </div>
          <IconButton label={running || before ? "Hide (export keeps running)" : "Close"} round className="-mr-2 -mt-1" onClick={close}>
            <X size={16} />
          </IconButton>
        </div>

        {/* What to export switches the whole dialog, so it spans it above the settings of the choice. */}
        <div className="mb-5">
          <Segmented
            label="What to export"
            value={what}
            onChange={setWhat}
            options={[
              { id: "video", label: "Video" },
              { id: "audio", label: "Audio", title: "The sound alone, as a WAV file" },
              { id: "timeline", label: "Timeline", title: "The cut for Premiere Pro, Final Cut Pro or DaVinci Resolve, to finish it there" },
              { id: "cover", label: "Cover" },
              { id: "recap", label: "Recap", title: "A short vertical video of how the video was cut" },
            ]}
          />
        </div>

        {what === "cover" ? (
          <CoverExport close={close} onFacts={setCoverFacts} />
        ) : what === "timeline" ? (
          <TimelineExport close={close} onFacts={setTimelineFacts} />
        ) : (
        <>
        <div className="flex flex-col gap-4">
          {what === "audio" ? (
            <fieldset disabled={settingsLocked} className="min-w-0 disabled:opacity-50">
              <div className="grid grid-cols-[104px_minmax(0,1fr)] items-center gap-x-3.5 gap-y-3">
                {rangeRows}
                <span className="text-right text-[13px] text-muted">Format</span>
                <Segmented label="Format" value={audio.format} onChange={(format) => chooseSound({ format })} options={AUDIO_FORMATS.map(({ id, label }) => ({ id, label }))} />
                <span className="text-right text-[13px] text-muted">Loudness</span>
                <Segmented label="Loudness" value={audio.loudness} onChange={(loudness) => chooseSound({ loudness })} options={LOUDNESS} />
                {exportBlocked && !settingsLocked && (
                  <p className="col-start-2 flex items-start gap-1.5 text-[12px] text-fg" role="alert">
                    <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
                    {exportBlocked}
                  </p>
                )}
              </div>
            </fieldset>
          ) : what === "recap" ? (
            <fieldset disabled={settingsLocked} className="min-w-0 disabled:opacity-50">
              <div className="grid grid-cols-[104px_minmax(0,1fr)] items-center gap-x-3.5 gap-y-3">
                <span className="text-right text-[13px] text-muted">Shows</span>
                <button
                  ref={runButton}
                  type="button"
                  data-menu
                  aria-haspopup="menu"
                  aria-expanded={!!runMenu}
                  aria-label={`Shows: ${shownRun ? runLabel(shownRun) : recapRun ? "An AI run" : "Everything cut since import"}`}
                  onClick={(e) => {
                    const box = e.currentTarget.getBoundingClientRect();
                    setRunMenu(runMenu ? null : { x: box.left, y: box.bottom + 4, width: box.width, keyboard: e.detail === 0 });
                  }}
                  className="flex h-8 min-w-0 items-center gap-2 rounded-lg bg-white/[.09] px-2.5 text-left text-[13px] text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.06),inset_0_1px_0_rgb(255_255_255/.06)] transition-colors duration-[120ms] ease-out enabled:hover:bg-white/[.13]"
                >
                  <span className="min-w-0 flex-1 truncate">{shownRun ? runLabel(shownRun) : recapRun ? "An AI run" : "Everything cut since import"}</span>
                  <ChevronDown size={14} className="shrink-0 text-muted" />
                </button>
                {runMenu && (
                  <Menu
                    items={runItems}
                    label="Shows"
                    at={runMenu}
                    keyboard={runMenu.keyboard}
                    minWidth={runMenu.width}
                    onClose={() => {
                      setRunMenu(null);
                      runButton.current?.focus();
                    }}
                  />
                )}
                <span className="text-right text-[13px] text-muted">Result</span>
                <p className="tabular min-w-0 text-[13px] text-fg" aria-live="polite">
                  {info?.cuts === 0 ? (
                    <span className="text-muted">{recapRun ? "Nothing was cut in this run" : "Nothing was cut since the import"}</span>
                  ) : info ? (
                    <>
                      <span className="text-muted">{info.before} →</span> {info.after}
                      {info.removed && <span className="text-muted"> · {info.removed}</span>}
                    </>
                  ) : recap.error ? (
                    <span className="text-muted">Unavailable</span>
                  ) : (
                    <span className="text-muted">Counting…</span>
                  )}
                </p>
                {recap.error && (
                  <p className="col-start-2 -mt-1 flex items-start gap-1.5 text-[12px] text-fg" role="alert">
                    <AlertCircle size={14} className="mt-px shrink-0 text-danger" />
                    {plainError(recap.error)}
                  </p>
                )}
                {info && info.untranscribed.length > 0 && (
                  <p className="col-start-2 -mt-1 flex items-start gap-1.5 text-[12px] text-fg">
                    <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
                    {info.untranscribed.join(", ")} {info.untranscribed.length === 1 ? "has" : "have"} no transcript, so the recap shows no words.
                    Transcribe {info.untranscribed.length === 1 ? "it" : "them"} in the Transcript panel first to include them.
                  </p>
                )}
                <span className="text-right text-[13px] text-muted">End card</span>
                <Checkbox
                  label="“Cut in Nuzky · nuzky.app”"
                  checked={endCard}
                  onChange={(on) => {
                    setEndCard(on);
                    localStorage.setItem(RECAP_END_CARD_KEY, on ? "on" : "off");
                  }}
                />
              </div>
            </fieldset>
          ) : (
          <fieldset disabled={settingsLocked} className="min-w-0 disabled:opacity-50">
            <div className="grid grid-cols-[104px_minmax(0,1fr)] items-center gap-x-3.5 gap-y-3">
              {rangeRows}
              <span className="text-right text-[13px] text-muted">Preset</span>
              <button
                ref={presetButton}
                type="button"
                data-menu
                aria-haspopup="menu"
                aria-expanded={!!presetMenu}
                aria-label={`Preset: ${options.preset ? presetOf(options.preset).label : "Custom"}`}
                onClick={(e) => {
                  const box = e.currentTarget.getBoundingClientRect();
                  // A click has a pointer position; Enter and Space have none.
                  setPresetMenu(presetMenu ? null : { x: box.left, y: box.bottom + 4, width: box.width, keyboard: e.detail === 0 });
                }}
                className="flex h-8 min-w-0 items-center gap-2 rounded-lg bg-white/[.09] px-2.5 text-left text-[13px] text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.06),inset_0_1px_0_rgb(255_255_255/.06)] transition-colors duration-[120ms] ease-out enabled:hover:bg-white/[.13]"
              >
                <span className="min-w-0 flex-1 truncate">{options.preset ? presetOf(options.preset).label : "Custom"}</span>
                <ChevronDown size={14} className="shrink-0 text-muted" />
              </button>
              {presetMenu && (
                <Menu
                  items={presetItems}
                  label="Preset"
                  at={presetMenu}
                  keyboard={presetMenu.keyboard}
                  minWidth={presetMenu.width}
                  onClose={() => {
                    setPresetMenu(null);
                    presetButton.current?.focus();
                  }}
                />
              )}
              {options.preset &&
                (blocked ? (
                  <p className="col-start-2 -mt-1 flex items-start gap-1.5 text-[12px] text-fg" role="alert">
                    <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
                    {blocked}
                  </p>
                ) : (
                  <p className="tabular col-start-2 -mt-1 flex items-center gap-1.5 text-[12px] text-muted">
                    <AudioLines size={14} className="shrink-0" />
                    Loudness −14 LUFS, applied to the file
                  </p>
                ))}
              <span className="text-right text-[13px] text-muted">Resolution</span>
              {/* The size in pixels is in the line under the title, so every row ends on the same edge. */}
              <Segmented label="Resolution" value={options.resolution} onChange={(resolution) => setOption({ resolution })} options={RESOLUTIONS} />
              <span className="text-right text-[13px] text-muted">Frame rate</span>
              <Segmented
                label="Frame rate"
                value={options.fps}
                onChange={(fps) => setOption({ fps })}
                options={FRAME_RATES.map((f) => ({ id: f, label: `${f}`, title: f === project.canvas.fps ? "Project frame rate" : undefined }))}
              />
              <span className="text-right text-[13px] text-muted">Quality</span>
              <Segmented label="Quality" value={options.quality} onChange={(quality) => setOption({ quality })} options={QUALITIES} />
              <span className="text-right text-[13px] text-muted">Dynamic range</span>
              <Segmented
                label="Dynamic range"
                value={hdr ? "hdr" : "sdr"}
                onChange={(range) => setOption({ hdr: range === "hdr" })}
                disabled={hdrUnavailable !== null}
                disabledReason={hdrUnavailable ?? "Looking at the clips…"}
                options={[
                  { id: "sdr", label: "SDR" },
                  { id: "hdr", label: "HDR" },
                ]}
              />
              {hdr && (
                <p className="col-start-2 -mt-1 flex items-center gap-1.5 text-[12px] text-muted">
                  <Sun size={14} className="shrink-0" />
                  HLG, as iPhones record. Flatter on non-HDR screens.
                </p>
              )}
              {/* HDR was picked last time: say why this video goes out in SDR instead. */}
              {options.hdr && hdrUnavailable && (
                <p className="col-start-2 -mt-1 text-[12px] text-muted" role="status">
                  {hdrUnavailable} It exports in SDR.
                </p>
              )}
              <span className="text-right text-[13px] text-muted">Captions</span>
              <Checkbox
                label="Also save as .srt"
                checked={options.srt && hasCaptions && !span}
                disabled={!hasCaptions || !!span || !!asking}
                title={span ? WHOLE_ONLY : hasCaptions ? undefined : NO_CAPTIONS}
                onChange={(srt) => setOption({ srt })}
              />
              {/* One file is named like the video; only one per language needs saying. */}
              {options.srt && !span && captionNames.length > 1 && <p className="col-start-2 -mt-1 text-[12px] text-muted">{captionNames.join(" · ")}</p>}
              <span className="text-right text-[13px] text-muted">Chapters</span>
              <Checkbox
                label="Also save as .chapters.txt"
                checked={options.chapters && !noChapters && !span}
                disabled={!!noChapters || !!span || !!asking}
                title={span ? WHOLE_ONLY : (noChapters ?? undefined)}
                onChange={(chapters) => setOption({ chapters })}
              />
            </div>
          </fieldset>
          )}

          {download && !settingsLocked && !asking && <p className="text-[12px] text-muted">{downloadNote(download)}</p>}
          {report && (what === "video" || what === "audio") && <PassNotes report={report} />}
          {before && (
            <div className="flex flex-col gap-2" role="status">
              <div className="flex justify-between gap-3 text-[12px]">
                <span className="tabular min-w-0 truncate text-fg">
                  {before.name ? `Waiting for ${before.name}…` : "Waiting for plugins…"}
                  {before.progress > 0 && ` ${Math.round(before.progress * 100)}%`}
                </span>
                {before.total > 1 && (
                  <span className="tabular shrink-0 text-muted">
                    {before.index} of {before.total}
                  </span>
                )}
              </div>
              <ProgressBar value={before.progress} label={`${before.name || "Plugins"} before export`} />
              <p className="text-[12px] text-muted">The export starts when it's done.</p>
            </div>
          )}
          {report?.cancelled && !before && !job && (what === "video" || what === "audio") && <p className="text-[12px] text-muted">Export cancelled. No file was written.</p>}
          {job && running && (
            <div className="flex flex-col gap-2" role="status">
              <div className="flex justify-between text-[12px]">
                <span className="tabular text-fg">
                  {job.phase ?? "Rendering"}… {Math.round(job.progress * 100)}%
                </span>
                <span className="tabular text-muted">{eta}</span>
              </div>
              <ProgressBar value={job.progress} label={job.label} />
              <p className="text-[12px] text-muted">You can keep editing. Changes made now are not part of this export.</p>
            </div>
          )}
          {job?.status === "done" && (
            <div className="flex items-start gap-2 rounded-xl bg-ok/10 p-3 text-[13px] text-fg" role="status">
              <CheckCircle2 size={16} className="mt-px shrink-0 text-ok" />
              <span className="flex min-w-0 flex-col gap-0.5">
                <span className="break-all">Saved to {job.output}</span>
                {what === "video" && last.current?.captions.length === 1 && <span className="text-muted">Captions saved beside it as .srt</span>}
                {what === "video" && last.current?.chapters && <span className="text-muted">Chapters saved beside it as .chapters.txt</span>}
                {what === "video" && (last.current?.captions.length ?? 0) > 1 && (
                  <span className="break-words text-muted">Captions saved beside it: {last.current!.captions.join(" · ")}</span>
                )}
              </span>
            </div>
          )}
          {savedCaptions && (
            <div className="flex items-start gap-2 rounded-xl bg-ok/10 p-3 text-[13px] text-fg" role="status">
              <CheckCircle2 size={16} className="mt-px shrink-0 text-ok" />
              {savedCaptions.length === 1 ? (
                <span className="break-all">Saved to {savedCaptions[0]}</span>
              ) : (
                <span className="flex min-w-0 flex-col gap-0.5">
                  <span className="break-all">Saved to {savedCaptions[0].replace(/[\\/][^\\/]*$/, "")}</span>
                  <span className="break-words text-muted">{savedCaptions.map(fileName).join(" · ")}</span>
                </span>
              )}
            </div>
          )}
          {job?.status === "done" && job.message && <Notice kind="warn">{job.message}</Notice>}
          {asking && (
            <Notice kind="warn" className={captionsExist ? "break-words" : "break-all"}>
              {asking} {askingMany ? "already exist. Replace them?" : "already exists. Replace it?"}
            </Notice>
          )}
          {failed && (
            <div className="flex items-start gap-2 rounded-xl bg-danger/10 p-3 text-[13px] text-danger" role="alert">
              <AlertCircle size={16} className="mt-px shrink-0" />
              <div className="flex min-w-0 flex-1 flex-col items-start gap-1">
                <span>Export failed: {plainError(failed)}</span>
                <LogsButton />
              </div>
            </div>
          )}
          {job?.status === "cancelled" && <p className="text-[12px] text-muted">Export cancelled. The partial file was removed.</p>}
        </div>

        <div className="mt-6 flex items-center justify-between gap-3 border-t border-white/[.08] pt-4">
          {what === "recap" ? (
            <span className={`tabular min-w-0 text-[13px] text-muted ${settingsLocked ? "opacity-50" : ""}`}>
              {info && (
                <>
                  <span className="font-semibold text-fg">{(info.durationUs / US).toFixed(1)} s</span> · 1080×1920
                </>
              )}
            </span>
          ) : what === "audio" ? (
            <span className={`tabular min-w-0 text-[13px] text-muted ${before ? "invisible" : settingsLocked ? "opacity-50" : ""}`}>
              {!audioFormat.exact && "about "}
              <span className="font-semibold text-fg">{formatBytes((audioFormat.bytesPerSecond * length) / US)}</span>
            </span>
          ) : (
            <span className={`tabular min-w-0 text-[13px] text-muted ${before ? "invisible" : settingsLocked ? "opacity-50" : ""}`} title="Estimate; scenes with a lot of motion come out larger">
              about <span className="font-semibold text-fg">{formatBytes(estimateBytes(size.w, size.h, options.fps, options.quality, length, hdr))}</span>
            </span>
          )}
          <div className="flex shrink-0 gap-2.5">
            {before ? (
              <>
                <Button pill onClick={cancelExport}>
                  Cancel export
                </Button>
                {before.name && (
                  <Button pill className="max-w-[170px]" title="The export goes on without its changes." onClick={() => void stopAiRun()}>
                    <span className="truncate">Skip {before.name}</span>
                  </Button>
                )}
                <Button pill variant="primary" data-autofocus onClick={close}>
                  Hide
                </Button>
              </>
            ) : running ? (
              <>
                <Button pill onClick={() => api.cancelJob(jobId!)}>
                  Cancel export
                </Button>
                <Button pill variant="primary" data-autofocus onClick={close}>
                  Keep editing
                </Button>
              </>
            ) : savedCaptions ? (
              <>
                <Button pill onClick={() => revealItemInDir(savedCaptions[0])}>
                  Show in folder
                </Button>
                <Button pill variant="primary" data-autofocus onClick={close}>
                  Done
                </Button>
              </>
            ) : job?.status === "done" ? (
              <>
                <Button pill onClick={() => job.output && revealItemInDir(job.output)}>
                  Show in folder
                </Button>
                <Button pill variant="primary" data-autofocus onClick={close}>
                  Done
                </Button>
              </>
            ) : asking ? (
              <>
                <Button pill data-autofocus onClick={() => (reset(), last.current?.srt ? pickAndSaveCaptions() : pickAndRun())}>
                  Choose another name…
                </Button>
                <Button
                  pill
                  variant="danger"
                  onClick={() => {
                    const l = last.current!;
                    if (creditsExist) void run(l.path, l.replace, true, l.replaceCaptions, l.replaceChapters, undefined, l.what);
                    else if (captionsExist)
                      void (l.srt ? saveCaptions(l.path, true) : run(l.path, l.replace, l.credits, true, l.replaceChapters || namesChapters(captionsExist.names, l.path), undefined, l.what));
                    else void run(replacing!, true, l.credits, l.replaceCaptions, l.replaceChapters, undefined, l.what);
                  }}
                >
                  Replace
                </Button>
              </>
            ) : (
              <>
                {what === "video" ? (
                  <Button pill disabled={!hasCaptions} disabledReason={hasCaptions ? undefined : NO_CAPTIONS} onClick={pickAndSaveCaptions}>
                    Export .srt only…
                  </Button>
                ) : (
                  <Button pill onClick={close}>
                    Close
                  </Button>
                )}
                {failed && last.current?.srt ? (
                  <Button pill variant="primary" data-autofocus onClick={() => saveCaptions(last.current!.path, last.current!.replace)}>
                    Retry
                  </Button>
                ) : failed && last.current ? (
                  <Button
                    pill
                    variant="primary"
                    data-autofocus
                    disabled={!!exportBlocked}
                    disabledReason={exportBlocked ?? undefined}
                    onClick={() => {
                      const l = last.current!;
                      void run(l.path, l.replace, l.credits, l.replaceCaptions, l.replaceChapters, undefined, l.what);
                    }}
                  >
                    Retry
                  </Button>
                ) : (
                  <Button pill variant="primary" data-autofocus disabled={!!exportBlocked} disabledReason={exportBlocked ?? undefined} onClick={pickAndRun}>
                    Export…
                  </Button>
                )}
              </>
            )}
          </div>
        </div>
        </>
        )}
      </div>
    </div>
  );
}
