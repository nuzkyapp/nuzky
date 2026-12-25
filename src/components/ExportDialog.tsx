import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { savedTo, showInFolder } from "../lib/folder";
import { AlertCircle, AlertTriangle, AudioLines, CheckCircle2, ChevronDown, Sun, X } from "lucide-react";
import { api, errorText, plainError } from "../lib/api";
import { formatLabel } from "../lib/presets";
import { closeExport, useCover } from "../lib/cover";
import { askExportPath } from "../lib/exportFolder";
import { useChapterList } from "../lib/chapters";
import {
  AUDIO_FORMATS,
  FORMATS,
  FRAME_RATES,
  LOUDNESS,
  MIN_MBPS,
  MIN_PART_US,
  NO_SOUND,
  PRESETS,
  PRORES_422,
  RESOLUTIONS,
  type AudioFormat,
  type SavedOptions,
  bitrateFor,
  changeOptions,
  codecOf,
  defaultPart,
  downloadNote,
  estimateBytes,
  fitPart,
  fits,
  formatOf,
  heard,
  inHardware,
  isProres,
  maxMbps,
  outputSize,
  partName,
  presetOf,
  presetOptions,
  presetSize,
  rememberOptions,
  savedFormat,
  startOptions,
  videoBps,
} from "../lib/exportOptions";
import { cancelExport, copyError, failedText, ranText, runBeforeExport, skippedText, usePlugins, type PassReport } from "../lib/plugins";
import { emptyShots } from "../lib/shots";
import { exportOrigin, openedElse, type ExportOrigin } from "../lib/exportOrigin";
import { currentEpoch, projectDuration, stopAiRun, useEditor } from "../lib/store";
import { CoverExport } from "./cover/CoverExport";
import { TimelineExport } from "./TimelineExport";
import { LogsButton } from "./Feedback";
import { FormatShape } from "./home/Home";
import { US, clock, formatTime, lengthText, parseClock } from "../lib/time";
import { openTimelineOf } from "../lib/timelineViews";
import type { ExportFile, TimelineInfo, AudioLoudness, Canvas, Delivery, ExportModels, ExportRequest, FormatOffer, RecapInfo, TimeRange } from "../lib/types";
import { Button, Checkbox, Disclosure, IconButton, Menu, type MenuEntry, Notice, NumberInput, ProgressBar, Segmented, trapTab } from "./ui";

export const QUALITIES: { id: ExportRequest["quality"]; label: string }[] = [
  { id: "high", label: "High" },
  { id: "recommended", label: "Recommended" },
  { id: "small", label: "Smaller file" },
];
const STORAGE_KEY = "nuzky.export";
const NO_CAPTIONS = "No captions yet. Make them in the Captions tab first.";
const NO_CHAPTERS = "No chapters yet. Suggest them in the Transcript tab first.";
const WHOLE_ONLY = "Saved only with the whole video.";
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

/** Closes the export on the first empty shot: selected, under the playhead and listed in Media. */
function showEmptyShot() {
  const { snap, seek, select } = useEditor.getState();
  const [first] = snap ? emptyShots(snap.project) : [];
  closeExport();
  if (!first) return;
  useEditor.setState({ panelTab: "media" });
  seek(first.clip.startUs);
  select([first.clip.id]);
}

/** Whether the files a question named ("reel.srt and reel.chapters.txt") end with the chapters file of `video`. */
const namesChapters = (names: string, video: string) => {
  const chapters = `${fileName(video).replace(/\.[^.]*$/, "")}.chapters.txt`;
  return names === chapters || names.endsWith(` and ${chapters}`);
};

/** "off" when the recap ends without its nuzky.app card. */
const RECAP_END_CARD_KEY = "nuzky.recap.endCard";
function blockedReason(id: Delivery | null | undefined, canvas: Canvas) {
  if (!id || fits(id, canvas)) return null;
  const { label, ratio } = presetOf(id);
  return `${label} needs a ${ratio.join(":")} video. Switch Ratio under the preview to ${ratio.join(":")}.`;
}
const fileName = (path: string) => path.split(/[\\/]/).pop() || path;
/** The project's name as a file name. */
const safeName = (name: string) => name.replace(/[\\/:*?"<>|]+/g, "-").trim() || "Nuzky export";
/** 0:12.40: the part's ends in hundredths, so a typed hundredth is not dropped. */
const partTime = (us: number) => clock(us, 2);
export function formatBytes(b: number) {
  if (b >= 1e9) return `${(b / 1e9).toFixed(1)} GB`;
  return `${Math.max(1, Math.round(b / 1e6))} MB`;
}

function savedOptions() {
  try {
    return JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "null") as SavedOptions | null;
  } catch {
    return null;
  }
}

/** `startOptions` from what this computer remembers. */
export const loadOptions = (canvas: Canvas, asked: Delivery | null) => startOptions(canvas, savedOptions(), asked);

/** The format, encoder and bit rate this computer remembers. */
export const savedFormatHere = () => savedFormat(savedOptions());

/**
 * What this computer offers for the formats of a video of the size and frame rate of `options`, asked again when they
 * change. `offer` is that of its own format; both are missing until known.
 */
export function useFormatOffer(asked: boolean, options: ExportRequest | null) {
  const size = useEditor((s) => (s.snap ? `${s.snap.project.canvas.width}x${s.snap.project.canvas.height}` : ""));
  const key = asked && options ? [size, options.resolution, options.fps, options.hdr].join() : null;
  const latest = useRef(options);
  latest.current = options;
  const [known, setKnown] = useState<{ key: string; offers: FormatOffer[] } | null>(null);
  useEffect(() => {
    if (key === null) return;
    let live = true;
    api.exportFormats({ ...latest.current!, range: null }).then(
      (offers) => live && setKnown({ key, offers }),
      () => live && setKnown(null),
    );
    return () => {
      live = false;
    };
  }, [key]);
  const offers = known && known.key === key ? known.offers : null;
  return { offers, offer: options ? offers?.find((o) => o.codec === codecOf(options)) : undefined };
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
  return models?.background || models?.eyes || models?.separation || models?.enhance || models?.object ? models : null;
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

const NO_TIMELINES: TimelineInfo[] = [];

/** `path` for each of the timelines, named after it: "Trip - Short 1.mp4"; two of one name are numbered. */
function filesFor(path: string, timelines: TimelineInfo[]): string[] {
  const [, stem, ext] = /^(.*?)(\.[^.\\/]*)?$/.exec(path)!;
  const taken = new Set<string>();
  return timelines.map((t) => {
    const base = `${stem} - ${safeName(t.name)}`;
    let name = base;
    for (let n = 2; taken.has(name.toLowerCase()); n++) name = `${base} ${n}`;
    taken.add(name.toLowerCase());
    return `${name}${ext ?? ""}`;
  });
}

/** Which timelines go out, each to a file of its own; only the open one until others are picked. */
function TimelinesRow({ timelines, picked, onPick, saves }: { timelines: TimelineInfo[]; picked: string[]; onPick: (ids: string[]) => void; /** How many files go out, each named after its timeline; null for the open one alone. */ saves: number | null }) {
  const full = timelines.filter((t) => t.clips > 0);
  const all = full.every((t) => picked.includes(t.id));
  return (
    <>
      <span className="self-start pt-1 text-right text-[13px] text-muted">Timelines</span>
      <div className="flex min-w-0 flex-col gap-1.5" role="group" aria-label="Timelines" data-export-timelines>
        <div className="-mx-1 flex max-h-[132px] flex-col gap-1.5 overflow-y-auto px-1 py-1">
          {timelines.map((t) => (
            <Checkbox
              key={t.id}
              label={t.name}
              checked={picked.includes(t.id)}
              disabled={t.clips === 0}
              title={t.clips === 0 ? "Nothing is on this timeline yet" : undefined}
              onChange={(on) => onPick(timelines.map((o) => o.id).filter((id) => (id === t.id ? on : picked.includes(id))))}
              detail={
                <span className="tabular text-[12px] text-muted">
                  {formatLabel(t.width, t.height)} · {t.clips === 0 ? "Empty" : formatTime(t.durationUs)}
                </span>
              }
            />
          ))}
        </div>
        {full.length > 2 && (
          <Button variant="ghost" className="-ml-1.5 h-6 self-start px-1.5 text-[12px]" onClick={() => onPick(all ? timelines.filter((t) => t.open).map((t) => t.id) : full.map((t) => t.id))}>
            {all ? "Only the open one" : "Select all"}
          </Button>
        )}
        {!!saves && <p className="text-[12px] text-muted">{saves === 1 ? "Saves 1 file, named after its timeline" : `Saves ${saves} files, each named after its timeline`}</p>}
      </div>
    </>
  );
}

export function ExportDialog() {
  const open = useEditor((s) => s.exportOpen);
  const before = usePluginBeforeExport();
  const report = usePlugins((s) => s.report);
  const snap = useEditor((s) => s.snap);
  const project = snap?.project;
  const timelines = snap?.timelines ?? NO_TIMELINES;
  const openId = timelines.find((t) => t.open)?.id;
  /** The timelines to export, by id. */
  const [picked, setPicked] = useState<string[]>([]);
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
   * `what` the export `job` writes, once it started, of `origin`. `srt`: Export .srt only, which saves the captions alone. `captions`: the
   * .srt files going beside the video, `chapters` the chapters file. `options`: what it was asked to write, which a reel's export has of its
   * own. `recapRun`: the AI run a recap shows.
   */
  const last = useRef<{ what: "video" | "audio" | "recap"; job: string | null; origin: ExportOrigin; recapRun: string | null; srt: boolean; path: string; replace: boolean; credits: boolean; captions: string[]; chapters: boolean; replaceCaptions: boolean; replaceChapters: boolean; part: TimeRange | null; options?: ExportRequest; /** The files of several timelines, in place of `path`. */ files?: ExportFile[] } | null>(null);
  /** The files that several timelines would replace, by name. */
  const [existing, setExisting] = useState<string | null>(null);
  /** The export the dialog shows, when it started here; the phone starts some too. */
  const shown = last.current?.job === jobId ? last.current : null;
  const elsewhere = shown && (openedElse(shown.origin, snap, !!shown.files) ?? (shown.what === "recap" && shown.recapRun !== recapRun ? "This was another recap." : null));
  /** The export shown, when Retry and Replace would write the same thing again. */
  const own = elsewhere ? null : shown;
  const startedAt = useRef(0);
  const wasOpen = useRef(false);
  const dialog = useRef<HTMLDivElement>(null);
  const [presetMenu, setPresetMenu] = useState<{ x: number; y: number; width: number; keyboard: boolean } | null>(null);
  const presetButton = useRef<HTMLButtonElement>(null);
  /** Why this video cannot export in HDR; null when it can, undefined while its clips are being looked at. */
  const [hdrUnavailable, setHdrUnavailable] = useState<string | null | undefined>(undefined);
  const [formatMenu, setFormatMenu] = useState<{ x: number; y: number; width: number; keyboard: boolean } | null>(null);
  const formatButton = useRef<HTMLButtonElement>(null);
  const [advanced, setAdvanced] = useState(false);
  const advancedBox = useRef<HTMLDivElement>(null);
  /** In a low window what unfolds is under the edge, so it scrolls into view. */
  const toggleAdvanced = () => {
    flushSync(() => setAdvanced(!advanced));
    advancedBox.current?.scrollIntoView({ block: "nearest" });
  };
  // A remembered HDR applies only to a video that can export in HDR.
  const hdr = !!options?.hdr && hdrUnavailable === null;
  const { offers, offer: offered } = useFormatOffer(open && what === "video", options && { ...options, hdr });
  const running = job?.status === "running";
  const download = useExportModels(open && what === "video");

  // Options start from the project each time the dialog opens, or another project under it; preset, resolution, quality, format, .srt and HDR are remembered.
  useEffect(() => {
    const switched = open && wasOpen.current;
    wasOpen.current = open;
    const { snap, exportPreset } = useEditor.getState();
    if (open && snap) {
      const saved = savedOptions();
      setOptions({ ...loadOptions(snap.project.canvas, exportPreset), srt: saved?.srt === true, chapters: saved?.chapters === true, hdr: saved?.hdr === true, ...(!exportPreset && savedFormat(saved)) });
    }
    if (open && exportPreset) useEditor.setState({ exportPreset: null });
    // Reopened on an export it started, or back in its project, the dialog shows what that export writes, so Retry writes the same.
    const { exportJobId, selection, timeUs } = useEditor.getState();
    const reopened = (exportJobId || switched) && last.current?.job === exportJobId ? last.current : null;
    const again = reopened && !openedElse(reopened.origin, snap, !!reopened.files) ? reopened : null;
    if (open && again?.options && !exportPreset) setOptions(again.options);
    if (open) setPicked(openTimelineOf(snap)?.id ? [openTimelineOf(snap)!.id] : []);
    if (open && !switched) setWhat(useCover.getState().open ? "cover" : (reopened?.what ?? "video"));
    // Each export starts from the whole video; a part starts on the selected clips or at the playhead.
    if (open && snap) {
      setRange(again?.part ? "part" : "whole");
      setPart(again?.part ?? defaultPart(snap.project, selection, timeUs));
    }
  }, [open, snap?.path]);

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
    setExisting(null);
    setCreditsExist(null);
    setCaptionsExist(null);
    setSavedCaptions(null);
  }, [open]);

  // An export that starts again after its hardware encoder failed counts its time left from there.
  const shownProgress = useRef(0);
  const progress = job?.progress ?? 0;
  useEffect(() => {
    if (progress < shownProgress.current) startedAt.current = Date.now();
    shownProgress.current = progress;
  }, [progress]);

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
      if (e.key !== "Escape" || presetMenu || formatMenu || runMenu || (e.target instanceof HTMLInputElement && e.target.type === "text")) return;
      e.stopPropagation();
      if ((!running && !before) || what === "cover" || what === "timeline") close();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }); // re-bound each render so `close` sees the current job

  const jobFailed = job?.status === "failed" ? job.message : null;
  // A file that appeared at the destination while rendering is asked about like one that was there before.
  const appeared = !exists && jobFailed?.startsWith("OUTPUT_EXISTS") && own ? own.path : null;
  const replacing = exists ?? appeared;
  const asking = own && (creditsExist ?? captionsExist?.names ?? existing ?? (replacing && fileName(replacing)));
  const askingMany = !creditsExist && (!!captionsExist?.many || !!existing?.includes(", "));
  // The question replaces the buttons that were focused, so focus moves to its safe answer.
  useEffect(() => {
    if (asking) dialog.current?.querySelector<HTMLElement>("[data-autofocus]")?.focus();
  }, [asking]);

  if (!open || !project || !options) return null;
  const duration = projectDuration(project);
  /** Several timelines, or another than the open one, each to a file of its own. */
  const chosen = timelines.filter((t) => picked.includes(t.id));
  const several = (what === "video" || what === "audio") && timelines.length > 1 && !(chosen.length === 1 && chosen[0].id === openId);
  const misfits = several && what === "video" && options.preset ? chosen.filter((t) => !fits(options.preset!, t)) : [];
  /** The part that goes into the file, kept inside the video when it got shorter meanwhile; null for all of it. */
  const span = range === "part" && !several ? fitPart(part, duration) : null;
  const length = span ? span.endUs - span.startUs : duration;
  const size = outputSize(project.canvas, options.resolution);
  const setOption = (patch: Partial<ExportRequest>) => {
    const next = changeOptions(options, patch);
    if (next.codec !== options.codec || next.hdr !== options.hdr) forgetLast();
    setOptions(next);
    localStorage.setItem(STORAGE_KEY, JSON.stringify(rememberOptions(project.canvas, next, patch, savedOptions())));
  };
  // A format this computer cannot write at this size, such as a remembered one, goes out in H.264 instead.
  const cannot = offered?.unavailable && codecOf({ ...options, hdr }) !== "h264" && !hdr ? offered.unavailable : null;
  const codec = cannot ? "h264" : codecOf({ ...options, hdr });
  const made: ExportRequest = { ...options, hdr, codec, bitrate: bitrateFor(codec, options.bitrate), ...(cannot && { encoder: "auto" }) };
  const offer = cannot ? offers?.find((o) => o.codec === "h264") : offered;
  const format = formatOf(made.codec);
  const goingOut = chosen.length === 1 ? `“${chosen[0].name}”` : `${chosen.length} timelines`;
  /** How long all that goes out is, and what each timeline of several comes to. */
  const total = several ? chosen.reduce((sum, t) => sum + t.durationUs, 0) : length;
  const sizeOf = (t: TimelineInfo) => {
    const { w, h } = outputSize(t, options.resolution);
    return estimateBytes(w, h, made, t.durationUs, offer);
  };
  const hardware = inHardware(made, offer);
  const flavour = made.codec === "prores_422" ? PRORES_422[made.quality] : format.label;
  const blocked = several ? null : blockedReason(options.preset, project.canvas);
  const presetItem = (p: (typeof PRESETS)[number]): MenuEntry => {
    const reason = blockedReason(p.id, project.canvas);
    return {
      label: p.label,
      icon: <FormatShape width={p.ratio[0]} height={p.ratio[1]} size={14} />,
      shortcut: reason ? `Needs ${p.ratio.join(":")}` : presetSize(p),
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
    if (text.startsWith("DESTINATION_EXISTS")) {
      setExists(path);
      setExisting(last.current?.files ? (/^DESTINATION_EXISTS: (.+) already exist/.exec(text)?.[1] ?? null) : null);
    }
    else if (text.startsWith("CREDITS_EXIST")) setCreditsExist(/^CREDITS_EXIST: (.+) already exists/.exec(text)?.[1] ?? "The credits file");
    else if (captions) setCaptionsExist({ names: captions[1], many: captions[2] === "" });
    else setError(text);
  };
  const reset = () => {
    setError(null);
    setExists(null);
    setExisting(null);
    setCreditsExist(null);
    setCaptionsExist(null);
    setSavedCaptions(null);
  };
  /** Another format is another file: the question or failure of the export before goes with it, as Retry would write the new one under its name. */
  const forgetLast = () => {
    reset();
    last.current = null;
    if (jobId && !running) useEditor.setState({ exportJobId: null });
  };
  const setByHand = (byHand: boolean) => {
    const mbps = Math.min(maxMbps(codec), Math.max(MIN_MBPS, Math.round(videoBps(size.w, size.h, made, offer) / 1e5) / 10));
    setOption({ bitrate: byHand ? Math.round(mbps * 1e6) : null });
  };
  const formatItems: MenuEntry[] = FORMATS.map((f) => ({
    label: f.label,
    shortcut: f.about,
    checked: made.codec === f.id,
    disabled: offers?.find((o) => o.codec === f.id)?.unavailable,
    run: () => options.codec !== f.id && setOption({ codec: f.id }),
  }));
  const oneEncoder = !offer
    ? "Looking at this computer's encoders…"
    : !offer.hardware
      ? `This computer has no hardware ${format.label} encoder for this size.`
      : !offer.software
        ? `This copy of FFmpeg has no software ${format.label} encoder.`
        : null;
  const sameSize = isProres(made.codec) || !!made.bitrate;
  const setAside = [
    made.codec !== "h264" && !hdr && format.label,
    made.bitrate && `${made.bitrate / 1e6} Mbps`,
    made.encoder !== "auto" && !oneEncoder && (hardware ? "Hardware" : "Software"),
  ].filter(Boolean);

  const chooseSound = (patch: Partial<typeof audio>) => {
    forgetLast();
    chooseAudio(patch);
  };

  /**
   * `epoch`: the project the export was asked for, taken before any wait. `replace`: overwriting the file was confirmed;
   * `credits`, `replaceCaptions` and `replaceChapters`: overwriting the credits, .srt or chapters files beside it was,
   * which is asked on its own. `kind`: what goes into `path`; Replace and Retry write what was asked about, whichever
   * side is picked meanwhile, and the dialog turns to it.
   */
  const run = async (path: string, replace: boolean, credits = false, replaceCaptions = false, replaceChapters = false, epoch = snap?.sessionEpoch, kind = what, files: ExportFile[] | null = own?.files ?? null) => {
    reset();
    if (kind === "cover" || kind === "timeline") return;
    setWhat(kind);
    const srt = kind === "video" && !span && options.srt && captionNames.length > 0;
    const chapters = kind === "video" && !span && options.chapters && !noChapters;
    const started = { what: kind, origin: exportOrigin(snap), recapRun, srt: false, path, replace, credits, captions: [] as string[], chapters: chapters && !files, replaceCaptions, replaceChapters, part: kind === "recap" || files ? null : span, options: kind === "video" ? made : options, job: null as string | null, files: files ?? undefined };
    last.current = started;
    useEditor.setState({ exportJobId: null });
    try {
      if (files) {
        if (await runBeforeExport(files.flatMap((f) => f.timelineId ?? []))) {
          useEditor.setState({ exportJobId: await api.startExports(files, epoch, replace, credits, replaceCaptions, replaceChapters) });
          startedAt.current = Date.now();
        }
      } else if (kind === "recap") {
        startedAt.current = Date.now();
        useEditor.setState({ exportJobId: await api.startRecap(path, recapRun, endCard, epoch, replace, credits) });
      } else {
        if (srt) started.captions = (await api.captionFiles(path)).map(fileName);
        const request = kind === "audio" ? soundOnly : { ...made, srt, chapters, range: span };
        if (await exportVideo(path, request, epoch, replace, credits, replaceCaptions, replaceChapters)) startedAt.current = Date.now();
      }
      started.job = useEditor.getState().exportJobId;
    } catch (e) {
      failedWith(e, path);
    }
  };

  /** The sound alone, of the whole video or its part. */
  const soundOnly: ExportRequest = { ...options, preset: null, srt: false, chapters: false, hdr: false, audioOnly: true, audioLoudness: audio.loudness, range: span };
  /** What each chosen timeline writes to `path`; one the preset does not fit goes out in its size without it. */
  const requests = (path: string): ExportFile[] => {
    const paths = filesFor(path, chosen);
    return chosen.map((t, i) => ({ timelineId: t.id, path: paths[i], options: what === "audio" ? soundOnly : { ...made, srt: options.srt && t.captions, chapters: options.chapters && t.chapters, preset: misfits.includes(t) ? null : made.preset, range: null } }));
  };

  /** Export .srt only: the captions alone, as one file or one per language. */
  const saveCaptions = async (path: string, replace: boolean, epoch = snap?.sessionEpoch) => {
    reset();
    useEditor.setState({ exportJobId: null });
    last.current = { what: "video", job: null, origin: exportOrigin(snap), recapRun, srt: true, path, replace, credits: false, captions: [], chapters: false, replaceCaptions: replace, replaceChapters: false, part: null };
    try {
      setSavedCaptions(await api.exportCaptions(path, replace, epoch));
    } catch (e) {
      failedWith(e, path);
    }
  };

  const pickAndRun = async () => {
    const epoch = currentEpoch();
    const ext = what === "audio" ? audio.format : what === "video" ? format.ext : "mp4";
    const named = several ? safeName(project.name) : partName(safeName(project.name), span);
    const name = what === "recap" ? `${safeName(project.name)} recap.mp4` : `${named}.${ext}`;
    const picked = await askExportPath(name, [what === "audio" ? { name: audioFormat.file, extensions: [audio.format] } : { name: ext === "mov" ? "MOV video" : "MP4 video", extensions: [ext] }]);
    if (!picked) return;
    const path = picked.endsWith(`.${ext}`) ? picked : `${picked}.${ext}`;
    // The save dialog asked before replacing the name it returned, not one with the extension added.
    // It asked about that name, not about those of several timelines.
    await run(path, !several && path === picked, false, false, false, epoch, what, several ? requests(path) : null);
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
  const hasCaptions = several ? chosen.some((t) => t.captions) : captionNames.length > 0;
  const noChapters = several ? (chosen.some((t) => t.chapters) ? null : NO_CHAPTERS) : !chapterList.list?.chapters.length ? NO_CHAPTERS : (chapterList.list.problem ?? null);
  /** Which of several timelines have it, when not all do. */
  const onlyOn = (has: (t: TimelineInfo) => boolean) => {
    const those = chosen.filter(has);
    return several && those.length > 0 && those.length < chosen.length ? `Only ${those.map((t) => `“${t.name}”`).join(", ")} ${those.length === 1 ? "has" : "have"} them.` : null;
  };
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
  const waiting = emptyShots(project).length;
  const unfilled = waiting === 0 ? null : `${waiting === 1 ? "1 shot is" : `${waiting} shots are`} still empty. Put your footage in, or delete ${waiting === 1 ? "it" : "them"}.`;
  const exportBlocked = several ? (chosen.length === 0 ? "Choose a timeline to export." : null) : what === "recap" ? (unfilled ?? recapBlocked) : what === "audio" ? (heard(project) ? null : NO_SOUND) : (unfilled ?? blocked);
  const runLabel = (r: { label: string; atMs: number }) =>
    `${r.label} · ${new Date(r.atMs).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
  const shownRun = runs.find((r) => r.runId === recapRun);
  const runItems: MenuEntry[] = [
    { label: "Everything cut since import", checked: recapRun === null, run: () => setRecapRun(null) },
    ...group(runs.map((r) => ({ label: runLabel(r), checked: recapRun === r.runId, run: () => setRecapRun(r.runId) }))),
  ];

  const timelinesRow = timelines.length > 1 && (
    <TimelinesRow
      timelines={timelines}
      picked={picked}
      onPick={(ids) => {
        forgetLast();
        setPicked(ids);
      }}
      saves={several && job?.status !== "done" ? chosen.length : null}
    />
  );
  const rangeRows = (
    <>
      {timelinesRow}
      <span className="text-right text-[13px] text-muted">Range</span>
      <Segmented
        label="Range"
        value={several ? "whole" : range}
        onChange={setRange}
        disabled={several}
        disabledReason="A part can be exported from the open timeline alone."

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
        className="overlay overlay-solid flex max-h-[calc(100vh-32px)] w-[500px] flex-col rounded-[20px] p-6 outline-none dialog-in"
      >
        <div className="mb-5 flex items-start justify-between gap-3">
          <div className="flex min-w-0 flex-col gap-1">
            <h2 id="export-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
              {what === "video" ? "Export video" : what === "audio" ? "Export audio" : what === "timeline" ? "Export timeline" : what === "recap" ? "Export recap" : "Export cover"}
            </h2>
            <p className="tabular text-[12px] text-muted">
              {what === "video"
                ? `${format.ext.toUpperCase()} · ${hdr ? "HEVC HDR" : flavour} + ${isProres(made.codec) ? "PCM" : "AAC"} · ${several ? goingOut : `${formatLabel(project.canvas.width, project.canvas.height)} · ${size.w}×${size.h}`} · ${formatTime(total)}`
                : what === "audio"
                  ? `${audioFormat.facts} · ${several ? `${goingOut} · ` : ""}${formatTime(total)}`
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
              { id: "audio", label: "Audio", title: "The sound alone, as WAV, FLAC, M4A or MP3" },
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
        {/* In a low window the settings scroll, and the progress and buttons under them stay in view. */}
        <div className="-mx-2 -my-1 min-h-0 overflow-y-auto px-2 py-1">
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
              {misfits.length > 0 && (
                <p className="col-start-2 -mt-1 flex items-start gap-1.5 text-[12px] text-fg" role="status">
                  <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
                  {misfits.map((t) => `“${t.name}”`).join(", ")} {misfits.length === 1 ? "isn't" : "aren't"} {presetOf(options.preset!).ratio.join(":")}, so {misfits.length === 1 ? "it goes" : "they go"} out at this size without the preset.
                </p>
              )}
              {options.preset &&
                misfits.length < chosen.length &&
                (blocked ? (
                  <p className="col-start-2 -mt-1 flex items-start gap-1.5 text-[12px] text-fg" role="alert">
                    <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
                    {blocked}
                  </p>
                ) : (
                  <p className="tabular col-start-2 -mt-1 flex items-center gap-1.5 text-[12px] text-muted">
                    <AudioLines size={14} className="shrink-0" />
                    Loudness up to −14 LUFS; music stays as far under speech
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
              <Segmented
                label="Quality"
                value={made.bitrate ? null : options.quality}
                onChange={(quality) => setOption({ quality })}
                disabled={made.codec === "prores_4444"}
                disabledReason="ProRes 4444 has one quality."
                options={made.codec === "prores_422" ? QUALITIES.map((q) => ({ ...q, title: PRORES_422[q.id] })) : QUALITIES}
              />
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
              {onlyOn((t) => t.captions) && <p className="col-start-2 -mt-1 text-[12px] text-muted">{onlyOn((t) => t.captions)}</p>}
              {options.srt && !span && !several && captionNames.length > 1 && <p className="col-start-2 -mt-1 text-[12px] text-muted">{captionNames.join(" · ")}</p>}
              <span className="text-right text-[13px] text-muted">Chapters</span>
              <Checkbox
                label="Also save as .chapters.txt"
                checked={options.chapters && !noChapters && !span}
                disabled={!!noChapters || !!span || !!asking}
                title={span ? WHOLE_ONLY : (noChapters ?? undefined)}
                onChange={(chapters) => setOption({ chapters })}
              />
              {onlyOn((t) => t.chapters) && <p className="col-start-2 -mt-1 text-[12px] text-muted">{onlyOn((t) => t.chapters)}</p>}
            </div>
            <div ref={advancedBox} className="mt-3 border-t border-white/[.06] pt-2">
              <Disclosure flush title="Advanced" summary={setAside.join(" · ") || "Format, bit rate, encoder"} set={setAside.length > 0} open={advanced} onToggle={toggleAdvanced}>
                <div className="grid grid-cols-[104px_minmax(0,1fr)] items-center gap-x-3.5 gap-y-3">
                  <span className="text-right text-[13px] text-muted">Format</span>
                  <button
                    ref={formatButton}
                    type="button"
                    data-menu
                    aria-haspopup="menu"
                    aria-expanded={!!formatMenu}
                    aria-disabled={hdr || undefined}
                    aria-label={`Format: ${format.label}`}
                    title={hdr ? "HDR is always HEVC." : undefined}
                    onClick={(e) => {
                      if (hdr) return;
                      const box = e.currentTarget.getBoundingClientRect();
                      setFormatMenu(formatMenu ? null : { x: box.left, y: box.bottom + 4, width: box.width, keyboard: e.detail === 0 });
                    }}
                    className="flex h-8 min-w-0 items-center gap-2 rounded-lg bg-white/[.09] px-2.5 text-left text-[13px] text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.06),inset_0_1px_0_rgb(255_255_255/.06)] transition-colors duration-[120ms] ease-out enabled:hover:bg-white/[.13] aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
                  >
                    <span className="min-w-0 flex-1 truncate">
                      {format.label}
                      <span className="pl-2 text-[12px] text-muted">{format.about}</span>
                    </span>
                    <ChevronDown size={14} className="shrink-0 text-muted" />
                  </button>
                  {formatMenu && (
                    <Menu
                      items={formatItems}
                      label="Format"
                      at={formatMenu}
                      keyboard={formatMenu.keyboard}
                      minWidth={formatMenu.width}
                      onClose={() => {
                        setFormatMenu(null);
                        formatButton.current?.focus();
                      }}
                    />
                  )}
                  {made.codec === "prores_4444" && (
                    <p className="col-start-2 -mt-1 text-[12px] text-muted">See-through wherever no clip covers the canvas.</p>
                  )}
                  <span className="text-right text-[13px] text-muted">Bit rate</span>
                  <Segmented
                    label="Bit rate"
                    value={made.bitrate ? "hand" : "auto"}
                    onChange={(by) => setByHand(by === "hand")}
                    disabled={isProres(made.codec)}
                    disabledReason="ProRes sets its own bit rate."
                    options={[
                      { id: "auto", label: "By quality" },
                      { id: "hand", label: "Custom" },
                    ]}
                  />
                  {!!made.bitrate && (
                    // Enter or Esc in the field leaves it; the keys go back to the dialog.
                    <label className="col-start-2 -mt-1 flex items-center gap-1.5 text-[12px] text-muted" onBlur={(e) => !e.relatedTarget && dialog.current?.focus()}>
                      <NumberInput
                        label="Bit rate in megabits per second"
                        value={made.bitrate / 1e6}
                        min={MIN_MBPS}
                        max={maxMbps(codec)}
                        step={1}
                        format={(v) => `${Math.round(v * 10) / 10}`}
                        onChange={(v) => setOption({ bitrate: Math.round(v * 10) * 1e5 })}
                        className="w-[64px]"
                      />
                      Mbps on average
                    </label>
                  )}
                  <span className="text-right text-[13px] text-muted">Encoder</span>
                  <Segmented
                    label="Encoder"
                    value={hardware ? "hardware" : "software"}
                    onChange={(encoder) => setOption({ encoder })}
                    disabled={!!oneEncoder}
                    disabledReason={oneEncoder ?? undefined}
                    options={[
                      { id: "hardware", label: "Hardware", title: `${made.codec === "h264" ? "Spares the processor" : "Faster"}${sameSize ? "" : ", in a larger file"}` },
                      { id: "software", label: "Software", title: `${made.codec === "h264" ? "Uses the processor" : "Slower"}${sameSize ? "" : ", in a smaller file"}` },
                    ]}
                  />
                </div>
              </Disclosure>
              {/* The format was picked for another size or on another computer: say why this video goes out in H.264. */}
              {cannot && (
                <p className="mt-1 text-[12px] text-muted" role="status">
                  {cannot} It exports in H.264.
                </p>
              )}
            </div>
          </fieldset>
          )}
        </div>

        <div className="flex shrink-0 flex-col gap-4 not-empty:mt-4">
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
                {shown?.files && shown.files.length > 1 ? (
                  <>
                    <span className="break-all">
                      Saved {shown.files.length} files to {shown.path.replace(/[\\/][^\\/]*$/, "")}
                    </span>
                    {shown.files.map((f) => (
                      <span key={f.path} className="break-all text-muted">
                        {fileName(f.path)}
                      </span>
                    ))}
                  </>
                ) : (
                  <span className="break-all">{job.output && savedTo(job.output)}</span>
                )}
                {what === "video" && shown?.captions.length === 1 && <span className="text-muted">Captions saved beside it as .srt</span>}
                {what === "video" && shown?.chapters && <span className="text-muted">Chapters saved beside it as .chapters.txt</span>}
                {what === "video" && (shown?.captions.length ?? 0) > 1 && (
                  <span className="break-words text-muted">Captions saved beside it: {shown!.captions.join(" · ")}</span>
                )}
              </span>
            </div>
          )}
          {savedCaptions && (
            <div className="flex items-start gap-2 rounded-xl bg-ok/10 p-3 text-[13px] text-fg" role="status">
              <CheckCircle2 size={16} className="mt-px shrink-0 text-ok" />
              {savedCaptions.length === 1 ? (
                <span className="break-all">{savedTo(savedCaptions[0])}</span>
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
                {elsewhere && <span>{elsewhere}</span>}
                <LogsButton />
              </div>
            </div>
          )}
          {job?.status === "cancelled" && <p className="text-[12px] text-muted">Export cancelled. The partial file was removed{shown?.files ? "; the files already finished stay" : ""}.</p>}
        </div>

        {unfilled && !several && what !== "audio" && !running && !before && job?.status !== "done" && (
          <div className="mt-4 flex shrink-0 items-start gap-2 text-[13px] text-fg" role="alert">
            <AlertTriangle size={16} className="mt-px shrink-0 text-warn" />
            <span className="min-w-0 flex-1">{unfilled}</span>
            <Button className="h-7 shrink-0 px-2.5 text-[12px]" onClick={showEmptyShot}>
              Show the first
            </Button>
          </div>
        )}
        <div className="mt-6 flex shrink-0 items-center justify-between gap-3 border-t border-white/[.08] pt-4">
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
              <span className="font-semibold text-fg">{formatBytes((audioFormat.bytesPerSecond * total) / US)}</span>
            </span>
          ) : (
            <span className={`tabular min-w-0 text-[13px] text-muted ${before ? "invisible" : settingsLocked ? "opacity-50" : ""}`} title={made.bitrate ? "Estimate at this bit rate; a simple picture comes out smaller" : "Estimate; scenes with a lot of motion come out larger"}>
              about <span className="font-semibold text-fg">{formatBytes(several ? chosen.reduce((sum, t) => sum + sizeOf(t), 0) : estimateBytes(size.w, size.h, made, length, offer))}</span>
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
                <Button pill onClick={() => showInFolder(savedCaptions[0])}>
                  Show in folder
                </Button>
                <Button pill variant="primary" data-autofocus onClick={close}>
                  Done
                </Button>
              </>
            ) : job?.status === "done" ? (
              <>
                <Button pill onClick={() => job.output && showInFolder(job.output)}>
                  Show in folder
                </Button>
                <Button pill variant="primary" data-autofocus onClick={close}>
                  Done
                </Button>
              </>
            ) : asking ? (
              <>
                <Button pill data-autofocus onClick={() => (reset(), own?.srt ? pickAndSaveCaptions() : pickAndRun())}>
                  Choose another name…
                </Button>
                <Button
                  pill
                  variant="danger"
                  onClick={() => {
                    const l = own!;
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
                  <Button pill disabled={several || !hasCaptions} disabledReason={several ? "Choose only the open timeline to save its captions alone." : hasCaptions ? undefined : NO_CAPTIONS} onClick={pickAndSaveCaptions}>
                    Export .srt only…
                  </Button>
                ) : (
                  <Button pill onClick={close}>
                    Close
                  </Button>
                )}
                {failed && own?.srt ? (
                  <Button pill variant="primary" data-autofocus onClick={() => saveCaptions(own.path, own.replace)}>
                    Retry
                  </Button>
                ) : failed && own ? (
                  <Button
                    pill
                    variant="primary"
                    data-autofocus
                    disabled={!!exportBlocked}
                    disabledReason={exportBlocked ?? undefined}
                    onClick={() => {
                      void run(own.path, own.replace, own.credits, own.replaceCaptions, own.replaceChapters, undefined, own.what);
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
