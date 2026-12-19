import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import { api, errorText, plainError } from "./api";
import { closeSource, sourceOpen, toggleSourcePlay } from "./source";
import { clipOffset, keyframeTolerance, ownTransform, transformAt, upsertKeyframe } from "./keyframes";
import { flipsOf, type FlipAxis } from "./flip";
import { DEFAULT_TRANSITION_US, TRANSITIONS, canvasUnit, scaleStyle } from "./presets";
import { LIMITS } from "./limits";
import { US, lastFrame } from "./time";
import type { Animation, Asset, Background, Clip, CopiedClip, Delivery, EditCmd, Filmstrip, JobEvent, Project, ProjectVersion, ShapeKind, Snapshot, ModelQuestion, TextStyle, TimeRange, Track, Transform, Transition, TransitionKind, ZoomsApplied } from "./types";
import type { CaptionLook } from "./speech";
import { keysOf } from "./keys";
import { usePreview } from "./preview";

export interface Toast {
  id: number;
  /** Errors and warnings stay until dismissed; info and success close by themselves unless `sticky`. */
  kind: "info" | "success" | "warning" | "error";
  text: string;
  sticky?: boolean;
  /** `valid`: the action is offered only while it holds, e.g. Undo while its step is still the newest. */
  action?: { label: string; run: () => void; valid?: () => boolean };
  /** A second choice beside `action`, such as Download from GitHub beside Try again; both then sit under the text. */
  secondary?: { label: string; run: () => void };
}

/** A media item being dragged from the media panel onto the timeline. */
/** An export as it was asked for: the file and the picture it writes, kept apart from the project open now. */
export interface ExportStarted {
  /** The project it exports, which may no longer be the one open. */
  projectPath: string | null;
  path: string;
  /** The file's name with its extension. */
  name: string;
  folder: string;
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

export interface AssetDrag {
  assetId: string;
  x: number;
  y: number;
}

export type PanelTab = "media" | "audio" | "text" | "captions" | "transcript" | "transitions" | "filters" | "plugins" | "tools";

interface EditorState {
  snap: Snapshot | null;
  previewUrl: string;
  selection: string[];
  /** Clip whose incoming cut (transition) is selected; exclusive with `selection`. */
  cut: string | null;
  /** Clips copied or cut in the open project, never the system's clipboard: their media belongs to the project. */
  clipboard: CopiedClip[] | null;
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
  /** Extra space under the toasts, e.g. for the transcript's Delete bar while it shows. */
  toastLift: number;
  /** Label of the AI run editing the project right now, or null. */
  aiRun: string | null;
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
  /** The library opened over the preview from its rail, while the AI panel takes the library's room. */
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
  /** How many AI conversations are on screen; one asks for the face and person models instead of a dialog. */
  aiChats: number;
  /** The download of the face and person models the user agreed to for an agent. */
  visionModelJob: string | null;
  /** The download of the scene model the user agreed to for an agent. */
  sceneModelJob: string | null;

  /** `opened`: the snapshot of a project just opened, created or booted; others must belong to the open session. */
  setSnap: (snap: Snapshot, keepSelection?: boolean, opened?: boolean) => void;
  /**
   * Queues an edit. A function is called with the latest confirmed project right before
   * sending, so edits fired before the previous snapshot arrives build on it instead of
   * overwriting it. A list is applied all or nothing, as one undo step. Resolves to null
   * when the edit failed or the builder had nothing to do.
   */
  edit: (input: EditInput, coalesce?: string) => Promise<Snapshot | null>;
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
    api
      .waveform(assetId, first * PEAKS_PER_BLOCK, (last + 1) * PEAKS_PER_BLOCK)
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

/**
 * Undo for a toast about the step that produced `snap`. It undoes only while that step is still
 * the newest one, so a later edit is never undone in its place, and the toast hides it once the
 * history moved on.
 */
export function undoAction(snap: Snapshot, steps = 1): NonNullable<Toast["action"]> {
  return { label: "Undo", valid: () => isNewest(snap), run: () => void undoStep(snap, steps) };
}

function isNewest({ revision, sessionEpoch }: Snapshot) {
  const now = useEditor.getState().snap;
  return !!now && now.revision === revision && now.sessionEpoch === sessionEpoch && now.canUndo;
}

/**
 * Undoes the step that produced `snap` if it is still the newest, and with `steps` the ones right before it too;
 * resolves whether it did.
 */
export function undoStep(snap: Snapshot, steps = 1): Promise<boolean> {
  if (aiLocked()) return Promise.resolve(false);
  // Checked again when its turn in the queue comes, after any edit made before it.
  return enqueue(async (epoch) => {
    if (!isNewest(snap)) return null;
    let done: Snapshot | null = null;
    for (let i = 0; i < steps; i++) {
      try {
        done = await api.undo(epoch);
      } catch (e) {
        if (!done) throw e;
        useEditor.getState().toast({ kind: "error", text: errorText(e) });
        break;
      }
    }
    return done;
  }).then((done) => !!done);
}

/** Restores a kept version as one undo step, after the edits queued before it; a toast offers Undo. */
export async function restoreVersion(version: ProjectVersion) {
  if (aiLocked()) return;
  const snap = await enqueue((epoch) => api.restoreVersion(version.index, epoch));
  if (snap) useEditor.getState().toast({ kind: "info", text: `Restored “${version.label}”`, action: undoAction(snap) });
}

/** Why editing is locked while an agent's run is open. */
export const AI_EDITING = "AI is editing. Stop it to edit yourself.";

/** Why a project a newer Nuzky saved, open to look at, takes no edits. */
export const READ_ONLY = "This project is open to look at only. Edit a copy to change it.";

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
    if (!toasts.some((t) => t.text === READ_ONLY)) toast({ kind: "info", text: READ_ONLY });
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

/**
 * Ends the agent's run so the user can edit: kept, Undo then removes the whole run; with `discard`,
 * its changes are taken back. False when it could not be stopped.
 */
export async function stopAiRun(discard = false) {
  // Kept until the run ends: one whose taking back could not be saved is still taken back when
  // it ends later, also by Stop and edit.
  discarding ||= discard;
  try {
    useEditor.getState().setSnap(await api.stopRun(currentEpoch(), discard));
    return true;
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: errorText(e) });
    return false;
  }
}

/**
 * Whether the user took back the run that just ended, asked once per run. Its end then offers no
 * Undo: the run is no longer in the history, so Undo would take back the change before it.
 */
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
  if (["captions", "transcript", "reframe", "follow", "faces", "reels", "cover-pick", "cover-mask", "zooms"].includes(kind)) return true;
  if (["audio", "voice", "dereverb", "level", "beats"].includes(kind)) return !project.assets.some((a) => a.id === key);
  if (kind === "proxy" || kind === "matte" || kind === "eyes") return !project.assets.some((a) => a.path === key);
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

export const useEditor = create<EditorState>((set, get) => ({
  snap: null,
  previewUrl: "",
  selection: [],
  cut: null,
  clipboard: null,
  playing: false,
  timeUs: 0,
  seeks: 0,
  generation: 0,
  zoom: 60,
  jobs: {},
  toasts: [],
  toastLift: 0,
  aiRun: null,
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
  aiChats: 0,
  visionModelJob: null,
  sceneModelJob: null,

  setSnap: (snap, keepSelection = true, opened = false) => {
    const previous = get().snap;
    if (previous?.sessionEpoch === snap.sessionEpoch && snap.revision < previous.revision) return;
    // A late reply from the project open before must not switch the editor back to it.
    if (previous && previous.sessionEpoch !== snap.sessionEpoch && !opened) return;
    const ids = new Set(allClips(snap.project).map((c) => c.id));
    const fixed = lockedClips(snap.project);
    const kept = keepSelection ? get().selection.filter((id) => ids.has(id)) : [];
    const { cut, snap: prev } = get();
    // Opening loads a durable project. Only a new revision waits for a saved event.
    const switched = !prev || snap.sessionEpoch !== prev.sessionEpoch;
    const changed = !switched && snap.revision > prev.revision;
    // An asset id that now names another file, e.g. media an agent replaced, gets new previews.
    const rebound = switched ? [] : prev.project.assets.filter((a) => snap.project.assets.some((b) => b.id === a.id && b.path !== a.path)).map((a) => a.id);
    const without = <T,>(cache: Record<string, T>) => Object.fromEntries(Object.entries(cache).filter(([id]) => !rebound.includes(id)));
    const dropped = (id: string) => switched || rebound.includes(id);
    revokePreviews(
      Object.entries(get().thumbs).flatMap(([id, url]) => (dropped(id) ? [url] : [])),
      Object.entries(get().filmstrips).flatMap(([id, strip]) => (dropped(id) ? [strip] : [])),
    );
    const stops = (job: JobEvent) => switched && stopsFor(job, snap.project);
    for (const job of Object.values(get().jobs)) if (stops(job) && job.status === "running") stopping.add(job.id);
    set({
      snap,
      selection: (snap.select.length > 0 ? snap.select : kept).filter((id) => !fixed.has(id)),
      cut: snap.select.length === 0 && keepSelection && cut && mainCuts(snap.project).some((c) => c.clipId === cut) ? cut : null,
      saveState: switched ? "saved" : changed ? "saving" : get().saveState,
      timeUs: Math.min(get().timeUs, projectDuration(snap.project)),
      aiRun: snap.openRunLabel,
      // A copied project can reuse asset ids for other files, so media previews start over.
      // An agent's jobs end with their project, whose last events never arrive; its other work stops with it.
      // Copied text and borders are in the pixels of the canvas they came from.
      ...(!switched && canvasUnit(snap.project.canvas) !== canvasUnit(prev.project.canvas) ? { clipboard: null } : {}),
      ...(switched ? { clipboard: null, thumbs: {}, filmstrips: {}, waveforms: {}, jobs: Object.fromEntries(Object.entries(get().jobs).filter(([, j]) => j.kind !== "agent" && !stops(j))) } : {}),
      ...(rebound.length > 0 ? { thumbs: without(get().thumbs), filmstrips: without(get().filmstrips), waveforms: without(get().waveforms) } : {}),
    });
    if (switched) waveformUse.clear();
    for (const id of rebound) get().reloadWaveform(id);
    if (switched && snap.agentBridgeError) {
      get().toast({ kind: "info", text: "AI agents can't connect to this project while it is open here. Your own editing works normally." });
    }
  },

  edit: (input, coalesce) => {
    if (aiLocked()) return Promise.resolve(null);
    // Keys are scoped to a gesture: one drag or one focus session is one undo step.
    const key = coalesce ? `${coalesce}#${gesture}` : null;
    return enqueue(async (epoch) => {
      const project = get().snap?.project;
      const cmd = typeof input === "function" ? (project ? input(project) : null) : input;
      if (!cmd || (Array.isArray(cmd) && cmd.length === 0)) return null;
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
    // Four at most. Routine news goes first, so errors and warnings stay until they are dismissed.
    while (kept.length >= 4) {
      const routine = kept.findIndex((o) => (o.kind === "info" || o.kind === "success") && !o.sticky);
      kept = kept.filter((_, i) => i !== Math.max(0, routine));
    }
    // The toast times itself out (Toasts.tsx), so hovering or focusing it can pause the clock.
    set({ toasts: [...kept, { ...t, id }] });
  },

  dismissToast: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),

  // Loads are per project: a reply that arrives after another project opened is dropped.
  loadThumb: (assetId) => {
    const epoch = get().snap?.sessionEpoch;
    const path = assetPath(assetId);
    const key = `thumb:${epoch}:${assetId}:${path}`;
    if (assetId in get().thumbs || pending.has(key)) return;
    pending.add(key);
    const keep = (url: string | null) => get().snap?.sessionEpoch === epoch && assetPath(assetId) === path && set({ thumbs: { ...get().thumbs, [assetId]: url } });
    api
      .thumbnail(assetId)
      .then((url) => keep(url && blobUrl(url)), () => keep(null))
      .finally(() => pending.delete(key));
  },

  loadFilmstrip: (assetId) => {
    const epoch = get().snap?.sessionEpoch;
    const path = assetPath(assetId);
    const key = `strip:${epoch}:${assetId}:${path}`;
    if (assetId in get().filmstrips || pending.has(key)) return;
    pending.add(key);
    const keep = (strip: Filmstrip | null) =>
      get().snap?.sessionEpoch === epoch && assetPath(assetId) === path && set({ filmstrips: { ...get().filmstrips, [assetId]: strip } });
    api
      .filmstrip(assetId)
      .then((strip) => keep(strip && { ...strip, url: blobUrl(strip.url) }), () => keep(null))
      .finally(() => pending.delete(key));
  },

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
  const gone = [prev.aiRun && !s.aiRun && AI_EDITING, prev.snap?.readOnly && !s.snap?.readOnly && READ_ONLY].filter(Boolean);
  if (gone.length && s.toasts.some((t) => gone.includes(t.text))) useEditor.setState({ toasts: s.toasts.filter((t) => !gone.includes(t.text)) });
});

/** The label of the run a plugin started from the Plugins tab. */
export const PLUGIN_RUN = "Plugin: ";

/** Most plugins finish in a few milliseconds; a lock shown for them would only flash. */
const PLUGIN_LOCK_DELAY_MS = 400;
let lockTimer = 0;
useEditor.subscribe((s, prev) => {
  if (!!s.aiRun === !!prev.aiRun) return;
  window.clearTimeout(lockTimer);
  if (s.aiRun?.startsWith(PLUGIN_RUN)) lockTimer = window.setTimeout(() => useEditor.setState({ lockShown: !!useEditor.getState().aiRun }), PLUGIN_LOCK_DELAY_MS);
  else useEditor.setState({ lockShown: !!s.aiRun });
});

/** The open canvas's `canvasUnit`. */
export const useCanvasUnit = () => useEditor((s) => (s.snap ? canvasUnit(s.snap.project.canvas) : 1));
/** While an agent's run is open the editing controls are locked. */
export const useAiLocked = () => useEditor((s) => s.aiRun !== null && s.lockShown);

/**
 * The playhead for readouts that follow it, such as keyframed values in the inspector: in 0.1 s steps while
 * playing, so they re-render ten times a second instead of every frame; exact when paused or scrubbing.
 * Edits read the exact `timeUs`.
 */
export const readoutTime = (s: { playing: boolean; timeUs: number }) => (s.playing ? Math.floor(s.timeUs / 100_000) * 100_000 : s.timeUs);

/**
 * Caches a value derived from a project. Snapshots are never changed in place, so a new value means a new
 * project object. Selectors run on every playback frame (the store holds the playhead), so what they derive
 * from the whole project must not be rebuilt each time.
 */
function perProject<T>(derive: (project: Project) => T): (project: Project) => T {
  const cache = new WeakMap<Project, T>();
  return (project) => {
    if (!cache.has(project)) cache.set(project, derive(project));
    return cache.get(project) as T;
  };
}

export const allClips: (project: Project) => Clip[] = perProject((project) => project.tracks.flatMap((t) => t.clips));

export const lockedClips: (project: Project) => Set<string> = perProject((project) => new Set(project.tracks.flatMap((t) => (t.locked ? t.clips.map((c) => c.id) : []))));

const lockedMain = (project: Project) => project.tracks.find((t) => t.id === MAIN_TRACK && t.locked);

/** The pictures a graphic's scene shows in its image nodes, in both of its layouts. */
export function sceneImages(scene: unknown): string[] {
  const found: string[] = [];
  const walk = (node: unknown) => {
    if (!node || typeof node !== "object") return;
    const n = node as { type?: unknown; assetId?: unknown; children?: unknown };
    if (n.type === "image" && typeof n.assetId === "string") found.push(n.assetId);
    if (Array.isArray(n.children)) n.children.forEach(walk);
  };
  const s = scene as { root?: unknown; portrait?: { root?: unknown } } | null;
  walk(s?.root);
  walk(s?.portrait?.root);
  return found;
}
/** The assets a clip shows: its media and the picture behind a person, or the pictures in a graphic. */
const clipAssets = (c: Clip): string[] =>
  c.content.type === "media" ? [c.content.assetId, ...(c.content.background?.type === "image" ? [c.content.background.assetId] : [])] : c.content.type === "graphic" ? sceneImages(c.content.scene) : [];
/** Assets the timeline shows, as a clip, as the picture behind a person or in a graphic. */
export const usedAssets: (project: Project) => Set<string> = perProject((project) => new Set(allClips(project).flatMap(clipAssets)));
/** Ids of the project's pictures. */
export const pictureAssets: (project: Project) => Set<string> = perProject((project) => new Set(project.assets.filter((a) => a.kind === "image").map((a) => a.id)));

/**
 * Where the video ends: at the last picture or text, or at the last sound when there is no
 * picture. Music running past the picture is cut, like the engine's `Project::duration_us`.
 */
export const projectDuration: (project: Project) => number = perProject((project) => {
  const end = (audio: boolean) =>
    project.tracks.filter((t) => (t.kind === "audio") === audio).reduce((m, t) => t.clips.reduce((n, c) => Math.max(n, c.startUs + c.durationUs), m), 0);
  return end(false) || end(true);
});

/**
 * Where sound added at the playhead starts: at the playhead, or at the start of the video while the playhead stands
 * at its end, as after adding clips with +, where none of the sound would be exported.
 */
export function soundStartUs(): number {
  const { snap, timeUs } = useEditor.getState();
  if (!snap) return timeUs;
  const pictureEnd = snap.project.tracks.filter((t) => t.kind !== "audio").reduce((m, t) => t.clips.reduce((n, c) => Math.max(n, c.startUs + c.durationUs), m), 0);
  return pictureEnd > 0 && timeUs >= lastFrame(pictureEnd, snap.project.canvas.fps) ? 0 : timeUs;
}

/**
 * Every start and end of a clip on any track, captions included, and the start of the video, in order. Music
 * running past the video's end has no edge there, as the playhead cannot go past it.
 */
export const clipEdges: (project: Project) => number[] = perProject((project) =>
  [...new Set([0, ...allClips(project).flatMap((c) => [c.startUs, c.startUs + c.durationUs])])]
    .filter((e) => e <= projectDuration(project))
    .sort((a, b) => a - b),
);

/** The edge of a clip before (`dir` -1) or after (1) `timeUs`, else null. */
export function edgeBeside(project: Project, timeUs: number, dir: 1 | -1): number | null {
  const edges = clipEdges(project);
  return (dir > 0 ? edges.find((e) => e > timeUs) : edges.findLast((e) => e < timeUs)) ?? null;
}

/** The end of the last clip of any kind, so the timeline also shows music past the video's end. */
export const contentEnd: (project: Project) => number = perProject((project) => allClips(project).reduce((m, c) => Math.max(m, c.startUs + c.durationUs), 0));

export function findClip(project: Project, id: string): { clip: Clip; track: Track } | null {
  for (const track of project.tracks) {
    const clip = track.clips.find((c) => c.id === id);
    if (clip) return { clip, track };
  }
  return null;
}

/** Display order: overlays and text above the main track, audio below. */
export function displayTracks(project: Project): Track[] {
  const visual = project.tracks.filter((t) => t.kind !== "audio").reverse();
  const audio = project.tracks.filter((t) => t.kind === "audio");
  return [...visual, ...audio];
}

export const MAIN_TRACK = "main";

/** The widest zoom, in pixels per second: a two-hour video still fits the timeline. */
export const MIN_ZOOM = 0.1;

export function isCaptionTrack(track: Track) {
  return track.kind === "text" && track.name === "Captions";
}

/** Captions made from the transcript, not a translation of them (`Track.translation`). */
export function isSpeechCaptionTrack(track: Track) {
  return isCaptionTrack(track) && !track.translation;
}

export function mainClips(project: Project): Clip[] {
  return project.tracks.find((t) => t.id === MAIN_TRACK)?.clips ?? [];
}

/** Cuts between main-track clips; each belongs to the clip after it. */
export const mainCuts: (project: Project) => { clipId: string; atUs: number; transition: Transition | null }[] = perProject((project) =>
  mainClips(project)
    .slice(1)
    .map((c) => ({ clipId: c.id, atUs: c.startUs, transition: c.transitionIn })),
);

export type Cut = ReturnType<typeof mainCuts>[number];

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

export const transitionName = (kind: TransitionKind) => TRANSITIONS.find((t) => t.kind === kind)?.label ?? kind;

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
export async function addTransition(clipId: string, kind: TransitionKind = "dissolve") {
  const snap = await useEditor.getState().edit((project) => {
    const cut = mainCuts(project).find((c) => c.clipId === clipId);
    return cut ? { type: "setTransition", clipId, transition: { kind, durationUs: cut.transition?.durationUs ?? DEFAULT_TRANSITION_US } } : null;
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

/** The kinds on the project's cuts, each once, in the order of the cuts. */
export function kindsInUse(project: Project): TransitionKind[] {
  return [...new Set(mainCuts(project).flatMap((c) => (c.transition ? [c.transition.kind] : [])))];
}

/** The cuts that "Apply to all cuts" would change: every cut without this kind at this length, capped as the engine caps it. */
function cutsToMatch(project: Project, clipId: string) {
  const clips = mainClips(project);
  const cuts = mainCuts(project);
  const t = cuts.find((c) => c.clipId === clipId)?.transition;
  if (!t) return { transition: null, cuts: [] };
  const frame = Math.ceil(US / project.canvas.fps);
  const differ = cuts.filter((c, i) => {
    // As SetTransition caps it, then the engine's timing pass again to the shorter clip, even below a frame.
    const shortest = Math.min(clips[i].durationUs, clips[i + 1].durationUs);
    const capped = Math.min(Math.max(frame, Math.min(t.durationUs, LIMITS.maxTransitionUs, shortest)), shortest);
    return c.transition?.kind !== t.kind || c.transition.durationUs !== capped;
  });
  return { transition: t, cuts: differ };
}

/** Why "Apply to all cuts" cannot change anything for the cut before `clipId`, or null. */
export function applyToAllBlocker(project: Project, clipId: string): string | null {
  if (mainCuts(project).length < 2) return "There is only one cut on the main track";
  const { transition, cuts } = cutsToMatch(project, clipId);
  if (!transition) return "Pick a transition for this cut first";
  return cuts.length ? null : `Every cut already has ${transitionName(transition.kind)}`;
}

/** Gives every cut on the main track the kind and length of the cut before `clipId`, as one step, and says so. */
export async function applyTransitionToAll(clipId: string) {
  const { edit, toast } = useEditor.getState();
  let said = "";
  const snap = await edit((project) => {
    const { transition, cuts } = cutsToMatch(project, clipId);
    if (!transition || cuts.length === 0) return null;
    const count = mainCuts(project).length;
    said = `${transitionName(transition.kind)} on ${count === 2 ? "both" : `all ${count}`} cuts`;
    return cuts.map((c) => ({ type: "setTransition", clipId: c.clipId, transition }) satisfies EditCmd);
  });
  if (snap) toast({ kind: "info", text: said, action: undoAction(snap) });
}

/** Transform the renderer uses at the playhead, keyframes included. */
export function transformAtPlayhead(clip: Clip, timeUs: number): Transform {
  return transformAt(clip, ownTransform(clip), clipOffset(clip, timeUs));
}

/** How many times larger than its font size the renderer draws a text at the playhead. */
export function textScale(clip: Clip, timeUs: number): number {
  return transformAtPlayhead(clip, timeUs).scale;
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

/**
 * Writes a transform the way CapCut does: a clip with keyframes gets a keyframe at the
 * playhead, a clip without keyframes changes its single transform. `patch` is merged into the
 * transform at the playhead as it is when the edit is sent, so quick edits never undo each other.
 */
type TransformPatch = Partial<Transform> | ((current: Transform) => Partial<Transform>);

/** The edit that changes the transform at `timeUs`: the clip's own, or once it has keyframes, the keyframe there. */
export function transformEdit(clip: Clip, project: Project, timeUs: number, patch: TransformPatch): EditCmd {
  const offset = clipOffset(clip, timeUs);
  const current = transformAt(clip, ownTransform(clip), offset);
  const transform = { ...current, ...(typeof patch === "function" ? patch(current) : patch) };
  if (clip.keyframes.length === 0) return { type: "updateClip", clipId: clip.id, transform };
  return { type: "setKeyframes", clipId: clip.id, keyframes: upsertKeyframe(clip, offset, transform, keyframeTolerance(project.canvas.fps)) };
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

/** The playhead is inside the clip with at least one frame left on each side. */
export function canSplitClip(clip: Clip, timeUs: number, fps: number) {
  const min = US / fps;
  return timeUs > clip.startUs + min && timeUs < clip.startUs + clip.durationUs - min;
}

/**
 * Selected clips under the playhead, or the main-track clip under it when no selected clip is.
 * A selected clip that the playhead only touches at its edge keeps the action on itself, so it
 * does nothing rather than cutting the main track instead.
 */
export function splitTargets(project: Project, selection: string[], timeUs: number): Clip[] {
  const touched = allClips(project).filter((c) => selection.includes(c.id) && timeUs >= c.startUs && timeUs <= c.startUs + c.durationUs);
  const under = (c: Clip) => canSplitClip(c, timeUs, project.canvas.fps);
  return (touched.length > 0 ? touched : lockedMain(project) ? [] : mainClips(project)).filter(under);
}

/** Why `S`, `Q` and `W` have no clip to act on, as what to do next; null when they have one. */
export function splitBlocker(project: Project, selection: string[], timeUs: number): string | null {
  if (splitTargets(project, selection, timeUs).length > 0) return null;
  const main = lockedMain(project);
  const touched = allClips(project).some((c) => selection.includes(c.id) && timeUs >= c.startUs && timeUs <= c.startUs + c.durationUs);
  if (main && !touched && main.clips.some((c) => canSplitClip(c, timeUs, project.canvas.fps))) return `unlock the ${main.name || "Video"} track`;
  const candidates = [...allClips(project).filter((c) => selection.includes(c.id)), ...mainClips(project)];
  const atEdge = candidates.some((c) => timeUs >= c.startUs && timeUs <= c.startUs + c.durationUs);
  return atEdge ? "move the playhead at least a frame away from the clip's edge" : "move the playhead over a clip";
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
  await edit((project) =>
    ids.flatMap((id): EditCmd[] => {
      const found = findClip(project, id);
      return found && canSplitClip(found.clip, at, project.canvas.fps) ? [{ type: "splitClip", clipId: id, atUs: at }] : [];
    }),
  );
}

/** A video clip at speed 0: the frame at its source in, held for the whole clip, silent. */
export const isFreeze = (clip: Clip) => clip.content.type === "media" && clip.content.speed === 0;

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
  // One batch: one undo step, and the snapshot selects every copy. Main-track copies go first, as each pushes what
  // follows it on the other tracks along, which must not take a copy made before it.
  await edit((project) => {
    const onMain = (id: string) => mainClips(project).some((c) => c.id === id);
    return [...selection.filter(onMain), ...selection.filter((id) => !onMain(id))].map((id): EditCmd => ({ type: "duplicateClip", clipId: id }));
  });
}

export const onVideoTrack = (project: Project, id: string) => findClip(project, id)?.track.kind === "video";

/** Copies the selected clips of video tracks onto a new track right above their own, at the same time, as one undo step. */
export async function duplicateAsLayer() {
  const { selection, edit } = useEditor.getState();
  await edit((project) => {
    const clipIds = selection.filter((id) => onVideoTrack(project, id));
    return clipIds.length ? { type: "duplicateAsLayer", clipIds } : null;
  });
}

/** The clips in `ids` as copied, with their tracks, earliest first. */
function copiesOf(project: Project, ids: string[]): CopiedClip[] {
  return project.tracks
    .flatMap((t) => t.clips.filter((c) => ids.includes(c.id)).map((clip) => ({ clip, trackId: t.id, trackKind: t.kind, keepInPlace: t.keepInPlace })))
    .sort((a, b) => a.clip.startUs - b.clip.startUs);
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
    useEditor.setState({ clipboard: clips });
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
    if (clips.length > 0) useEditor.setState({ clipboard: clips });
    return clips.length > 0 ? { type: "deleteClips", clipIds: clips.map((c) => c.clip.id) } : null;
  });
  if (!snap) return;
  useEditor.getState().select(useEditor.getState().selection.filter((id) => !selection.includes(id)));
  sayCopied(clips.length, "cut", undoAction(snap));
}

export const nothingCopied = () => `Nothing to paste. Copy clips${keysOf("copy")[0] ? ` with ${keysOf("copy")[0]}` : ""} first.`;

/** Pastes the copied clips at the playhead as one undo step; the pasted clips are selected. */
export async function pasteClips() {
  const { timeUs, edit, toast } = useEditor.getState();
  await edit(() => {
    const clips = useEditor.getState().clipboard;
    if (!clips) toast({ kind: "info", text: nothingCopied() });
    return clips && { type: "pasteClips", clips, atUs: Math.round(timeUs) };
  });
}

/** Which clips share a look: those on a kind of track, but a shape, an adjustment layer or a graphic only with its own kind, as the engine pastes. */
const lookOf = (trackKind: Track["kind"], content: Clip["content"]) => (content.type === "shape" || content.type === "adjustment" || content.type === "graphic" ? content.type : trackKind);

/** Each selected clip with the copied clip it takes its attributes from: the earliest copied clip of its kind. */
export function attributeTargets(project: Project, selection: string[], clipboard: CopiedClip[] | null): { source: CopiedClip; clipIds: string[] }[] {
  const groups = new Map<string, { source: CopiedClip; clipIds: string[] }>();
  for (const id of selection) {
    const found = findClip(project, id);
    const kind = found && lookOf(found.track.kind, found.clip.content);
    const source = clipboard?.find((c) => lookOf(c.trackKind, c.clip.content) === kind);
    if (!kind || !source) continue;
    groups.set(kind, { source, clipIds: [...(groups.get(kind)?.clipIds ?? []), id] });
  }
  return [...groups.values()];
}

/** Why the copied attributes cannot go on the selection, or null when they can. */
export function pasteAttributesBlocker(project: Project, selection: string[], clipboard: CopiedClip[] | null): string | null {
  if (!clipboard) return nothingCopied();
  if (attributeTargets(project, selection, clipboard).length > 0) return null;
  const names = { text: "a text clip", video: "a video or image clip", audio: "an audio clip", shape: "a shape", adjustment: "an adjustment layer", graphic: "a graphic" };
  return `Select ${[...new Set(clipboard.map((c) => names[lookOf(c.trackKind, c.clip.content)]))].join(" or ")} to paste the copied attributes onto.`;
}

/** Gives the selected clips the attributes of the copied clip of their kind, as one undo step; a toast offers Undo. */
export async function pasteAttributes() {
  const { selection, edit, toast } = useEditor.getState();
  let pasted = 0;
  const done = await edit((project) => {
    const { clipboard } = useEditor.getState();
    const blocker = pasteAttributesBlocker(project, selection, clipboard);
    if (blocker) toast({ kind: "info", text: blocker });
    const groups = blocker ? [] : attributeTargets(project, selection, clipboard);
    pasted = groups.reduce((n, g) => n + g.clipIds.length, 0);
    return groups.map(({ source, clipIds }): EditCmd => ({ type: "pasteAttributes", source, clipIds }));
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
    ? "Tracks linked: trimming and deleting on the main track moves captions, overlays and sound with the picture again"
    : "Tracks unlinked: trimming and deleting on the main track leaves captions, overlays and sound where they are, so they can end up over other picture";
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
    const trims: EditCmd[] = [];
    const ranges: TimeRange[] = [];
    for (const id of ids) {
      const found = findClip(project, id);
      if (!found || !canSplitClip(found.clip, t, project.canvas.fps)) continue;
      const { clip, track } = found;
      const end = clip.startUs + clip.durationUs;
      const c = clip.content;
      if (track.id === MAIN_TRACK) {
        ranges.push(side === "left" ? { startUs: clip.startUs, endUs: t } : { startUs: t, endUs: end });
        if (side === "left") cutAt = Math.min(cutAt ?? clip.startUs, clip.startUs);
      } else if (side === "right") {
        trims.push({ type: "trimClip", clipId: id, startUs: clip.startUs, durationUs: t - clip.startUs, sourceInUs: null });
      } else {
        const sourceInUs = c.type === "media" ? c.sourceInUs + Math.round((t - clip.startUs) * c.speed) : null;
        trims.push({ type: "trimClip", clipId: id, startUs: t, durationUs: end - t, sourceInUs });
      }
    }
    // Trims first, at today's positions; the ripple then moves everything after the cut.
    const keepTrackIds = project.unlinked ? project.tracks.filter((tr) => tr.id !== MAIN_TRACK).map((tr) => tr.id) : null;
    return ranges.length > 0 ? [...trims, { type: "rippleDeleteRanges", ranges, keepTrackIds }] : trims;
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

/** Why a clip's sound cannot be detached, or null when it can. */
export function detachBlocker(project: Project, clip: Clip): string | null {
  const c = clip.content;
  if (c.type !== "media") return "Text clips have no sound";
  const asset = project.assets.find((a) => a.id === c.assetId);
  if (!asset || asset.kind !== "video" || findClip(project, clip.id)?.track.kind === "audio") return "Only video clips have sound to detach";
  if (isFreeze(clip)) return "A freeze frame has no sound";
  if (!asset.hasAudio) return "This video has no sound";
  if (c.volume <= 0) return "Sound is already detached or muted";
  return null;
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
  return editClips(useEditor.getState().selection, (clip, track): EditCmd[] | null => {
    if (track.kind === "audio" || clip.content.type === "adjustment") return null;
    const { transform } = clip.content;
    // Past 180° the clip's own angle goes the short way round; keyframes move by the same amount so their sweep stays.
    const turn = transform.rotation + 90 > 180 ? -270 : 90;
    const cmds: EditCmd[] = [{ type: "updateClip", clipId: clip.id, transform: { ...transform, rotation: transform.rotation + turn } }];
    if (clip.keyframes.length > 0)
      cmds.push({ type: "setKeyframes", clipId: clip.id, keyframes: clip.keyframes.map((k) => ({ ...k, transform: { ...k.transform, rotation: k.transform.rotation + turn } })) });
    return cmds;
  });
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

/** Sound fades move in steps of 0.1 s, in the inspector and on the timeline alike. */
export const FADE_STEP_US = US / 10;

/** The longest sound fade at each end of a clip: half its length, at most 10 s, on a whole step. */
export const maxFadeUs = (durationUs: number) => Math.min(10 * US, Math.floor(durationUs / 2 / FADE_STEP_US) * FADE_STEP_US);

export type VoiceChange = { cleanVoice?: boolean; dereverb?: number; normalize?: boolean; leveler?: number };

/** Changes Voice settings of the media clips in `ids`, as one undo step. */
export function setVoice(ids: string[], change: VoiceChange, coalesce?: string) {
  return editClips(ids, (c) => (c.content.type === "media" ? { type: "updateClip", clipId: c.id, ...change } : null), coalesce);
}

/** Sets what shows behind the person on video and image clips, as one undo step. */
export function setBackground(ids: string[], background: Background, coalesce?: string) {
  return editClips(ids, (c) => (c.content.type === "media" ? { type: "updateClip", clipId: c.id, background } : null), coalesce);
}

/** Turns eye contact on or off for these video clips (`crates/engine/src/eyes.rs`). */
export function setEyeContact(ids: string[], eyeContact: boolean) {
  return editClips(ids, (c, _track, project) => {
    if (c.content.type !== "media") return null;
    const assetId = c.content.assetId;
    return project.assets.some((a) => a.id === assetId && a.kind === "video") ? { type: "updateClip", clipId: c.id, eyeContact } : null;
  });
}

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

/** A change to a style, or one worked out from the style as it is when the edit goes out. */
export type StylePatch = Partial<TextStyle> | ((style: TextStyle, scale: number) => Partial<TextStyle>);

/** A function patch also gets the text's `textScale`. */
export function patched(style: TextStyle, patch: StylePatch, scale = 1): TextStyle {
  return { ...style, ...(typeof patch === "function" ? patch(style, scale) : patch) };
}

/**
 * `preset` over `style`: a preset brings a whole look, but one without its own font or case keeps the text's,
 * so a font or capitals picked separately survive it. The text keeps where it wraps. `unit` is the canvas's `canvasUnit`.
 */
export function presetOver(preset: TextStyle, style: TextStyle, unit: number): TextStyle {
  return { ...scaleStyle(preset, unit), fontFamily: preset.fontFamily ?? style.fontFamily, letterCase: preset.letterCase ?? style.letterCase, maxWidth: style.maxWidth };
}

/** The captions track `trackId`, or the captions of the speech. */
const captionTrack = (project: Project, trackId?: string) => (trackId ? project.tracks.find((t) => t.id === trackId) : project.tracks.find(isSpeechCaptionTrack));

/**
 * The edits that give every caption of the track the look, made for 1080p, its style as `presetOver` puts it and its
 * animations; with `only`, the captions it keeps alone.
 */
export function captionLookCmds(project: Project, look: CaptionLook, trackId?: string, only?: (clip: Clip) => boolean): EditCmd[] | null {
  return (
    captionTrack(project, trackId)?.clips.flatMap((c): EditCmd[] => {
      if (c.content.type !== "text" || (only && !only(c))) return [];
      return [
        { type: "updateClip", clipId: c.id, style: presetOver(look.style, c.content.style, canvasUnit(project.canvas)) },
        { type: "setAnimation", clipId: c.id, slot: "in", animation: look.animIn },
        { type: "setAnimation", clipId: c.id, slot: "out", animation: look.animOut },
      ];
    }) ?? null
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
let previewId = 0;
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

/**
 * Changes part of every caption's style, keeping the rest of each, as one undo step. A patch worked out from
 * the style is worked out for each caption, so one shadow setting leaves the rest of each caption's shadow.
 */
export function restyleCaptions(patch: StylePatch, coalesce?: string, trackId?: string) {
  return useEditor.getState().edit((project): EditCmd | EditCmd[] | null => {
    const track = captionTrack(project, trackId);
    if (!track) return null;
    if (typeof patch !== "function") return { type: "restyleTrack", trackId: track.id, style: patch };
    const timeUs = useEditor.getState().timeUs;
    return track.clips.flatMap((c): EditCmd[] => (c.content.type === "text" ? [{ type: "updateClip", clipId: c.id, style: patched(c.content.style, patch, textScale(c, timeUs)) }] : []));
  }, coalesce);
}

/** Moves, scales, turns or fades every caption the same way, as one undo step; captions with keyframes keep theirs. */
export function placeCaptions(transform: Partial<Omit<Transform, "crop" | "mask">>, coalesce?: string, trackId?: string) {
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

/** "8 s left" or "3 min left" from how far a job got since it started; null until that says something. */
export function exportEta(progress: number, startedAtMs: number | undefined, nowMs = Date.now()) {
  if (!startedAtMs || progress < 0.03 || progress >= 1) return null;
  const left = ((nowMs - startedAtMs) / 1000 / progress) * (1 - progress);
  return left < 60 ? `${Math.max(1, Math.ceil(left))} s left` : `${Math.ceil(left / 60)} min left`;
}

/** Export, also Ctrl+E: while an export runs its popover opens, where it can be followed or cancelled; else the dialog. */
export function openExport() {
  const { snap, jobs } = useEditor.getState();
  if (runningExports(jobs).length) useEditor.setState({ exportPopover: true });
  else if (snap && projectDuration(snap.project) > 0) useEditor.setState({ exportOpen: true });
}
