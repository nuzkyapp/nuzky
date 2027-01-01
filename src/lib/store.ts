import type { LucideIcon } from "lucide-react";
import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import { api, errorText, plainError } from "./api";
import { closeSource, sourceOpen, toggleSourcePlay } from "./source";
import { transformAtPlayhead } from "./keyframes";
import { DEFAULT_TRANSITION_US, canvasUnit } from "./presets";
import { cutsToMatch, mainCuts, onAllCuts, sameTransition, type Cut } from "./transitions";
import { soundStart } from "./soundPlace";
import { clipAssets } from "./usage";
import type { Animation, Asset, Background, Clip, CopiedClip, Delivery, EditCmd, Filmstrip, JobEvent, Project, ProjectVersion, ShapeKind, Snapshot, Stabilize, ModelQuestion, Stem, Track, Transform, Transition, TransitionKind, ZoomsApplied } from "./types";
import { shownKey } from "./keys";
import { share } from "./share";
import { allClips, attributeTargets, copiesOf, duplicateEdits, findClip, isFreeze, lockedClips, lookNames, mainClips, MIN_ZOOM, onVideoTrack, perProject, projectDuration, rotateEdits, sideEdits, splitBlocker, splitEdits, splitTargets, transformEdit, type TransformPatch } from "./project";
import type { ExportOrigin } from "./exportOrigin";
import { flipsOf, type FlipAxis } from "./flip";
import { usePreview } from "./preview";
import { captionLookCmds, captionTrack, restyleCaptionEdits, textScale, type CaptionLook, type StylePatch } from "./textStyle";
import { keyWordEdits, type CaptionWordRef } from "./keywords";
import { leaveTimeline, openTimelineOf, sameTimeline, shownText, viewOf } from "./timelineViews";

export * from "./project";
export * from "./textStyle";
export * from "./transitions";
export { transformAtPlayhead };

export interface Toast {
  id: number;
  /** Errors and warnings stay until dismissed; info and success close by themselves unless `sticky`. */
  kind: "info" | "success" | "warning" | "error";
  text: string;
  /** A second, quieter line: what stays as it is, or what comes next. */
  detail?: string;
  sticky?: boolean;
  /** `valid`: the action is offered only while it holds, e.g. Undo while its step is still the newest. */
  action?: { label: string; run: () => void; valid?: () => boolean };
  /** A second choice beside `action`, such as Download from GitHub beside Try again; both then sit under the text. */
  secondary?: { label: string; run: () => void };
  /** A question to the person instead of news: no icon of its kind, and its choices are buttons, `icon` in the one for `action`. */
  question?: { icon: LucideIcon };
}

/** An export as it was asked for: the file and the picture it writes, kept apart from the project open now. */
export interface ExportStarted {
  /** The project it exports, which may no longer be the one open. */
  projectPath: string | null;
  path: string;
  /** The file's name with its extension. */
  name: string;
  folder: string;
  /** How many files it writes, when several timelines go out at once. */
  files?: number;
  /** A frame of the video, of one of them when several timelines go out at once. */
  image?: Promise<string | null>;
  /** The project and timeline a cover was of. */
  origin?: ExportOrigin;
  /** The picture's size and frame rate; 0 for the sound alone. */
  w: number;
  h: number;
  fps: number;
  durationUs: number;
  startedAtMs: number;
}

export interface LastExport extends ExportStarted {
  finishedAtMs: number;
  /** The file's size once known. */
  bytes: number | null;
}

/** A media item being dragged from the media panel onto the timeline. */
export interface AssetDrag {
  assetId: string;
  x: number;
  y: number;
}

export type PanelTab = "media" | "audio" | "text" | "captions" | "transcript" | "transitions" | "effects" | "filters" | "plugins" | "tools";

interface EditorState {
  snap: Snapshot | null;
  previewUrl: string;
  selection: string[];
  /** Clip whose incoming cut (transition) is selected; exclusive with `selection`. */
  cut: string | null;
  /** Clips copied or cut in the open project, never the system's clipboard: their media belongs to the project. */
  clipboard: CopiedClip[] | null;
  /** The `canvasUnit` of the canvas the clipboard's clips were copied from, whose pixels their texts and borders are in. */
  clipboardUnit: number;
  playing: boolean;
  timeUs: number;
  /** How often the playhead was moved by hand or by a command, so a voiceover take knows when it no longer matches the picture. */
  seeks: number;
  /** The engine's `Transport.generation`; Infinity from a seek here until the engine reports it, so no frame drawn before moves the playhead back. */
  generation: number;
  /** Timeline zoom in pixels per second. */
  zoom: number;
  jobs: Record<string, JobEvent>;
  toasts: Toast[];
  /** Fonts of the video this computer has in another version than the video's team. */
  otherFonts: string[];
  /** Extra space under the toasts, e.g. for the transcript's Delete bar while it shows. */
  toastLift: number;
  /** Label of the AI run editing the project right now, or null. */
  aiRun: string | null;
  /** The version of the AI's the editor shows in place of the project, which takes no edits meanwhile. */
  comparing: { version: number } | null;
  /** The agent, of several at work, whose copy of the project the editor shows in its place. */
  watching: number | null;
  /** The open project's own snapshot while `snap` holds a version or an agent's copy in its place. */
  own: Snapshot | null;
  /** Whether the lock of `aiRun` shows; a plugin's run shows it only once it takes a moment. */
  lockShown: boolean;
  saveState: "saved" | "saving" | "error";
  engineError: string | null;
  thumbs: Record<string, string | null>;
  filmstrips: Record<string, Filmstrip | null>;
  /** Loaded blocks of each asset's waveform, by block index; every clip of the file draws from them. */
  waveforms: Record<string, Record<number, WaveBlock>>;
  assetDrag: AssetDrag | null;
  /** Where files dragged in from the desktop are over the window, in CSS pixels, while they include media. */
  /** `kind` is the file's when exactly one media file is dragged, the only case that can replace a clip. */
  fileDrag: { x: number; y: number; kind: Asset["kind"] | null; several: boolean } | null;
  /** Files and videos being added, shown as skeleton tiles; `stop` gives the tile a Stop. */
  importing: { key: number; name: string; kind: Asset["kind"]; stop?: () => void }[];
  exportOpen: boolean;
  /** Open the export dialog on Recap, of this AI run or, with null, of everything cut since the import. */
  exportRecap: { runId: string | null } | null;
  /** Open the export dialog on this preset, such as Reels & TikTok for a reel just made, without remembering it. */
  exportPreset: Delivery | null;
  exportJobId: string | null;
  /** What each export the dialog started writes, by its job, while it runs; Home and the export popover show it. */
  exportStarted: Record<string, ExportStarted>;
  /** The export that finished last, in any project, for the export popover. */
  lastExport: LastExport | null;
  /** The popover of the export capsule, which takes Export's place while an export runs. */
  exportPopover: boolean;
  panelTab: PanelTab;
  /** The library opened from its rail, while the AI panel takes the library's room. */
  libraryOpen: boolean;
  ratioOpen: boolean;
  /** The home screen with every project, or the editor of the open project behind it. */
  view: "home" | "editor";
  /** The launcher over the editor: recent projects, new ones and search. */
  launcherOpen: boolean;
  /** An agent needs the speech model and Nuzky asks whether to download it. */
  speechModelQuestion: ModelQuestion | null;
  /** An agent needs the face and person models and Nuzky asks whether to download them. */
  visionModelQuestion: ModelQuestion | null;
  /** An agent needs the scene model and Nuzky asks whether to download it. */
  sceneModelQuestion: ModelQuestion | null;
  /** An agent needs the voice separation model and Nuzky asks whether to download it. */
  separationModelQuestion: ModelQuestion | null;
  /** An agent needs the enhancing model and Nuzky asks whether to download it. */
  enhanceModelQuestion: ModelQuestion | null;
  objectModelQuestion: ModelQuestion | null;
  /** An agent needs a voice to read text aloud and Nuzky asks whether to download it. */
  voiceModelQuestion: ModelQuestion | null;
  /** How many AI conversations are on screen; one asks for the face and person models instead of a dialog. */
  aiChats: number;
  /** The download of the face and person models the user agreed to for an agent. */
  visionModelJob: string | null;
  /** The download of the scene model the user agreed to for an agent. */
  sceneModelJob: string | null;
  /** The download of the voice separation model the user agreed to for an agent. */
  separationModelJob: string | null;
  /** The download of the enhancing model the user agreed to for an agent. */
  enhanceModelJob: string | null;
  objectModelJob: string | null;
  /** The download of the voice the user agreed to for an agent. */
  voiceModelJob: string | null;

  /** `opened`: the snapshot of a project just opened, created or booted; others must belong to the open session. */
  setSnap: (snap: Snapshot, keepSelection?: boolean, opened?: boolean) => void;
  /** Shows the project of `snap`, a version or an agent's copy, in place of the open one. False when the open one changed meanwhile. */
  showInstead: (snap: Snapshot, instead: { version: number } | { member: number }) => boolean;
  /** Shows the open project itself again. */
  showOwn: () => void;
  /**
   * Queues an edit. A function is called with the latest confirmed project right before
   * sending, so edits fired before the previous snapshot arrives build on it instead of
   * overwriting it. A list is applied all or nothing, as one undo step. Resolves to null
   * when the edit failed or the builder had nothing to do. Work that began on the timeline `on` and took a while
   * lands there also once another one is open; a builder, which reads the open one, then does nothing.
   */
  edit: (input: EditInput, coalesce?: string, on?: string) => Promise<Snapshot | null>;
  undo: () => Promise<void>;
  redo: () => Promise<void>;
  select: (ids: string[]) => void;
  selectCut: (clipId: string | null) => void;
  seek: (tUs: number) => void;
  togglePlay: () => void;
  setZoom: (zoom: number) => void;
  toast: (t: Omit<Toast, "id">) => void;
  dismissToast: (id: number) => void;
  loadThumb: (assetId: string) => void;
  loadFilmstrip: (assetId: string) => void;
  /** Keeps blocks `first..=last` of an asset's waveform loaded until the returned function is called. */
  showWaveform: (assetId: string, first: number, last: number) => () => void;
  /** Loads the shown blocks of an asset again, e.g. once its sound is prepared or the id names another file. */
  reloadWaveform: (assetId: string) => void;
}

/** Waveform peaks per second of sound, and per block: the unit they are loaded and kept in (10.24 s). */
export const PEAKS_PER_SECOND = 50;
export const PEAKS_PER_BLOCK = 512;

export interface WaveBlock {
  peaks: Uint8Array;
  /** False while more of the block is still being decoded. */
  complete: boolean;
}

export type EditInput = EditCmd | EditCmd[] | ((project: Project) => EditCmd | EditCmd[] | null);

let toastId = 0;
const pending = new Set<string>();

/** Blocks kept that no waveform on screen shows: 256 are 128 KB, 44 minutes of sound. Those shown longest ago go first. */
const KEPT_BLOCKS = 256;
const BLOCKS_PER_REQUEST = 64;
/** The blocks each waveform on screen shows. */
const waveformViews = new Map<number, { assetId: string; first: number; last: number }>();
let waveformView = 0;
/** Loaded blocks as `assetId:index`, the one shown longest ago first. */
const waveformUse = new Set<string>();
/** Bumped when an asset's loaded blocks may be stale, so replies to requests sent before are dropped. */
const waveformGeneration = new Map<string, number>();
/** While a shown block is still being decoded it is asked for again, less often while nothing new comes. */
const waveformRetry = new Map<string, { timer: ReturnType<typeof setTimeout> | null; delay: number }>();

function waveformShown(assetId: string, block: number) {
  for (const v of waveformViews.values()) if (v.assetId === assetId && block >= v.first && block <= v.last) return true;
  return false;
}

function touchWaveform(key: string) {
  waveformUse.delete(key);
  waveformUse.add(key);
}

/** Drops loaded blocks past KEPT_BLOCKS that nothing shows, those shown longest ago first; the same object when none go. */
function evictWaveforms(waveforms: EditorState["waveforms"]) {
  if (waveformUse.size <= KEPT_BLOCKS) return waveforms;
  const out = { ...waveforms };
  const copied = new Set<string>();
  for (const key of waveformUse) {
    if (waveformUse.size <= KEPT_BLOCKS) break;
    const at = key.lastIndexOf(":");
    const [assetId, block] = [key.slice(0, at), Number(key.slice(at + 1))];
    if (waveformShown(assetId, block)) continue;
    waveformUse.delete(key);
    if (!out[assetId]) continue;
    if (!copied.has(assetId)) out[assetId] = { ...out[assetId] };
    copied.add(assetId);
    delete out[assetId][block];
  }
  return copied.size > 0 ? out : waveforms;
}

function retryWaveform(assetId: string, grew: boolean) {
  const retry = waveformRetry.get(assetId) ?? { timer: null, delay: 250 };
  retry.delay = grew ? 250 : Math.min(retry.delay * 2, 4000);
  if (!retry.timer)
    retry.timer = setTimeout(() => {
      retry.timer = null;
      loadWaveform(assetId);
    }, retry.delay);
  waveformRetry.set(assetId, retry);
}

/** What the waveform of a clip's sound is kept under: its file, and which part of it the clip plays. */
export const waveformKey = (assetId: string, stem: Stem = "full") => (stem === "full" ? assetId : `${assetId}#${stem}`);

/** Asks for the shown blocks of an asset that are not loaded or still growing, in runs of neighbouring blocks. */
function loadWaveform(assetId: string) {
  const epoch = useEditor.getState().snap?.sessionEpoch;
  const have = useEditor.getState().waveforms[assetId] ?? {};
  const generation = waveformGeneration.get(assetId) ?? 0;
  const key = (block: number) => `wave:${epoch}:${assetId}:${block}`;
  const wanted = new Set<number>();
  for (const v of waveformViews.values()) if (v.assetId === assetId) for (let b = v.first; b <= v.last; b++) wanted.add(b);
  const missing = [...wanted].filter((b) => !have[b]?.complete && !pending.has(key(b))).sort((a, b) => a - b);
  for (let i = 0; i < missing.length; ) {
    let j = i;
    while (j + 1 < missing.length && missing[j + 1] === missing[j] + 1 && j + 1 - i < BLOCKS_PER_REQUEST) j++;
    const [first, last] = [missing[i], missing[j]];
    i = j + 1;
    for (let b = first; b <= last; b++) pending.add(key(b));
    const current = () => useEditor.getState().snap?.sessionEpoch === epoch && (waveformGeneration.get(assetId) ?? 0) === generation;
    const [file, stem] = assetId.split("#") as [string, Stem | undefined];
    api
      .waveform(file, stem, first * PEAKS_PER_BLOCK, (last + 1) * PEAKS_PER_BLOCK)
      .then((reply) => {
        if (!reply || !current()) return;
        const blocks = { ...useEditor.getState().waveforms[assetId] };
        let grew = false;
        for (let b = first; b <= last; b++) {
          const peaks = Uint8Array.from(reply.peaks.slice((b - first) * PEAKS_PER_BLOCK, (b - first + 1) * PEAKS_PER_BLOCK));
          grew ||= peaks.length > (blocks[b]?.peaks.length ?? 0);
          // A full block no longer changes, even while the rest of the file decodes.
          blocks[b] = { peaks, complete: reply.complete || peaks.length === PEAKS_PER_BLOCK };
          touchWaveform(`${assetId}:${b}`);
        }
        useEditor.setState({ waveforms: evictWaveforms({ ...useEditor.getState().waveforms, [assetId]: blocks }) });
        if (!reply.complete) retryWaveform(assetId, grew);
      })
      .catch(() => {})
      .finally(() => {
        for (let b = first; b <= last; b++) pending.delete(key(b));
        // Asked for before the blocks went stale: ask again.
        if (useEditor.getState().snap?.sessionEpoch === epoch && !current()) loadWaveform(assetId);
      });
  }
}

/**
 * Edits, undo and redo run one at a time in the order they were made. An entry with the same
 * coalesce key as the unsent one before it replaces that one: both set absolute values and
 * would merge into one undo step anyway, so a fast slider drag never builds a backlog.
 */
interface QueuedEdit {
  run: (epoch: string | undefined) => Promise<Snapshot | null>;
  key: string | null;
  /** The session open when the change was made; the backend refuses it once another is open. */
  epoch: string | undefined;
  waiters: ((snap: Snapshot | null) => void)[];
}
const queue: QueuedEdit[] = [];
let draining = false;

/** The open project's session, for commands that change it. */
export const currentEpoch = () => useEditor.getState().snap?.sessionEpoch;
const assetPath = (assetId: string) => useEditor.getState().snap?.project.assets.find((a) => a.id === assetId)?.path;

export function enqueue(run: (epoch: string | undefined) => Promise<Snapshot | null>, key: string | null = null): Promise<Snapshot | null> {
  return new Promise((resolve) => {
    const epoch = currentEpoch();
    const last = queue[queue.length - 1];
    if (key && last?.key === key && last.epoch === epoch) {
      last.run = run;
      last.waiters.push(resolve);
    } else queue.push({ run, key, epoch, waiters: [resolve] });
    void drain();
  });
}

async function drain() {
  if (draining) return;
  draining = true;
  while (queue.length > 0) {
    const item = queue.shift()!;
    let snap: Snapshot | null = null;
    try {
      snap = await item.run(item.epoch);
      if (snap) useEditor.getState().setSnap(snap);
    } catch (e) {
      const text = errorText(e);
      // EPOCH_CHANGED: the change was made for the project open before, which the editor no longer shows.
      if (text.startsWith("RUN_ACTIVE")) noticeAiRun();
      else if (!text.startsWith("EPOCH_CHANGED")) useEditor.getState().toast({ kind: "error", text });
    }
    item.waiters.forEach((w) => w(snap));
  }
  draining = false;
}

/** The revisions from `from` to `to` differ only in which timeline is open. */
let onlyOpened = { epoch: "", from: 0, to: 0 };

/** Notes that `after` is `before` with another timeline open, unless a change came between them. */
export function notedOpening(before: Snapshot, after: Snapshot) {
  const from = after.revision === before.revision + 1 ? editedAt(before) : after.revision;
  onlyOpened = { epoch: after.sessionEpoch, from, to: after.revision };
}

/** The revision of the last change to `snap`, as opening another timeline makes a revision but changes nothing. */
export const editedAt = ({ revision, sessionEpoch }: Snapshot) => (onlyOpened.epoch === sessionEpoch && onlyOpened.to === revision ? onlyOpened.from : revision);

export const toast = (t: Omit<Toast, "id">) => useEditor.getState().toast(t);
/** A toast with what went wrong, in plain words. */
export const showError = (e: unknown) => toast({ kind: "error", text: plainError(errorText(e)) });

/**
 * Undo for a toast about the step that produced `snap`. It undoes only while that step is still
 * the newest one, so a later edit is never undone in its place, and the toast hides it once the
 * history moved on, or with `fromAnyTimeline` only once something changed.
 */
export function undoAction(snap: Snapshot, steps = 1, fromAnyTimeline = false): NonNullable<Toast["action"]> {
  const newest = () => isNewest(snap, fromAnyTimeline);
  return { label: "Undo", valid: newest, run: () => void undoSteps(newest, steps) };
}

function isNewest({ revision, sessionEpoch }: Snapshot, fromAnyTimeline: boolean) {
  const now = useEditor.getState().snap;
  return !!now && (fromAnyTimeline ? editedAt(now) : now.revision) === revision && now.sessionEpoch === sessionEpoch && now.canUndo;
}

/** Undoes the newest steps, as many as `steps`, if `newest` still holds when their turn in the queue comes. */
function undoSteps(newest: () => boolean, steps: number) {
  if (aiLocked()) return;
  void enqueue(async (epoch) => (newest() ? api.undo(epoch, steps) : null));
}

/** Undoes the step of the AI run `runId` while it is the newest one, so nothing else is ever undone in its place. */
export function undoRun(runId: string) {
  if (aiLocked()) return;
  void enqueue(async (epoch) => (useEditor.getState().snap?.undoRun === runId ? api.undo(epoch) : null));
}

/** Restores a kept version as one undo step, after the edits queued before it; a toast offers Undo. */
export async function restoreVersion(version: ProjectVersion) {
  if (aiLocked()) return;
  const snap = await enqueue((epoch) => api.restoreVersion(version.index, epoch));
  if (snap) useEditor.getState().toast({ kind: "info", text: `Restored “${version.label}”`, action: undoAction(snap) });
}

/** Why editing is locked while an agent's run is open. */
export const AI_EDITING = "AI is editing. Stop it to edit yourself.";

/** Why nothing can be edited while versions are compared: the editor shows one of them, not the project. */
export const COMPARING = "Use a version or keep the project as it is, then edit.";

/** Why a project a newer Nuzky saved, open to look at, takes no edits. */
export const READ_ONLY = "This project is open to look at only. Edit a copy to change it.";

/** Why the open project takes no edits while it is read-only: another device edits it, or a newer Nuzky saved it. */
export const readOnlyWhy = (snap: Snapshot | null) => (snap?.elsewhere ? `You're editing this project on ${snap.elsewhere}. Choose Edit here to go on with it on this computer.` : READ_ONLY);

/**
 * Says that the AI is editing, with a way to take over. It stays until the run ends; dismissed,
 * it comes back with the next refused edit, so an edit never goes unanswered.
 */
function noticeAiRun() {
  if (useEditor.getState().toasts.some((t) => t.text === AI_EDITING)) return;
  useEditor.getState().toast({ kind: "info", sticky: true, text: AI_EDITING, action: { label: "Stop and edit", run: () => void stopAiRun(), valid: () => !!useEditor.getState().aiRun } });
}

/** True while an agent's run is open or the project is open to look at: the edit is not sent, and the notice shows once. */
export function aiLocked(): boolean {
  const { aiRun, toasts, toast, snap } = useEditor.getState();
  if (snap?.readOnly) {
    const text = readOnlyWhy(snap);
    if (!toasts.some((t) => t.text === text)) toast({ kind: "info", text });
    return true;
  }
  if (showsVersion(useEditor.getState())) {
    if (!toasts.some((t) => t.text === COMPARING)) toast({ kind: "info", text: COMPARING });
    return true;
  }
  if (!aiRun) return false;
  if (aiRun.startsWith(PLUGIN_RUN)) {
    const text = `${aiRun.slice(PLUGIN_RUN.length)} is still running. Edit when it's done.`;
    if (!toasts.some((t) => t.text === text)) toast({ kind: "info", text });
  } else noticeAiRun();
  return true;
}

let discarding = false;

/** Whether the user stopped the run to go on with the project themselves, until another one starts. */
let taken = false;
export const takenBack = () => taken;

/**
 * Ends the agent's run so the user can edit: kept, Undo then removes the whole run; with `discard`,
 * its changes are taken back. False when it could not be stopped.
 */
export async function stopAiRun(discard = false) {
  // Kept until the run ends: one whose taking back could not be saved is still taken back when
  // it ends later, also by Stop and edit.
  discarding ||= discard;
  taken = true;
  try {
    useEditor.getState().setSnap(await api.stopRun(currentEpoch(), discard));
    // To edit it, the user gets the project, not an agent's copy of it.
    useEditor.getState().showOwn();
    return true;
  } catch (e) {
    taken = false;
    useEditor.getState().toast({ kind: "error", text: errorText(e) });
    return false;
  }
}

/** Whether the user took back the run that just ended, asked once per run. */
export function runWasDiscarded() {
  const discarded = discarding;
  discarding = false;
  return discarded;
}

/**
 * Opens another project once the changes queued for this one are done, so none of them lands in
 * the new project; changes made while it opens are refused by the backend.
 */
export async function switchProject(open: () => Promise<Snapshot>) {
  await whenIdle();
  useEditor.getState().setSnap(await open(), false, true);
}

/** Runs `open` once the video is paused: playing ends choosing in the preview, so a playing one pauses first. */
export function whenPaused(open: () => void) {
  if (!useEditor.getState().playing) return open();
  const paused = useEditor.subscribe((s) => {
    if (s.playing) return;
    paused();
    open();
  });
  useEditor.getState().togglePlay();
}

/** Hands the job `id` to `handler` when it has ended already, as one that fails at once can end before its id comes back. */
export function ifEnded(id: string, handler: (job: JobEvent) => unknown) {
  const job = useEditor.getState().jobs[id];
  if (job && job.status !== "running") handler(job);
}

/** Resolves once every edit queued before it has been confirmed. */
export function whenIdle(): Promise<void> {
  return enqueue(async () => null).then(() => undefined);
}

let gesture = 0;
if (typeof window !== "undefined") {
  window.addEventListener("pointerdown", () => gesture++, true);
  window.addEventListener("focusin", () => gesture++, true);
}

/**
 * Media previews arrive as PNG data URLs of up to a few MB. As a blob URL the same image is a short string,
 * so a `src` or background holding it costs nothing to compare when a clip or tile re-renders.
 */
export function blobUrl(url: string): string {
  const head = /^data:([^;,]+);base64,/.exec(url);
  if (!head) return url;
  const bin = atob(url.slice(head[0].length));
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return URL.createObjectURL(new Blob([bytes], { type: head[1] }));
}

/**
 * Whether a job stops when `project` opens instead of the one it works for: as `jobs::stop_project_work` decides, and
 * `jobs::prepare_media` for files `project` does not have. Exports, downloads and learning the style go on.
 */
function stopsFor(job: JobEvent, project: Project): boolean {
  const at = job.id.indexOf(":");
  const [kind, key] = [job.id.slice(0, at), job.id.slice(at + 1)];
  if (["captions", "transcript", "reframe", "follow", "faces", "reels", "reels-find", "cover-pick", "cover-mask", "split-sound", "speech", "zooms", "pauses"].includes(kind)) return true;
  if (["audio", "split", "voice", "dereverb", "level", "beats"].includes(kind)) return !project.assets.some((a) => a.id === key);
  if (kind === "proxy" || kind === "matte" || kind === "eyes" || kind === "stabilize" || kind === "enhance" || kind === "object") return !project.assets.some((a) => a.path === key);
  return false;
}

/** Work for the project open before, still stopping; its events until then belong to no open project. */
const stopping = new Set<string>();

/** True for an event of work the project open before still does as it stops, which no project here shows. */
export function leftBehind(job: JobEvent): boolean {
  if (!stopping.has(job.id)) return false;
  if (job.status !== "running") stopping.delete(job.id);
  return true;
}

/** Frees the blob URLs of previews dropped from the caches. */
function revokePreviews(thumbs: (string | null)[], strips: (Filmstrip | null)[]) {
  for (const url of [...thumbs, ...strips.map((f) => f?.url ?? null)]) if (url?.startsWith("blob:")) URL.revokeObjectURL(url);
}

/** Each thumbnail decodes a file of its own, so hundreds at once would take gigabytes of memory. */
const THUMBS_AT_ONCE = 4;
let drawing = 0;
const undrawn: (() => Promise<void>)[] = [];

function drawNext() {
  while (drawing < THUMBS_AT_ONCE && undrawn.length > 0) {
    drawing++;
    void undrawn.shift()!().finally(() => {
      drawing--;
      drawNext();
    });
  }
}

/** Loads a picture of an asset once per project and file, null when there is none; one that arrives after another project opened is dropped. */
function loadPicture<T>(kind: "thumbs" | "filmstrips", assetId: string, ask: () => Promise<T | null>) {
  const epoch = currentEpoch();
  const path = assetPath(assetId);
  const key = `${kind}:${epoch}:${assetId}:${path}`;
  if (assetId in useEditor.getState()[kind] || pending.has(key)) return;
  pending.add(key);
  const wanted = () => currentEpoch() === epoch && assetPath(assetId) === path;
  const load = async () => {
    try {
      const picture = wanted() ? await ask().catch(() => null) : null;
      if (wanted()) useEditor.setState((s) => ({ [kind]: { ...s[kind], [assetId]: picture } }) as Partial<EditorState>);
    } finally {
      pending.delete(key);
    }
  };
  if (kind === "filmstrips") return void load();
  undrawn.push(load);
  drawNext();
}

/** How many times a version or an agent's copy was shown; it sets their revisions apart from the project's and each other's. */
let shownInstead = 0;

/** What the selection and the playhead keep when `project` takes the place of the one shown. */
function carried(s: EditorState, project: Project) {
  const ids = new Set(allClips(project).map((c) => c.id));
  const fixed = lockedClips(project);
  return {
    selection: s.selection.filter((id) => ids.has(id) && !fixed.has(id)),
    cut: s.cut && mainCuts(project).some((c) => c.clipId === s.cut) ? s.cut : null,
    timeUs: Math.min(s.timeUs, projectDuration(project)),
  };
}

export const useEditor = create<EditorState>((set, get) => ({
  snap: null,
  previewUrl: "",
  selection: [],
  cut: null,
  clipboard: null,
  clipboardUnit: 1,
  playing: false,
  timeUs: 0,
  seeks: 0,
  generation: 0,
  zoom: 60,
  jobs: {},
  toasts: [],
  otherFonts: [],
  toastLift: 0,
  aiRun: null,
  comparing: null,
  watching: null,
  own: null,
  lockShown: false,
  saveState: "saved",
  engineError: null,
  thumbs: {},
  filmstrips: {},
  waveforms: {},
  assetDrag: null,
  fileDrag: null,
  importing: [],
  exportOpen: false,
  exportRecap: null,
  exportPreset: null,
  exportJobId: null,
  exportStarted: {},
  lastExport: null,
  exportPopover: false,
  panelTab: "media",
  libraryOpen: false,
  ratioOpen: false,
  view: "home",
  launcherOpen: false,
  speechModelQuestion: null,
  visionModelQuestion: null,
  sceneModelQuestion: null,
  separationModelQuestion: null,
  enhanceModelQuestion: null,
  objectModelQuestion: null,
  voiceModelQuestion: null,
  aiChats: 0,
  visionModelJob: null,
  sceneModelJob: null,
  separationModelJob: null,
  enhanceModelJob: null,
  objectModelJob: null,
  voiceModelJob: null,

  showInstead: (snap, instead) => {
    const { own, snap: before } = get();
    const real = own ?? before;
    if (!before || !real || snap.sessionEpoch !== real.sessionEpoch || snap.revision !== real.revision) return false;
    const project = share(before.project, snap.project);
    set({
      own: real,
      snap: { ...real, project, revision: real.revision + ++shownInstead / 1e6, select: [], shown: null },
      comparing: "version" in instead ? instead : null,
      watching: "member" in instead ? instead.member : null,
      ...carried(get(), project),
    });
    return true;
  },

  showOwn: () => {
    const { own } = get();
    if (own) set({ own: null, snap: { ...own, select: [], shown: null }, comparing: null, watching: null, ...carried(get(), own.project) });
  },

  setSnap: (snap, keepSelection = true, opened = false) => {
    const { own } = get();
    if (own?.sessionEpoch === snap.sessionEpoch) {
      if (snap.revision < own.revision) return;
      const { project, revision } = get().snap!;
      // The project itself is as it was, so what is shown in its place stays.
      if (snap.revision === own.revision) return set({ own: snap, snap: { ...snap, project, revision, select: [], shown: null }, aiRun: snap.openRunLabel });
      get().showOwn();
    }
    const previous = get().snap;
    if (previous?.sessionEpoch === snap.sessionEpoch && snap.revision < previous.revision) return;
    // A late reply from the project open before must not switch the editor back to it.
    if (previous && previous.sessionEpoch !== snap.sessionEpoch && !opened) return;
    // Clips, tracks and media the change left alone stay the same objects, so only what changed is drawn again.
    if (previous?.sessionEpoch === snap.sessionEpoch) snap.project = share(previous.project, snap.project);
    const ids = new Set(allClips(snap.project).map((c) => c.id));
    const fixed = lockedClips(snap.project);
    const kept = keepSelection ? get().selection.filter((id) => ids.has(id)) : [];
    const { cut, snap: prev } = get();
    // Opening loads a durable project. Only a new revision waits for a saved event.
    const switched = !prev || snap.sessionEpoch !== prev.sessionEpoch;
    const changed = !switched && snap.revision > prev.revision;
    // An asset id that now names another file, e.g. media an agent replaced, gets new previews.
    const rebound = switched ? [] : prev.project.assets.filter((a) => snap.project.assets.some((b) => b.id === a.id && b.path !== a.path)).map((a) => a.id);
    const without = <T,>(cache: Record<string, T>) => Object.fromEntries(Object.entries(cache).filter(([id]) => !rebound.includes(id.split("#")[0])));
    const dropped = (id: string) => switched || rebound.includes(id);
    revokePreviews(
      Object.entries(get().thumbs).flatMap(([id, url]) => (dropped(id) ? [url] : [])),
      Object.entries(get().filmstrips).flatMap(([id, strip]) => (dropped(id) ? [strip] : [])),
    );
    const moved = !switched && !sameTimeline(snap, prev);
    if (moved) leaveTimeline(prev, { timeUs: get().timeUs, zoom: get().zoom });
    const there = moved ? (viewOf(snap.path, openTimelineOf(snap)?.id ?? "") ?? { timeUs: 0, zoom: get().zoom, left: 0, top: 0 }) : null;
    const stops = (job: JobEvent) => switched && stopsFor(job, snap.project);
    for (const job of Object.values(get().jobs)) if (stops(job) && job.status === "running") stopping.add(job.id);
    set({
      snap,
      selection: (snap.select.length > 0 ? snap.select : kept).filter((id) => !fixed.has(id)),
      cut: snap.select.length === 0 && keepSelection && cut && mainCuts(snap.project).some((c) => c.clipId === cut) ? cut : null,
      saveState: switched ? "saved" : changed ? "saving" : get().saveState,
      timeUs: Math.min(get().timeUs, projectDuration(snap.project)),
      aiRun: snap.openRunLabel,
      own: null,
      comparing: null,
      watching: null,
      // A copied project can reuse asset ids for other files, so media previews start over.
      // An agent's jobs end with their project, whose last events never arrive; its other work stops with it.
      // Another timeline shows from where the user left it.
      ...(there ? { timeUs: Math.min(there.timeUs, projectDuration(snap.project)), zoom: there.zoom, generation: Infinity, seeks: get().seeks + 1 } : {}),
      ...(switched ? { clipboard: null, thumbs: {}, filmstrips: {}, waveforms: {}, jobs: Object.fromEntries(Object.entries(get().jobs).filter(([, j]) => j.kind !== "agent" && !stops(j))) } : {}),
      ...(rebound.length > 0 ? { thumbs: without(get().thumbs), filmstrips: without(get().filmstrips), waveforms: without(get().waveforms) } : {}),
    });
    if (there) {
      if (get().playing) api.pause();
      closeSource();
      api.seek(get().timeUs);
    }
    // An undo can change what the user is not looking at, so it says where.
    const said = !switched && changed ? shownText(snap.shown) : null;
    if (said) get().toast({ kind: "info", text: said });
    if (switched) waveformUse.clear();
    for (const id of rebound) get().reloadWaveform(id);
    if (switched && snap.agentBridgeError) {
      get().toast({ kind: "info", text: "AI agents can't connect to this project while it is open here. Your own editing works normally." });
    }
  },

  edit: (input, coalesce, on) => {
    if (aiLocked()) return Promise.resolve(null);
    // Keys are scoped to a gesture: one drag or one focus session is one undo step.
    const key = coalesce ? `${coalesce}#${gesture}` : null;
    return enqueue(async (epoch) => {
      const { snap } = get();
      const elsewhere = on && openTimelineOf(snap)?.id !== on ? on : undefined;
      const cmd = typeof input === "function" ? (snap && !elsewhere ? input(snap.project) : null) : input;
      if (!cmd || (Array.isArray(cmd) && cmd.length === 0)) return null;
      if (elsewhere) return api.applyEdits(Array.isArray(cmd) ? cmd : [cmd], key, epoch, elsewhere);
      return Array.isArray(cmd) ? api.applyEdits(cmd, key, epoch) : api.applyEdit(cmd, key, epoch);
    }, key);
  },

  undo: async () => {
    if (!aiLocked()) await enqueue(async (epoch) => (get().snap?.canUndo ? api.undo(epoch) : null));
  },

  redo: async () => {
    if (!aiLocked()) await enqueue(async (epoch) => (get().snap?.canRedo ? api.redo(epoch) : null));
  },

  select: (ids) => {
    const project = get().snap?.project;
    const fixed = project ? lockedClips(project) : null;
    set({ selection: fixed?.size ? ids.filter((id) => !fixed.has(id)) : ids, cut: null });
  },

  selectCut: (clipId) => set({ cut: clipId, selection: [] }),

  seek: (tUs) => {
    const snap = get().snap;
    const end = snap ? projectDuration(snap.project) : 0;
    const t = Math.max(0, Math.min(end, tUs));
    // Moving the playhead shows the timeline again.
    closeSource();
    set({ timeUs: t, seeks: get().seeks + 1, generation: Infinity });
    api.seek(t);
  },

  togglePlay: () => {
    if (sourceOpen()) toggleSourcePlay();
    else if (get().playing) api.pause();
    else {
      // Plays the project as it is, not a style previewed under the pointer; both calls reach the engine in order.
      endPreview(true);
      const { speed } = usePreview.getState();
      void (speed === 1 ? api.play() : api.playAt(speed));
    }
  },

  setZoom: (zoom) => set({ zoom: Math.max(MIN_ZOOM, Math.min(600, zoom)) }),

  toast: (t) => {
    const id = ++toastId;
    if (t.kind === "error") t = { ...t, text: plainError(t.text) };
    // A toast whose action no longer applies, or one saying the same again, makes room.
    let kept = get().toasts.filter((o) => (o.action?.valid?.() ?? true) && !(o.kind === t.kind && o.text === t.text && !o.action));
    while (kept.length >= 4) {
      const routine = kept.findIndex((o) => (o.kind === "info" || o.kind === "success") && !o.sticky);
      if (routine < 0) break;
      kept = kept.filter((_, i) => i !== routine);
    }
    // The toast times itself out (Toasts.tsx), so hovering or focusing it can pause the clock.
    set({ toasts: [...kept, { ...t, id }] });
  },

  dismissToast: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),

  loadThumb: (assetId) => loadPicture("thumbs", assetId, () => api.thumbnail(assetId).then((url) => url && blobUrl(url))),
  loadFilmstrip: (assetId) => loadPicture("filmstrips", assetId, () => api.filmstrip(assetId).then((strip) => strip && { ...strip, url: blobUrl(strip.url) })),

  showWaveform: (assetId, first, last) => {
    const view = ++waveformView;
    waveformViews.set(view, { assetId, first, last });
    for (let b = first; b <= last; b++) if (waveformUse.has(`${assetId}:${b}`)) touchWaveform(`${assetId}:${b}`);
    loadWaveform(assetId);
    return () => {
      waveformViews.delete(view);
      // After the commit, so a waveform that only moved has shown its new blocks first.
      queueMicrotask(() => {
        const waveforms = get().waveforms;
        const kept = evictWaveforms(waveforms);
        if (kept !== waveforms) set({ waveforms: kept });
      });
    };
  },

  reloadWaveform: (assetId) => {
    if (!assetId.includes("#")) for (const stem of ["voice", "background"] as const) get().reloadWaveform(waveformKey(assetId, stem));
    waveformGeneration.set(assetId, (waveformGeneration.get(assetId) ?? 0) + 1);
    const blocks = get().waveforms[assetId];
    // Kept on screen until the new ones arrive.
    if (blocks) set({ waveforms: { ...get().waveforms, [assetId]: Object.fromEntries(Object.entries(blocks).map(([b, block]) => [b, { ...block, complete: false }])) } });
    for (const key of waveformUse) if (key.startsWith(`${assetId}:`) && !blocks?.[Number(key.slice(assetId.length + 1))]) waveformUse.delete(key);
    loadWaveform(assetId);
  },
}));

// When the run ends its notice goes, and so does the read-only one when a project that saves opens.
useEditor.subscribe((s, prev) => {
  const gone = [prev.aiRun && !s.aiRun && AI_EDITING, prev.snap?.readOnly && !s.snap?.readOnly && readOnlyWhy(prev.snap)].filter(Boolean);
  if (gone.length && s.toasts.some((t) => gone.includes(t.text))) useEditor.setState({ toasts: s.toasts.filter((t) => !gone.includes(t.text)) });
});

/** The label of the run a plugin started from the Plugins tab. */
export const PLUGIN_RUN = "Plugin: ";

/** Most plugins finish in a few milliseconds; a lock shown for them would only flash. */
const PLUGIN_LOCK_DELAY_MS = 400;
let lockTimer = 0;
useEditor.subscribe((s, prev) => {
  if (!!s.aiRun === !!prev.aiRun) return;
  if (s.aiRun) taken = false;
  window.clearTimeout(lockTimer);
  if (s.aiRun?.startsWith(PLUGIN_RUN)) lockTimer = window.setTimeout(() => useEditor.setState({ lockShown: !!useEditor.getState().aiRun }), PLUGIN_LOCK_DELAY_MS);
  else useEditor.setState({ lockShown: !!s.aiRun });
});

/** The open canvas's `canvasUnit`. */
export const useCanvasUnit = () => useEditor((s) => (s.snap ? canvasUnit(s.snap.project.canvas) : 1));
/** Whether the editor shows a version, or an agent's copy once no agent works, rather than the project. */
const showsVersion = (s: EditorState) => s.comparing !== null || (s.watching !== null && s.aiRun === null);
/** Why the editing controls are locked: another device edits the project, versions are compared, or an agent's run is open. */
export const lockWhy = (s: EditorState) => (s.snap?.elsewhere ? readOnlyWhy(s.snap) : showsVersion(s) ? COMPARING : s.aiRun !== null && s.lockShown ? AI_EDITING : null);
export const useLockWhy = () => useEditor(lockWhy);
export const useAiLocked = () => useLockWhy() !== null;

/**
 * The playhead for readouts that follow it, such as keyframed values in the inspector: in 0.1 s steps while
 * playing, so they re-render ten times a second instead of every frame; exact when paused or scrubbing.
 * Edits read the exact `timeUs`.
 */
export const readoutTime = (s: { playing: boolean; timeUs: number }) => (s.playing ? Math.floor(s.timeUs / 100_000) * 100_000 : s.timeUs);

/** Assets the timeline shows, as a clip, as the picture behind a person or in a graphic. */
export const usedAssets: (project: Project) => Set<string> = perProject((project) => new Set(allClips(project).flatMap(clipAssets)));

/**
 * Where sound added at the playhead starts: at the playhead, or at the start of the video while the playhead stands
 * at its end, as after adding clips with +, where none of the sound would be exported.
 */
export function soundStartUs(): number {
  const { snap, timeUs } = useEditor.getState();
  return snap ? soundStart(snap.project, timeUs) : timeUs;
}


/**
 * Cut that transition presets apply to: the selected cut, else the cut before the selected
 * main-track clip, else the cut nearest the playhead.
 */
export function transitionTarget(project: Project, selection: string[], cut: string | null, timeUs: number): Cut | null {
  const cuts = mainCuts(project);
  if (cuts.length === 0) return null;
  const picked = cut ?? (selection.length === 1 ? selection[0] : null);
  const own = picked ? cuts.find((c) => c.clipId === picked) : undefined;
  if (own) return own;
  return cuts.reduce((best, c) => (Math.abs(c.atUs - timeUs) < Math.abs(best.atUs - timeUs) ? c : best));
}

/**
 * The clip Whole clip in the Effects tab works on: the one selected video or picture, else the main-track clip at
 * `timeUs`, else the last one before it. Never an adjustment layer: one just added as a hit is selected, and the next
 * look is meant for the video.
 */
export function effectTarget(project: Project, selection: string[], timeUs: number): Clip | null {
  const own = selection.length === 1 ? findClip(project, selection[0]) : null;
  if (own?.clip.content.type === "media" && own.track.kind !== "audio") return own.clip;
  return mainClips(project).findLast((c) => c.startUs <= timeUs) ?? null;
}

/** Selects the cut before `clipId` and opens the Transitions tab on it. */
export function openCut(clipId: string) {
  useEditor.getState().selectCut(clipId);
  openLibrary("transitions");
}

/** Shows the library on `tab`, also where it is folded into its rail. */
export function openLibrary(tab: PanelTab) {
  useEditor.setState({ panelTab: tab, libraryOpen: true });
}

/** Puts `kind` on the cut before `clipId`, at the length the cut has or the default one, then opens the cut. */
export async function addTransition(clipId: string, kind: TransitionKind = "dissolve", look?: Transition["look"]) {
  const snap = await useEditor.getState().edit((project) => {
    const cut = mainCuts(project).find((c) => c.clipId === clipId);
    return cut ? { type: "setTransition", clipId, transition: { kind, durationUs: cut.transition?.durationUs ?? DEFAULT_TRANSITION_US, look } } : null;
  });
  if (snap) openCut(clipId);
  return snap;
}

/** The key's action: a Dissolve on the cut the Transitions tab would name, or that cut opened when it has a transition. */
export function addTransitionHere() {
  const s = useEditor.getState();
  if (!s.snap) return;
  const target = transitionTarget(s.snap.project, s.selection, s.cut, s.timeUs);
  if (!target) return s.toast({ kind: "info", text: "Put two clips on the main track to add a transition between them." });
  if (target.transition) openCut(target.clipId);
  else void addTransition(target.clipId);
}

/** The transitions on the project's cuts, each once, in the order of the cuts. */
export function transitionsInUse(project: Project): Pick<Transition, "kind" | "look">[] {
  const used: Pick<Transition, "kind" | "look">[] = [];
  for (const { transition: t } of mainCuts(project)) if (t && !used.some((u) => sameTransition(t, u))) used.push(t);
  return used;
}

/** Gives every cut on the main track the kind and length of the cut before `clipId`, as one step, and says so. */
export async function applyTransitionToAll(clipId: string) {
  const { edit, toast } = useEditor.getState();
  let said = "";
  const snap = await edit((project) => {
    const { transition, cuts } = cutsToMatch(project, clipId);
    if (!transition || cuts.length === 0) return null;
    said = onAllCuts(project, transition);
    return cuts.map((c) => ({ type: "setTransition", clipId: c.clipId, transition }) satisfies EditCmd);
  });
  if (snap) toast({ kind: "info", text: said, action: undoAction(snap) });
}

/** `textScale` of each clip, following the playhead only while one of them has keyframes. */
export function useTextScales(clips: Clip[]): number[] {
  const keyed = clips.some((c) => c.keyframes.length > 0);
  const timeUs = useEditor((s) => (keyed ? s.timeUs : 0));
  return clips.map((c) => textScale(c, timeUs));
}

/** Queues an edit built from the clip's latest confirmed state; skipped when the clip is gone. */
export function editClip(clipId: string, build: (clip: Clip, track: Track, project: Project) => EditCmd | EditCmd[] | null, coalesce?: string) {
  return useEditor.getState().edit((project) => {
    const found = findClip(project, clipId);
    return found ? build(found.clip, found.track, project) : null;
  }, coalesce);
}

/** Queues one edit, all or nothing, built from the latest confirmed state of every clip in `ids`. */
export function editClips(ids: string[], build: (clip: Clip, track: Track, project: Project) => EditCmd | EditCmd[] | null, coalesce?: string) {
  return useEditor.getState().edit(
    (project) =>
      ids.flatMap((id) => {
        const found = findClip(project, id);
        const cmd = found ? build(found.clip, found.track, project) : null;
        return cmd === null ? [] : Array.isArray(cmd) ? cmd : [cmd];
      }),
    coalesce,
  );
}

export function setClipTransform(clipId: string, patch: TransformPatch, coalesce?: string) {
  const timeUs = useEditor.getState().timeUs;
  return editClip(clipId, (clip, _track, project) => transformEdit(clip, project, timeUs, patch), coalesce);
}

export async function deleteSelection() {
  const { selection, cut, edit, select, selectCut, toast } = useEditor.getState();
  if (cut) {
    const snap = await edit({ type: "setTransition", clipId: cut, transition: null });
    if (snap) {
      selectCut(null);
      toast({ kind: "info", text: "Transition removed", action: undoAction(snap) });
    }
    return;
  }
  if (selection.length === 0) return;
  const snap = await edit({ type: "deleteClips", clipIds: selection });
  if (snap) {
    // Drops only the deleted clips: the timeline may already have selected the clip that took focus.
    select(useEditor.getState().selection.filter((id) => !selection.includes(id)));
    toast({ kind: "info", text: selection.length === 1 ? "Clip deleted" : `${selection.length} clips deleted`, action: undoAction(snap) });
  }
}

const sentence = (text: string) => text[0].toUpperCase() + text.slice(1);

export async function splitAtPlayhead() {
  const { snap, selection, timeUs, edit, toast } = useEditor.getState();
  if (!snap) return;
  const at = Math.round(timeUs);
  const blocker = splitBlocker(snap.project, selection, at);
  if (blocker) {
    toast({ kind: "info", text: `${sentence(blocker)} to split it.` });
    return;
  }
  const ids = splitTargets(snap.project, selection, at).map((c) => c.id);
  // One batch: one undo step, and every second half stays selected. An earlier queued edit may
  // have removed a target; it is skipped rather than replaced by another clip.
  await edit((project) => splitEdits(project, ids, at));
}

/** The video clip whose frame Freeze holds: the topmost selected clip under the playhead, else the main-track one. */
function freezeTarget(project: Project, selection: string[], timeUs: number): Clip | null {
  const under = (c: Clip) => timeUs >= c.startUs && timeUs < c.startUs + c.durationUs;
  const videoTracks = project.tracks.filter((t) => t.kind === "video");
  const selected = videoTracks.flatMap((t) => t.clips.filter((c) => selection.includes(c.id) && under(c))).at(-1);
  return selected ?? mainClips(project).find(under) ?? null;
}

/** Why Freeze has no frame of `clip` (by default the one under the playhead) to hold, as what to do next; null when it has one. */
export function freezeBlocker(project: Project, selection: string[], timeUs: number, clip = freezeTarget(project, selection, timeUs)): string | null {
  const track = clip && findClip(project, clip.id)?.track;
  if (!clip || clip.content.type !== "media" || track?.kind !== "video") return "move the playhead over a video clip to freeze its frame";
  if (track.locked) return `unlock the ${track.name || "Video"} track to freeze its frame`;
  const { assetId } = clip.content;
  if (isFreeze(clip)) return "this clip is already a freeze frame";
  if (project.assets.find((a) => a.id === assetId)?.kind !== "video") return "an image is already still; move the playhead over a video clip";
  if (timeUs < clip.startUs || timeUs >= clip.startUs + clip.durationUs) return "move the playhead over this clip to freeze its frame";
  return null;
}

/** Holds the frame under the playhead for 3 s between the halves of its clip, `clip` or the one Freeze takes, as one undo step. */
export async function freezeAtPlayhead(clip?: Clip) {
  const { snap, selection, timeUs, edit, toast } = useEditor.getState();
  if (!snap) return;
  const at = Math.round(timeUs);
  const target = clip ?? freezeTarget(snap.project, selection, at);
  const blocker = freezeBlocker(snap.project, selection, at, target);
  if (blocker) {
    toast({ kind: "info", text: `${sentence(blocker)}.` });
    return;
  }
  const id = target?.id;
  // An earlier queued edit may have removed or moved the clip; then nothing freezes rather than another frame.
  await edit((project) => {
    const found = id ? findClip(project, id) : null;
    const still = found && at >= found.clip.startUs && at < found.clip.startUs + found.clip.durationUs;
    return still && id ? [{ type: "freezeFrame", clipId: id, atUs: at, durationUs: null }] : [];
  });
}

export async function duplicateSelection() {
  const { selection, edit } = useEditor.getState();
  if (selection.length === 0) return;
  // One batch: one undo step, and the snapshot selects every copy.
  await edit((project) => duplicateEdits(project, selection));
}

/** Copies the selected clips of video tracks onto a new track right above their own, at the same time, as one undo step. */
export async function duplicateAsLayer() {
  const { selection, edit } = useEditor.getState();
  await edit((project) => {
    const clipIds = selection.filter((id) => onVideoTrack(project, id));
    return clipIds.length ? { type: "duplicateAsLayer", clipIds } : null;
  });
}

const clipCount = (n: number) => (n === 1 ? "1 clip" : `${n} clips`);

/** Says how many clips were copied or cut, replacing what an earlier copy said. */
function sayCopied(n: number, verb: "copied" | "cut", action?: NonNullable<Toast["action"]>) {
  const { toasts, toast } = useEditor.getState();
  useEditor.setState({ toasts: toasts.filter((t) => !/^(Clip|\d+ clips) copied$/.test(t.text)) });
  toast({ kind: "info", text: n === 1 ? `Clip ${verb}` : `${n} clips ${verb}`, action });
}

/**
 * Copies the selected clips as they are once the edits queued before are done; pastes queued after it get
 * them. Copying changes nothing, so it works while the AI edits.
 */
export function copySelection() {
  const ids = useEditor.getState().selection;
  if (ids.length === 0) return;
  void enqueue(async () => {
    const snap = useEditor.getState().snap;
    const clips = snap ? copiesOf(snap.project, ids) : [];
    if (clips.length === 0) return null;
    useEditor.setState({ clipboard: clips, clipboardUnit: canvasUnit(snap!.project.canvas) });
    sayCopied(clips.length, "copied");
    return null;
  });
}

/** Copies the selected clips and deletes them as one undo step; a toast offers Undo. */
export async function cutSelection() {
  const { selection, edit } = useEditor.getState();
  if (selection.length === 0) return;
  let clips: CopiedClip[] = [];
  const snap = await edit((project) => {
    clips = copiesOf(project, selection);
    // Filled at its turn in the queue, so a paste pressed right after gets these clips.
    if (clips.length > 0) useEditor.setState({ clipboard: clips, clipboardUnit: canvasUnit(project.canvas) });
    return clips.length > 0 ? { type: "deleteClips", clipIds: clips.map((c) => c.clip.id) } : null;
  });
  if (!snap) return;
  useEditor.getState().select(useEditor.getState().selection.filter((id) => !selection.includes(id)));
  sayCopied(clips.length, "cut", undoAction(snap));
}

export const nothingCopied = () => `Nothing to paste. Copy clips${shownKey("copy") ? ` with ${shownKey("copy")}` : ""} first.`;

/** Pastes the copied clips at the playhead as one undo step; the pasted clips are selected. */
export async function pasteClips() {
  const { timeUs, edit, toast } = useEditor.getState();
  await edit(() => {
    const { clipboard: clips, clipboardUnit: unit } = useEditor.getState();
    if (!clips) toast({ kind: "info", text: nothingCopied() });
    return clips && { type: "pasteClips", clips, atUs: Math.round(timeUs), unit };
  });
}

/** Why the copied attributes cannot go on the selection, or null when they can. */
export function pasteAttributesBlocker(project: Project, selection: string[], clipboard: CopiedClip[] | null): string | null {
  if (!clipboard) return nothingCopied();
  if (attributeTargets(project, selection, clipboard).length > 0) return null;
  return `Select ${lookNames(clipboard)} to paste the copied attributes onto.`;
}

/** Gives the selected clips the attributes of the copied clip of their kind, as one undo step; a toast offers Undo. */
export async function pasteAttributes() {
  const { selection, edit, toast } = useEditor.getState();
  let pasted = 0;
  const done = await edit((project) => {
    const { clipboard, clipboardUnit: unit } = useEditor.getState();
    const blocker = pasteAttributesBlocker(project, selection, clipboard);
    if (blocker) toast({ kind: "info", text: blocker });
    const groups = blocker ? [] : attributeTargets(project, selection, clipboard);
    pasted = groups.reduce((n, g) => n + g.clipIds.length, 0);
    return groups.map(({ source, clipIds }): EditCmd => ({ type: "pasteAttributes", source, clipIds, unit }));
  });
  if (!done) return;
  const left = selection.length - pasted;
  const rest = left > 0 ? `; ${clipCount(left)} of another kind left as ${left === 1 ? "it was" : "they were"}` : "";
  toast({ kind: "info", text: `Attributes pasted to ${clipCount(pasted)}${rest}`, action: undoAction(done) });
}

/** Links the other tracks to edits of main-track clips, or unlinks them, as one undo step; a toast says what that does. */
export async function toggleTrackLink() {
  const { edit, toast } = useEditor.getState();
  let linked = false;
  const done = await edit((project) => {
    linked = !!project.unlinked;
    return { type: "linkTracks", linked };
  });
  if (!done) return;
  const text = linked
    ? "Tracks linked: captions, overlays and sound move with the main track again"
    : "Tracks unlinked: captions, overlays and sound stay where they are when you cut the main track";
  toast({ kind: "info", text, action: undoAction(done) });
}

/**
 * CapCut's Q and W: delete the part of the clip left or right of the playhead. On the main track
 * the time is cut from every track that does not stay in place, so captions and overlays stay in
 * sync, or from the main track alone while the tracks are unlinked; clips on other tracks are trimmed.
 * Selected clips under the playhead win over the main track.
 */
export async function deleteSide(side: "left" | "right") {
  const { snap, selection, timeUs, edit, seek, toast } = useEditor.getState();
  if (!snap) return;
  const t = Math.round(timeUs);
  const blocker = splitBlocker(snap.project, selection, t);
  if (blocker) {
    toast({ kind: "info", text: `${sentence(blocker)} to delete one side of it.` });
    return;
  }
  const ids = splitTargets(snap.project, selection, t).map((c) => c.id);
  let cutAt: number | null = null;
  const done = await edit((project) => {
    const sides = sideEdits(project, ids, side, t);
    cutAt = sides.cutAtUs;
    return sides.cmds;
  });
  // What was right of the playhead now starts where the deleted part began.
  if (done && cutAt !== null) seek(cutAt);
}

/** Selects every clip on the track of `clipId`. */
export function selectTrack(clipId: string) {
  const { snap, select } = useEditor.getState();
  const found = snap && findClip(snap.project, clipId);
  if (found) select(found.track.clips.map((c) => c.id));
}

/** Moves the sound of each clip to an audio track, as one undo step. */
export async function detachAudio(clipIds: string[]) {
  const { edit, toast } = useEditor.getState();
  const snap = await edit(clipIds.map((clipId): EditCmd => ({ type: "detachAudio", clipId })));
  const text = clipIds.length === 1 ? "Audio moved to its own track" : `Audio of ${clipIds.length} clips detached`;
  if (snap) toast({ kind: "info", text, action: undoAction(snap) });
}

/** Adds the shape at the playhead, centred, for 3 s, and selects it, so the inspector shows its Shape tab. */
export function addShape(kind: ShapeKind) {
  const { edit, timeUs } = useEditor.getState();
  return edit({ type: "addShape", startUs: Math.round(timeUs), durationUs: null, kind, style: null, transform: null });
}

/** Adds an adjustment layer from the playhead for 3 s and selects it, so the inspector shows its Color tab. */
export function addAdjustmentLayer() {
  const { edit, timeUs } = useEditor.getState();
  return edit({ type: "addAdjustment", startUs: Math.round(timeUs), durationUs: null, adjust: null });
}

/** Why the selection has no media to replace, or null when it is one media clip that takes other media. */
export function replaceBlocker(project: Project, selection: string[]): string | null {
  if (selection.length === 0) return "Select a clip first";
  if (selection.length > 1) return "Select one clip to replace its media";
  const clip = findClip(project, selection[0])?.clip;
  if (!clip) return "Select a clip first";
  if (clip.content.type !== "media") return "Only video, image and sound clips take other media";
  if (isFreeze(clip)) return "A freeze frame holds a frame of its video; freeze a frame of the other media instead";
  return null;
}

/** Why Rotate 90° has nothing to turn in the selection, or null. */
export function rotateBlocker(project: Project, selection: string[]): string | null {
  if (selection.length === 0) return "Select a clip first";
  const kinds = selection.map((id) => findClip(project, id)?.track.kind);
  return kinds.some((k) => k && k !== "audio") ? null : "Audio has no picture to turn";
}

/** Turns the selected pictures and texts a quarter turn clockwise, keyframes by the same angle, as one undo step. */
export function rotateSelection() {
  return editClips(useEditor.getState().selection, rotateEdits);
}

/** A video or image: media on a video track, which only takes pictures. */
const flippable = (found: { clip: Clip; track: Track } | null) => !!found && found.track.kind === "video" && found.clip.content.type === "media";

/** Why Flip has no picture to mirror in the selection, or null. */
export function flipBlocker(project: Project, selection: string[]): string | null {
  if (selection.length === 0) return "Select a clip first";
  return selection.some((id) => flippable(findClip(project, id))) ? null : "Only videos and images flip";
}

/**
 * Mirrors the videos and images among `ids` left to right or top to bottom, as one undo step; when every one of them
 * already is, it flips them back.
 */
export function flipClips(ids: string[], axis: FlipAxis) {
  return useEditor.getState().edit((project) => {
    const clips = ids.map((id) => findClip(project, id)).filter(flippable).map((found) => found!.clip);
    if (clips.length === 0) return null;
    const on = !clips.every((clip) => flipsOf(clip)[axis === "horizontal" ? 0 : 1]);
    return clips.map((clip): EditCmd => (axis === "horizontal" ? { type: "updateClip", clipId: clip.id, flipHorizontal: on } : { type: "updateClip", clipId: clip.id, flipVertical: on }));
  });
}

export const flipSelection = (axis: FlipAxis) => flipClips(useEditor.getState().selection, axis);

export type VoiceChange = { cleanVoice?: boolean; dereverb?: number; normalize?: boolean; leveler?: number };

/** Changes Voice settings of the media clips in `ids`, as one undo step. */
export function setVoice(ids: string[], change: VoiceChange, coalesce?: string) {
  return editClips(ids, (c) => (c.content.type === "media" ? { type: "updateClip", clipId: c.id, ...change } : null), coalesce);
}

/** Sets what shows behind the person on video and image clips, as one undo step. */
export function setBackground(ids: string[], background: Background, coalesce?: string) {
  return editClips(ids, (c) => (c.content.type === "media" ? { type: "updateClip", clipId: c.id, background } : null), coalesce);
}

/** Changes the blurred backgrounds of these clips, each keeping what `patch` leaves out. */
export function patchBlur(ids: string[], patch: Partial<Omit<Extract<Background, { type: "blur" }>, "type">>, coalesce?: string) {
  return editClips(
    ids,
    (c) => (c.content.type === "media" && c.content.background?.type === "blur" ? { type: "updateClip", clipId: c.id, background: { ...c.content.background, ...patch } } : null),
    coalesce,
  );
}

/** Turns eye contact on or off for these video clips (`crates/engine/src/eyes.rs`). */
export function setEyeContact(ids: string[], eyeContact: boolean) {
  return editClips(ids, (c, _track, project) => {
    if (c.content.type !== "media") return null;
    const assetId = c.content.assetId;
    return project.assets.some((a) => a.id === assetId && a.kind === "video") ? { type: "updateClip", clipId: c.id, eyeContact } : null;
  });
}

export const stabilizeOf = (clip: Clip): Stabilize => (clip.content.type === "media" ? (clip.content.stabilize ?? { type: "none" }) : { type: "none" });

/** Steadies the camera of these video clips, or shows them as recorded again (`crates/engine/src/stabilize.rs`). */
export function setStabilize(ids: string[], stabilize: Stabilize, coalesce?: string) {
  return editClips(
    ids,
    (c, _track, project) => {
      if (c.content.type !== "media") return null;
      const assetId = c.content.assetId;
      return project.assets.some((a) => a.id === assetId && a.kind === "video") ? { type: "updateClip", clipId: c.id, stabilize } : null;
    },
    coalesce,
  );
}

/** Shows the enhanced copies of these video and image clips, or their originals again (`crates/engine/src/enhance.rs`). */
export function setEnhance(ids: string[], enhance: boolean) {
  return editClips(ids, (c) => (c.content.type === "media" ? { type: "updateClip", clipId: c.id, enhance } : null));
}

/** Stops the jobs `kind` of the files at `paths` once `off` took their clips that are `on` off the open timeline, as a closed one may need them too. */
async function stopPreparing(kind: "enhance" | "stabilize", paths: string[], on: (clip: Clip) => boolean, off: (ids: string[]) => Promise<unknown>) {
  const project = useEditor.getState().snap?.project;
  if (!project) return;
  const files = new Set(project.assets.filter((a) => paths.includes(a.path)).map((a) => a.id));
  const clips = project.tracks.flatMap((t) => t.clips).filter((c) => c.content.type === "media" && files.has(c.content.assetId) && on(c));
  await off(clips.map((c) => c.id));
  for (const path of paths) void api.cancelJob(`${kind}:${path}`);
}

/**
 * Stops enhancing the files at `paths`: every clip of them on the open timeline shows its original again, as one undo step.
 * What is made stays, and a closed timeline that shows them enhanced goes on once it opens.
 */
export const stopEnhancing = (paths: string[]) => void stopPreparing("enhance", paths, (c) => c.content.type === "media" && !!c.content.enhance, (ids) => setEnhance(ids, false));

/** Stops measuring how the camera moved in the files at `paths`, as `stopEnhancing` stops enhancing them. */
export const stopStabilizing = (paths: string[]) => void stopPreparing("stabilize", paths, (c) => stabilizeOf(c).type !== "none", (ids) => setStabilize(ids, { type: "none" }));

/**
 * The jobs `${kind}:${key}` of these keys, such as finding the person in files for their clips' backgrounds (`matte`)
 * or preparing their sound for the Voice section (`voice`, `dereverb`, `level`): how far the least done running job
 * is (0 while it starts), or why one failed; null when nothing is left to do.
 */
export function useJobs(kind: string, keys: string[]) {
  return useEditor(
    useShallow((s) => {
      const jobs = keys.map((k) => s.jobs[`${kind}:${k}`]).filter(Boolean);
      const running = jobs.filter((j) => j.status === "running");
      if (running.length > 0) return { progress: Math.min(...running.map((j) => j.progress)), failed: null };
      const failed = jobs.find((j) => j.status === "failed");
      return failed ? { progress: null, failed: failed.message ?? "" } : null;
    }),
  );
}

/** Gives every caption the look named `name` as one undo step, and offers Undo: one click changes every caption, karaoke included. */
export async function applyCaptionLook(look: CaptionLook, name: string, trackId?: string) {
  const snap = await useEditor.getState().edit((project) => captionLookCmds(project, look, trackId));
  const count = snap && captionTrack(snap.project, trackId)?.clips.length;
  if (count) useEditor.getState().toast({ kind: "info", text: `${name} applied to ${count === 1 ? "the caption" : `all ${count} captions`}`, action: undoAction(snap) });
}

/** How long the pointer rests on a style before the preview draws it, so sweeping across tiles draws only where it stops. */
const PREVIEW_DELAY_MS = 120;
/** How long the preview keeps a style after the pointer leaves it, so moving to the next tile goes straight to it. */
const PREVIEW_END_MS = 150;
/** Grows also over a reload of the page, as the backend keeps the last one it drew. */
let previewId = Date.now();
let previewTimer = 0;
let endTimer = 0;
let previewing = false;

/**
 * Draws the project in the preview as `input` would leave it, without an edit, until `endPreview`: what a style tile
 * under the pointer or the keyboard's focus would do, drawn by the renderer the export uses. It draws the restyled
 * texts without animations, the style's or their own, as the playhead often sits where an entry animation hides them. Not while an AI run or playback goes on.
 */
export function previewEdit(input: EditInput) {
  window.clearTimeout(previewTimer);
  window.clearTimeout(endTimer);
  previewTimer = window.setTimeout(() => {
    const { snap, aiRun, playing } = useEditor.getState();
    if (!snap || aiRun || playing) return void endPreview(true);
    const out = typeof input === "function" ? input(snap.project) : input;
    const cmds = (Array.isArray(out) ? out : out ? [out] : []).flatMap((c): EditCmd[] => {
      if (c.type === "setAnimation") return [];
      if (c.type !== "updateClip" || !c.style) return [c];
      const still = (slot: "in" | "out"): EditCmd => ({ type: "setAnimation", clipId: c.clipId, slot, animation: null });
      return [c, still("in"), still("out")];
    });
    if (cmds.length === 0) return;
    previewing = true;
    api.previewEdits(++previewId, cmds, snap.sessionEpoch).catch((e) => console.error("preview_edits", e));
  }, PREVIEW_DELAY_MS);
}

/** Draws the project with `cmds` applied in the preview at once, until `endPreview`: what a clip edge being dragged would leave. */
export function showEdit(cmds: EditCmd[]) {
  window.clearTimeout(previewTimer);
  window.clearTimeout(endTimer);
  const snap = useEditor.getState().snap;
  if (!snap) return;
  previewing = true;
  api.previewEdits(++previewId, cmds, snap.sessionEpoch).catch((e) => console.error("preview_edits", e));
}

/** Has the preview play and draw the project with `cmds` applied until it gets `null`, also while it plays, unlike `previewEdit`. */
export function sendPreview(cmds: EditCmd[] | null) {
  const epoch = useEditor.getState().snap?.sessionEpoch;
  return api.previewEdits(++previewId, cmds, epoch).catch((e) => console.error("preview_edits", e));
}

/** Has the preview draw the captions the words would get in `look` until `sendPreview(null)`; `standIn` where none are recognised yet. */
export function sendCaptions(look: CaptionLook, standIn: string | null, atUs: number, solid: boolean) {
  const epoch = useEditor.getState().snap?.sessionEpoch;
  return api.previewCaptions(++previewId, look, standIn, atUs, solid, epoch);
}

/** Keeps what the preview draws but drops a preview still waiting: a tile's click applies the change it previews. */
export function settlePreview() {
  window.clearTimeout(previewTimer);
}

/**
 * Handlers that preview `input` while a tile is pointed at or has the keyboard's focus, and settle before its click
 * applies it, so the preview never flashes back to the project first. Leaving always ends a preview, also one a lock
 * that came meanwhile disabled the tile under.
 */
export function previewHandlers(input: EditInput | null | undefined) {
  const end = () => endPreview();
  if (!input) return { onPointerLeave: end, onBlur: end };
  const show = () => previewEdit(input);
  return { onPointerEnter: show, onFocus: show, onPointerLeave: end, onBlur: end, onClickCapture: settlePreview };
}

/** Draws the project as it is again after `previewEdit`, a moment later unless `now`, so the next tile replaces it first. */
export function endPreview(now = false) {
  window.clearTimeout(previewTimer);
  window.clearTimeout(endTimer);
  const end = () => {
    if (!previewing) return;
    previewing = false;
    api.previewEdits(++previewId, null, useEditor.getState().snap?.sessionEpoch).catch((e) => console.error("preview_edits", e));
  };
  if (now) end();
  else endTimer = window.setTimeout(end, PREVIEW_END_MS);
}

// An AI run or playback that starts while a style is previewed works on the project as it is.
useEditor.subscribe((s, before) => {
  if ((s.aiRun && !before.aiRun) || (s.playing && !before.playing)) endPreview(true);
});

/** Moves the playhead past the entry animation of a clip starting at `startUs` when it sits inside it, so the text shows. */
export function showPastEntry(startUs: number, animIn: Animation | null | undefined) {
  const { timeUs, seek } = useEditor.getState();
  if (animIn && timeUs >= startUs && timeUs < startUs + animIn.durationUs) seek(startUs + animIn.durationUs);
}

/** Changes part of every caption's style, keeping the rest of each (`restyleCaptionEdits`), as one undo step. */
export function restyleCaptions(patch: StylePatch, coalesce?: string, trackId?: string) {
  return useEditor.getState().edit((project) => {
    const track = captionTrack(project, trackId);
    return track ? restyleCaptionEdits(track, patch, useEditor.getState().timeUs) : null;
  }, coalesce);
}

/** Makes the words key, or plain, as one undo step (`keyWordEdits`). */
export function markKeyWords(words: CaptionWordRef[], key: boolean) {
  if (words.length) void useEditor.getState().edit(keyWordEdits(words, key));
}

/** Moves, scales, turns or fades every caption the same way, as one undo step; captions with keyframes keep theirs. */
export function placeCaptions(transform: Partial<Omit<Transform, "crop" | "mask" | "masks">>, coalesce?: string, trackId?: string) {
  return useEditor.getState().edit((project) => {
    const track = captionTrack(project, trackId);
    return track ? { type: "restyleTrack", trackId: track.id, transform } : null;
  }, coalesce);
}

/**
 * Punches in on the suggested sentences after the edits queued before, as one undo step, and offers
 * Undo. Clips with keyframes keep their motion and the toast says so. Resolves to whether it ran.
 */
export async function applyZooms(key: string, zooms: { from: number; to: number; scale: number }[]): Promise<boolean> {
  if (aiLocked()) return false;
  const out: { done?: ZoomsApplied } = {};
  await enqueue(async (epoch) => (out.done = await api.applyZooms(key, zooms, epoch)).snapshot);
  const done = out.done;
  if (!done) return false;
  const clips = (n: number) => `${n} clip${n === 1 ? "" : "s"} with keyframes`;
  if (!done.changed) {
    useEditor.getState().toast({ kind: "info", text: `Nothing zoomed: the sentences lie on ${clips(done.skipped)}, which keep their own motion.` });
    return true;
  }
  const kept = done.skipped > 0 ? `; ${clips(done.skipped)} kept their own motion` : "";
  const text = `Zoomed in on ${zooms.length} sentence${zooms.length === 1 ? "" : "s"}${kept}`;
  useEditor.getState().toast({ kind: "info", text, action: undoAction(done.snapshot) });
  return true;
}

/** The export dialog on Recap, showing how this AI run, or with null everything since the import, cut the video. */
export function openRecap(runId: string | null) {
  useEditor.setState({ exportOpen: true, exportRecap: { runId } });
}

/** The exports and cover exports running now, the dialog's first. */
export function runningExports(jobs: Record<string, JobEvent>, first: string | null = null): JobEvent[] {
  const running = Object.values(jobs).filter((j) => j.status === "running" && (j.kind === "export" || j.id.startsWith("cover-export:")));
  return running.sort((a, b) => Number(b.id === first) - Number(a.id === first));
}

const estimates = new Map<string, { fromMs: number; from: number; progress: number; endMs: number | null }>();

/**
 * "8 s left" or "3 min left" from how far a job got since it started; null until that says something. The time counts
 * down by the clock, and moves only when the pace so far says it is clearly off, so it does not flicker.
 */
export function exportEta(job: Pick<JobEvent, "id" | "progress">, startedAtMs: number | undefined, nowMs = Date.now()) {
  const { id, progress } = job;
  if (!startedAtMs) return null;
  let e = estimates.get(id);
  if (!e || progress < e.progress) estimates.set(id, (e = { fromMs: e ? Date.now() : startedAtMs, from: e ? progress : 0, progress: -1, endMs: null }));
  if (progress !== e.progress) {
    e.progress = progress;
    const done = progress - e.from;
    if (done >= 0.03) {
      const at = Date.now();
      const left = ((at - e.fromMs) / done) * (1 - progress);
      if (e.endMs === null || Math.abs(at + left - e.endMs) > Math.max(2000, left * 0.15)) e.endMs = at + left;
    }
  }
  if (e.endMs === null || progress >= 1) return null;
  const seconds = (e.endMs - nowMs) / 1000;
  return seconds < 60 ? `${Math.max(1, Math.ceil(seconds))} s left` : `${Math.ceil(seconds / 60)} min left`;
}

/** Why the project cannot be exported while the editor shows a version or an agent's copy in its place, or null. */
export const exportBlocked = (s: EditorState) => (s.own === null ? null : s.comparing !== null ? "Use a version or keep the project as it is, then export." : "Export when the agents are done.");

/** Export, also Ctrl+E: while an export runs its popover opens, where it can be followed or cancelled; else the dialog. */
export function openExport() {
  const { snap, jobs, toast } = useEditor.getState();
  const why = exportBlocked(useEditor.getState());
  if (runningExports(jobs).length) useEditor.setState({ exportPopover: true });
  else if (why) toast({ kind: "info", text: why });
  else if (snap && projectDuration(snap.project) > 0) useEditor.setState({ exportOpen: true });
}
