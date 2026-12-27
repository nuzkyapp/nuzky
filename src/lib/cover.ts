import { showInFolder } from "./folder";
import { useMemo } from "react";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import {
  coverDraft,
  firstFormat,
  frameAt,
  goodFrames,
  lastCoverFrame,
  newText,
  otherFormat,
  overlayPlace,
  thumbnailOf,
} from "./coverParts";
import { selectUntilTouched } from "./selectField";
import { useSetup } from "./setup";
import { aiLocked, currentEpoch, openExport, projectDuration, undoAction, useEditor, ifEnded } from "./store";
import type { CoverCandidate, CoverPick, JobEvent, Project, Thumbnail, ThumbnailFormat, ThumbnailOverlay, ThumbnailText, VisionModels } from "./types";
import { openTimelineOf, sameTimeline } from "./timelineViews";

export { COVER_FORMATS, COVER_PRESETS, COVERED_TOO_MUCH, MAX_OVERLAYS, NO_FACE, candidateReason, coverFormat, coverLook, duplicateText, frameAt, frameGone, lookOf, lookPatch, maxTextSize, newOutline, overlayPlace, presetText, thumbnailOf, type CoverLook } from "./coverParts";

interface CoverState {
  /** The cover editor shows this format in place of the video; null shows the video. */
  open: ThumbnailFormat | null;
  /** What is selected on the open cover: a text by its index, an image on it by `overlay:<index>`, or the frame. */
  selected: number | "frame" | `overlay:${number}` | null;
  /** The playhead and clip selection from before the cover editor opened, given back when it closes. */
  before: { timeUs: number; selection: string[] } | null;
  /** What Pick for me found last, for either format, in the session it was picked in. */
  picks: { epoch: string; on: string | undefined; candidates: CoverCandidate[] } | null;
  /** The jobs this editor started: picking frames, masking the person, the model download. */
  pickJob: string | null;
  maskJob: string | null;
  modelsJob: string | null;
  /** The cover export the Export dialog started; with the dialog closed its end is a toast. */
  exportJob: string | null;
  /** The format that export writes, so Retry after a failure writes the same cover. */
  exportFormat: ThumbnailFormat | null;
  /** Why the last pick or mask failed, until another one starts. */
  failed: string | null;
  /** The last failure was a cover model that could not be loaded: downloading them again repairs it. */
  damaged: boolean;
  /** The project and the cover's frame when Pick for me started; a frame chosen meanwhile is kept. */
  pickFrom: { epoch: string | undefined; on: string | undefined; format: ThumbnailFormat; timeUs: number | null } | null;
  /** Pick for me kept the frame chosen while it ran, for this format. */
  kept: ThumbnailFormat | null;
  /** Counts finished masks, so the canvas looks for the new mask in the cache. */
  masks: number;
  /** The share of each text of the cover on screen that the person covers; empty until the person is cut out. */
  hidden: number[];
  models: VisionModels | null;
  /** What to do once the cover models the user asked for are downloaded, e.g. let the AI make the cover. */
  afterModels: (() => void) | null;
}

export const useCover = create<CoverState>(() => ({
  open: null,
  selected: null,
  before: null,
  picks: null,
  pickJob: null,
  maskJob: null,
  modelsJob: null,
  exportJob: null,
  exportFormat: null,
  failed: null,
  damaged: false,
  pickFrom: null,
  kept: null,
  masks: 0,
  hidden: [],
  models: null,
  afterModels: null,
}));

export const selectedOverlay = (selected: CoverState["selected"]) => (typeof selected === "string" && selected.startsWith("overlay:") ? Number(selected.slice(8)) : null);

/** Asks again whether the cover models can run here and what is left to download. */
export async function loadModels() {
  try {
    const models = await api.visionModels();
    useCover.setState({ models });
    // Downloaded by covers, an agent or an earlier version: Get set up has nothing left to do there.
    if (models.downloaded) useSetup.getState().finishStep("vision");
  } catch {
    useCover.setState({ models: null });
  }
}

/**
 * Opens the cover editor on `format`, else on the 9:16 cover, or the YouTube one when only it exists. The
 * playhead goes to the cover's frame: in the cover editor the playhead is the frame.
 */
export function openCover(format?: ThumbnailFormat) {
  const { snap, playing, timeUs, selection } = useEditor.getState();
  if (!snap || projectDuration(snap.project) <= 0) return;
  const chosen = format ?? firstFormat(snap.project);
  if (playing) void api.pause();
  const before = useCover.getState().before ?? { timeUs, selection };
  useCover.setState({ open: chosen, selected: null, before });
  useEditor.getState().select([]);
  showFrame(chosen);
  void loadModels();
}

/** Shows another format in the cover editor; the playhead goes to its frame. */
export function switchFormat(format: ThumbnailFormat) {
  useCover.setState({ open: format, selected: null });
  showFrame(format);
}

/** Leaves the cover editor; the playhead and the clip selection come back as they were. */
export function closeCover() {
  const before = useCover.getState().before;
  useCover.setState({ open: null, selected: null, before: null });
  void api.coverClose();
  if (before) {
    useEditor.getState().seek(before.timeUs);
    useEditor.getState().select(before.selection);
  }
}

/** The playhead time the cover editor set itself, which is not the user choosing a frame. */
let synced: number | null = null;
/** The cover editor is moving the playhead itself: the seek tells the subscription before `synced` is set. */
let showing = false;

/** Moves the playhead to the frame of the cover of `format`, or before it has one, of the other format's cover. */
function showFrame(format: ThumbnailFormat) {
  const project = useEditor.getState().snap?.project;
  const cover = thumbnailOf(project, format) ?? thumbnailOf(project, otherFormat(format));
  if (!cover) return;
  showing = true;
  useEditor.getState().seek(cover.timeUs);
  showing = false;
  synced = useEditor.getState().timeUs;
}

/** Frame changes the playhead asked for that are not confirmed yet; their snapshots must not move it back. */
let choosing = 0;

// In the cover editor the playhead is the cover's frame. Moving it chooses the frame, one undo step per gesture;
// a frame changed by undo, a candidate or an agent moves the playhead.
useEditor.subscribe((s, prev) => {
  const format = useCover.getState().open;
  if (!format || !s.snap) return;
  // Another project or timeline opened: its editor starts on the video, and what was picked belongs to the one before.
  if (prev.snap && !sameTimeline(s.snap, prev.snap)) {
    useCover.setState({ open: null, selected: null, before: null });
    return;
  }
  const cover = thumbnailOf(s.snap.project, format);
  const before = thumbnailOf(prev.snap?.project, format);
  // A cover made from an image has no frame: the playhead moves freely and Use frame takes the one it shows.
  if (cover?.image) {
    if (s.timeUs !== prev.timeUs) synced = null;
    return;
  }
  if (cover && cover.timeUs !== before?.timeUs && choosing === 0) {
    if (Math.abs(cover.timeUs - s.timeUs) > 1) showFrame(format);
    return;
  }
  // A new snapshot can clamp the playhead to a shorter video; that is no frame the user chose either.
  if (showing || s.snap !== prev.snap || s.timeUs === prev.timeUs || s.timeUs === synced) return;
  synced = null;
  // Playback stopped as the editor opened: where it stopped is no frame the user chose.
  if (s.playing || prev.playing) {
    showFrame(format);
    return;
  }
  if (s.aiRun) {
    // The frame stays the agent's; the playhead goes back to it and the lock says why.
    aiLocked();
    showFrame(format);
    return;
  }
  choosing++;
  void chooseFrame(format, Math.min(s.timeUs, lastCoverFrame(s.snap.project)), "frame").finally(() => choosing--);
});

/**
 * Queues a change of the cover of `format`, built from the latest confirmed project like any edit, as one
 * undo step per gesture or focus session. `build` gets the cover as it is (undefined when there is none)
 * and returns the new one, or null to change nothing.
 */
export function editCover(format: ThumbnailFormat, build: (current: Thumbnail | undefined, project: Project) => Thumbnail | null, coalesce?: string) {
  return useEditor.getState().edit((project) => {
    const next = build(thumbnailOf(project, format), project);
    return next ? { type: "setThumbnail", thumbnail: next } : null;
  }, coalesce && `cover:${format}:${coalesce}`);
}

/** `coverDraft` for this computer: with the person cut out when the cover models are downloaded. */
export const draftCover = (format: ThumbnailFormat, project: Project, timeUs: number) => coverDraft(format, project, timeUs, !!useCover.getState().models?.downloaded);

/** Sets the cover's frame, also instead of the image it was made from, making the cover when there is none, as one undo step. */
export function chooseFrame(format: ThumbnailFormat, timeUs: number, coalesce?: string) {
  return editCover(
    format,
    (current, project) => {
      const t = frameAt(project, timeUs);
      if (!current) return draftCover(format, project, t);
      return current.timeUs === t && !current.image ? null : { ...current, image: null, timeUs: t };
    },
    coalesce,
  );
}

/**
 * Adds "YOUR HOOK" in the Outlined look, in front, and selects it, ready to type over, as one undo step; without a
 * cover yet, it makes the one the editor shows. Outlined in front reads over any picture; where the person stands
 * decides how much of a text behind them would show.
 */
export async function addText(format: ThumbnailFormat) {
  const timeUs = useEditor.getState().timeUs;
  const snap = await editCover(format, (current, project) => {
    const cover = current ?? draftCover(format, project, Math.min(timeUs, lastCoverFrame(project)));
    return { ...cover, texts: [...cover.texts, newText(cover, project)] };
  });
  const count = thumbnailOf(snap?.project, format)?.texts.length ?? 0;
  if (!snap || count === 0) return snap;
  useCover.setState({ selected: count - 1 });
  // The inspector shows the new text's field only now.
  window.setTimeout(() => {
    const field = document.querySelector<HTMLTextAreaElement>("[data-cover-text]");
    if (field) selectUntilTouched(field);
  }, 0);
  return snap;
}

/** Puts an image of the project on the cover in its corner and selects it, as one undo step; without a cover yet, it makes the one the editor shows. */
export async function addOverlay(format: ThumbnailFormat, assetId: string) {
  const timeUs = useEditor.getState().timeUs;
  const snap = await editCover(format, (current, project) => {
    const asset = project.assets.find((a) => a.id === assetId);
    if (!asset) return null;
    const cover = current ?? draftCover(format, project, frameAt(project, timeUs));
    return { ...cover, overlays: [...(cover.overlays ?? []), { assetId, transform: overlayPlace(format, asset) }] };
  });
  const count = thumbnailOf(snap?.project, format)?.overlays?.length ?? 0;
  if (!snap || count === 0) return snap;
  useCover.setState({ selected: `overlay:${count - 1}` });
  // The inspector shows the new image's controls only now.
  window.setTimeout(() => document.querySelector<HTMLInputElement>("[data-testid=cover-image-inspector] input[type=range]")?.focus(), 0);
  return snap;
}

/** Changes one image on the cover, built from its latest confirmed state; an image of the cover not made yet makes it. */
export function editOverlay(format: ThumbnailFormat, index: number, change: (overlay: ThumbnailOverlay) => ThumbnailOverlay | null, coalesce?: string) {
  const timeUs = useEditor.getState().timeUs;
  return editCover(
    format,
    (current, project) => {
      const cover = current ?? draftCover(format, project, frameAt(project, timeUs));
      const overlay = cover.overlays?.[index];
      const next = overlay && change(overlay);
      return next ? { ...cover, overlays: cover.overlays!.map((o, i) => (i === index ? next : o)) } : null;
    },
    coalesce && `overlay:${index}:${coalesce}`,
  );
}

/** Selects a text or an image on the cover; one on the cover not made yet makes it first, so the inspector can edit it. */
export async function selectPart(format: ThumbnailFormat, part: number | `overlay:${number}`) {
  if (!thumbnailOf(useEditor.getState().snap?.project, format)) await chooseFrame(format, useEditor.getState().timeUs);
  useCover.setState({ selected: part });
}

/** Takes an image off the cover, with Undo in a toast; it stays in the project. */
export async function deleteOverlay(format: ThumbnailFormat, index: number) {
  const snap = await editCover(format, (c) => (c?.overlays?.[index] ? { ...c, overlays: c.overlays.filter((_, i) => i !== index) } : null));
  if (!snap) return;
  useCover.setState({ selected: null });
  useEditor.getState().toast({ kind: "info", text: "Image removed from the cover", action: undoAction(snap) });
}

/** Export in the cover editor: a cover not made yet is made as the editor shows it, as one undo step, then the dialog opens on it. */
export async function exportCover() {
  const { open } = useCover.getState();
  const { snap, timeUs } = useEditor.getState();
  if (open && snap && !thumbnailOf(snap.project, open)) await chooseFrame(open, timeUs);
  openExport();
}

/** Changes one text of the cover, built from its latest confirmed state; a text of the cover not made yet makes it. */
export function editText(format: ThumbnailFormat, index: number, change: (text: ThumbnailText) => ThumbnailText | null, coalesce?: string) {
  const timeUs = useEditor.getState().timeUs;
  return editCover(
    format,
    (current, project) => {
      const cover = current ?? draftCover(format, project, frameAt(project, timeUs));
      const text = cover.texts[index];
      const next = text && change(text);
      return next ? { ...cover, texts: cover.texts.map((t, i) => (i === index ? next : t)) } : null;
    },
    coalesce && `text:${index}:${coalesce}`,
  );
}

/** Removes a text of the cover, with Undo in a toast. */
export async function deleteText(format: ThumbnailFormat, index: number) {
  const snap = await editCover(format, (c) => (c && c.texts[index] ? { ...c, texts: c.texts.filter((_, i) => i !== index) } : null));
  if (!snap) return;
  useCover.setState({ selected: null });
  useEditor.getState().toast({ kind: "info", text: "Text removed from the cover", action: undoAction(snap) });
}

/** Starts Pick for me for `format`. The models download on first use inside the same job. */
export async function pick(format: ThumbnailFormat) {
  if (useEditor.getState().aiRun) return;
  const timeUs = thumbnailOf(useEditor.getState().snap?.project, format)?.timeUs ?? null;
  useCover.setState({ failed: null, kept: null, pickFrom: { epoch: currentEpoch(), on: openTimelineOf(useEditor.getState().snap)?.id, format, timeUs } });
  try {
    useCover.setState({ pickJob: await api.startCoverPick(format, currentEpoch()) });
  } catch (e) {
    useCover.setState({ failed: plainError(errorText(e)) });
  }
}

/** The image the open cover is made from instead of a frame. */
export const coverImage = (project: Project | undefined) => {
  const format = useCover.getState().open;
  return (format && thumbnailOf(project, format)?.image) || null;
};

/** Starts finding the person in the frame or image of the cover, once per picture, when the cover cuts them out. */
export async function mask(timeUs: number) {
  const { maskJob } = useCover.getState();
  if (maskJob && useEditor.getState().jobs[maskJob]?.status === "running") return;
  useCover.setState({ failed: null });
  try {
    const image = coverImage(useEditor.getState().snap?.project);
    useCover.setState({ maskJob: await api.startCoverMask(timeUs, image, currentEpoch()) });
  } catch (e) {
    useCover.setState({ failed: plainError(errorText(e)) });
  }
}

/** A model download asked for whose job id has not arrived yet, so a second click does not ask again. */
let startingModels = false;

/**
 * Downloads the cover models without picking, e.g. for Behind person, then does `then` unless another project opened
 * meanwhile; after a damaged model, all of them are checked. A download already running is the one to wait for.
 */
export async function downloadModels(then?: () => void) {
  const { damaged: repair, modelsJob } = useCover.getState();
  if (then) {
    const epoch = currentEpoch();
    useCover.setState({ afterModels: () => currentEpoch() === epoch && then() });
  }
  if (startingModels || (modelsJob && useEditor.getState().jobs[modelsJob]?.status === "running")) return;
  startingModels = true;
  useCover.setState({ failed: null, damaged: false });
  try {
    const id = await api.startVisionModels(repair);
    useCover.setState({ modelsJob: id });
    ifEnded(id, onCoverJob);
  } catch (e) {
    useCover.setState({ failed: plainError(errorText(e)), afterModels: null });
  } finally {
    startingModels = false;
  }
}

/** Why a cover job failed, in plain words; a model that does not load is damaged and is downloaded again. */
function failure(message: string | null): Partial<CoverState> {
  const text = message ?? "";
  if (/Loading .+\.onnx/.test(text)) return { failed: "A cover model is damaged. Download the cover models again.", damaged: true };
  return { failed: plainError(text), damaged: false };
}

/** How the cover jobs end: Pick for me sets the best frame, a mask redraws the cover, a download checks the models again. */
export function onCoverJob(job: JobEvent) {
  const s = useCover.getState();
  if (job.status === "running") return;
  if (job.id === s.exportJob && !useEditor.getState().exportOpen) {
    const { toast } = useEditor.getState();
    if (job.status === "done") toast({ kind: "success", text: "Cover exported", action: job.output ? { label: "Show in folder", run: () => void showInFolder(job.output!) } : undefined });
    if (job.status === "failed") toast({ kind: "error", text: `Cover export failed: ${plainError(job.message ?? "")}`, action: { label: "Details", run: () => useEditor.setState({ exportOpen: true }) } });
    if (job.status !== "failed") useCover.setState({ exportJob: null });
  }
  // Any download, also one an agent asked the user for, changes what is left.
  if (job.kind === "vision-models" || job.id === s.pickJob || job.id === s.maskJob) void loadModels();
  if (job.id === s.modelsJob) {
    useCover.setState({ modelsJob: null, afterModels: null, ...(job.status === "failed" ? failure(job.message) : { failed: null }) });
    const then = s.afterModels;
    if (job.status === "done" && then) void loadModels().then(then);
  }
  if (job.id === s.maskJob) useCover.setState({ maskJob: null, masks: s.masks + 1, ...(job.status === "failed" ? failure(job.message) : {}) });
  if (job.id !== s.pickJob) return;
  useCover.setState({ pickJob: null, masks: s.masks + 1 });
  if (job.status === "failed") return useCover.setState(failure(job.message));
  if (job.status !== "done" || !job.output) return;
  const found = JSON.parse(job.output) as CoverPick;
  const epoch = currentEpoch();
  // Picked in a project that is no longer open: its frames belong there.
  if (!epoch || s.pickFrom?.epoch !== epoch) return;
  const { on } = s.pickFrom;
  useCover.setState({ picks: { epoch, on, candidates: found.candidates } });
  const best = found.candidates[0];
  const { snap, toast } = useEditor.getState();
  // Another timeline is open by now: the frames are not of its video, and wait on theirs.
  if (openTimelineOf(snap)?.id !== on) {
    const there = snap?.timelines.find((t) => t.id === on);
    if (there && best) toast({ kind: "info", text: `Frames for the cover of “${there.name}” are ready. Open it to choose one.` });
    return;
  }
  const now = thumbnailOf(useEditor.getState().snap?.project, found.format)?.timeUs ?? null;
  const from = s.pickFrom?.format === found.format ? s.pickFrom.timeUs : now;
  if (!best) return;
  if (now !== from) return useCover.setState({ kept: found.format });
  void chooseFrame(found.format, best.timeUs);
  if (useCover.getState().open === found.format) useEditor.getState().seek(best.timeUs);
}

/**
 * The frames Pick for me found in the open project, best first, for either format: a frame good for one is a
 * frame to consider for the other. Frames far worse than the best (a blink beside open eyes) are left out.
 */
export function useCandidates(): CoverCandidate[] {
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const on = useEditor((s) => openTimelineOf(s.snap)?.id);
  const picks = useCover((s) => (s.picks && s.picks.epoch === epoch && s.picks.on === on ? s.picks.candidates : NONE));
  return useMemo(() => goodFrames(picks), [picks]);
}
const NONE: CoverCandidate[] = [];

/** Closes the Export dialog, whose Cover side exports the cover too. */
export function closeExport() {
  const { jobs, exportJobId, exportStarted } = useEditor.getState();
  const cover = useCover.getState().exportJob;
  // A finished job is shown once; a running one, also one whose first report has not arrived, goes on in the top bar.
  const ended = [exportJobId, cover].filter((id): id is string => !!id && !!jobs[id] && jobs[id].status !== "running");
  if (exportJobId && ended.includes(exportJobId)) useEditor.setState({ exportJobId: null });
  if (cover && ended.includes(cover)) useCover.setState({ exportJob: null });
  const kept = Object.fromEntries(Object.entries(exportStarted).filter(([id]) => !ended.includes(id)));
  useEditor.setState({ exportOpen: false, exportStarted: kept });
}
