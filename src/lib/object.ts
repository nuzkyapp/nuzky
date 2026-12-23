import { useEffect, useState } from "react";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { stopPickingScreen, useKey } from "./chromaKey";
import { stopPicking, useFollow } from "./follow";
import { usePreview } from "./preview";
import { useReframe } from "./reframe";
import { aiLocked, currentEpoch, editClips, findClip, useEditor, whenIdle } from "./store";
import { cutoutOf, reversed, strokePoints, withStroke, type Pt } from "./cutout";
import type { Clip, Cutout, CutoutMark, Following } from "./types";
import { sameTimeline } from "./timelineViews";

export { cutoutOf } from "./cutout";

/** What the brush selects in the frame at the playhead: the outline's alpha over the whole upright picture. */
export interface Selected {
  width: number;
  height: number;
  alpha: Uint8Array;
  sure: boolean;
}

interface Marking {
  clipId: string;
  /** The brush takes parts away instead of adding them. */
  taking: boolean;
  /** The mark of the frame at `atUs` of the timeline, null while it is read. */
  mark: CutoutMark | null;
  atUs: number;
  selected: Selected | null;
  /** The marks before each stroke made since the brush came to this frame, for Undo. */
  before: CutoutMark[];
  /** What the brush had marked in this frame when it came back to it; null when the clip's own mark, or none, was there. */
  kept: CutoutMark | null;
  /** Marks changed since the brush was opened, by their time in the file. */
  changed: Record<number, CutoutMark>;
  busy: boolean;
  problem: string | null;
}

interface ObjectState {
  marking: Marking | null;
  /** The clip whose brush opens once the model is downloaded. */
  wanted: string | null;
}

export const useObject = create<ObjectState>(() => ({ marking: null, wanted: null }));

useEditor.subscribe((s, prev) => {
  if (prev.snap && s.snap !== prev.snap && !sameTimeline(s.snap, prev.snap)) {
    stopMarking();
    useObject.setState({ wanted: null });
  }
});
// The preview shows one thing to pick at a time.
useFollow.subscribe((s) => void (s.picking && stopMarking()));
useKey.subscribe((s) => void (s.picking && stopMarking()));

const fail = (e: unknown) => useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
const change = (part: Partial<Marking>) => useObject.setState((s) => (s.marking ? { marking: { ...s.marking, ...part } } : s));

/** Counts the looks asked for, so only the last one's answer counts. */
let asked = 0;

/** Opens the brush over the clip at `atUs`, else at the playhead or the clip's start. A playing video pauses first. */
export function startMarking(clipId: string, atUs?: number) {
  if (aiLocked()) return;
  const open = () => {
    const { snap, timeUs, seek, select, selection } = useEditor.getState();
    const clip = snap && findClip(snap.project, clipId)?.clip;
    if (!clip) return;
    const inside = (t: number) => t >= clip.startUs && t < clip.startUs + clip.durationUs;
    const at = atUs !== undefined && inside(atUs) ? atUs : inside(timeUs) ? timeUs : clip.startUs;
    if (at !== timeUs) seek(at);
    if (selection.length !== 1 || selection[0] !== clipId) select([clipId]);
    stopPicking();
    stopPickingScreen();
    useFollow.setState({ done: null });
    useReframe.setState({ done: null });
    usePreview.setState({ compare: null });
    useObject.setState({ wanted: null, marking: { clipId, taking: false, mark: null, atUs: at, selected: null, before: [], kept: null, changed: {}, busy: true, problem: null } });
    void readFrame(at);
  };
  if (!useEditor.getState().playing) return open();
  const paused = useEditor.subscribe((s) => {
    if (s.playing) return;
    paused();
    open();
  });
  useEditor.getState().togglePlay();
}

export function stopMarking() {
  asked++;
  if (!useObject.getState().marking) return;
  useObject.setState({ marking: null });
  void api.stopLookingAtObjects();
}

/** Shows what is selected in the frame at `atUs` already: its mark, or what following the object gave it. */
export async function readFrame(atUs: number) {
  const { marking } = useObject.getState();
  if (!marking) return;
  change({ atUs, mark: null, selected: null, before: [], kept: null, busy: true, problem: null });
  await look(marking.clipId, atUs, null);
}

async function look(clipId: string, atUs: number, mark: CutoutMark | null) {
  const mine = ++asked;
  const epoch = currentEpoch();
  const current = () => mine === asked && epoch === currentEpoch() && useObject.getState().marking?.clipId === clipId;
  try {
    // Edits made just before, such as a trim, are part of what the frame shows.
    await whenIdle();
    let found = await api.lookAtObject(clipId, Math.round(atUs), mark, epoch);
    if (!current()) return;
    // The brush was in this frame before and the clip does not have that mark yet.
    const kept = mark ? undefined : useObject.getState().marking?.changed[found.look.mark.atUs];
    if (kept) found = await api.lookAtObject(clipId, Math.round(atUs), kept, epoch);
    if (!current()) return;
    const { width, height, sure } = found.look;
    change({ ...(kept && { kept }), mark: found.look.mark, selected: width > 0 ? { width, height, sure, alpha: found.alpha } : null, busy: false });
  } catch (e) {
    if (current()) change({ busy: false, problem: plainError(errorText(e)) });
  }
}

/** Adds what the brush went over, points of the clip's upright picture, to the selection or takes it away. */
export function paint(line: Pt[], other = false) {
  const { marking } = useObject.getState();
  if (!marking?.mark || aiLocked()) return;
  const points = strokePoints(line);
  if (points.length === 0) return change({ problem: "Paint inside the clip" });
  const taking = marking.taking !== other;
  if (taking && marking.mark.add.length === 0) return change({ problem: "Nothing is selected yet. Add the object first" });
  apply(withStroke(marking.mark, points, taking), [...marking.before, marking.mark]);
}

function apply(mark: CutoutMark, before: CutoutMark[]) {
  const { marking } = useObject.getState();
  if (!marking) return;
  const changed = { ...marking.changed, [mark.atUs]: mark };
  // Back at how the clip has the frame.
  if (before.length === 0 && !marking.kept) delete changed[mark.atUs];
  change({ mark, before, changed, busy: true, problem: null });
  void look(marking.clipId, marking.atUs, mark);
}

export function undoStroke() {
  const { marking } = useObject.getState();
  const last = marking?.before.at(-1);
  if (marking && last) apply(last, marking.before.slice(0, -1));
}

export const setTaking = (taking: boolean) => change({ taking });

/** Why Done does nothing yet, or null when it saves. */
export function whyNotDone(marking: Marking, clip: Clip | undefined): string | null {
  if (Object.keys(marking.changed).length === 0) return "Paint over the object first";
  const marks = clip ? merged(clip, marking.changed) : [];
  return marks.some((m) => m.add.length > 0) ? null : "Select the object in one frame at least";
}

function merged(clip: Clip, changed: Record<number, CutoutMark>): CutoutMark[] {
  const now = cutoutOf(clip);
  const kept = now ? now.marks.filter((m) => !(m.atUs in changed)) : [];
  return [...kept, ...Object.values(changed)].filter((m) => m.add.length + (m.remove?.length ?? 0) > 0).sort((a, b) => a.atUs - b.atUs);
}

/** Cuts the object out as it is marked, as one undo step, and starts following it. */
export async function finishMarking() {
  const { marking } = useObject.getState();
  const { snap } = useEditor.getState();
  const found = marking && snap ? findClip(snap.project, marking.clipId)?.clip : undefined;
  if (!marking || !found || marking.busy || whyNotDone(marking, found) || aiLocked()) return;
  const { clipId, changed } = marking;
  stopMarking();
  await setCutout(clipId, (now, clip) => ({ type: "object", marks: merged(clip, changed), ...(now?.remove && { remove: true }) }));
  document.querySelector<HTMLElement>("[data-mark-object]")?.focus();
  followAgain(clipId);
}

type Marked = Extract<Cutout, { type: "object" }>;

function setCutout(clipId: string, next: (now: Marked | null, clip: Clip) => Cutout | null) {
  return editClips([clipId], (clip) => {
    const cutout = clip.content.type === "media" ? next(cutoutOf(clip), clip) : null;
    return cutout && { type: "updateClip", clipId: clip.id, cutout };
  });
}

/** Keeps the object and takes the rest out, or the other way round. */
export const setRemoved = (clipId: string, remove: boolean) => setCutout(clipId, (now) => now && reversed(now, remove));

export function clearCutout(clipId: string) {
  if (aiLocked()) return;
  stopMarking();
  return setCutout(clipId, (now) => now && { type: "none" });
}

const fileOf = (clipId: string) => {
  const project = useEditor.getState().snap?.project;
  const content = project && findClip(project, clipId)?.clip.content;
  return content?.type === "media" ? project!.assets.find((a) => a.id === content.assetId)?.path : undefined;
};

/** Goes on following after Stop or a failure. */
export function followAgain(clipId: string) {
  const path = fileOf(clipId);
  if (path) api.followObjectAgain(path).catch(fail);
}

/** Downloads the model, after which the brush opens on `clipId` when it is still the one selected. */
export function getObjectModel(clipId: string | null) {
  useObject.setState({ wanted: clipId });
  api.startVisionModels(false, "object").catch(fail);
}

const MODEL_JOB = (j: { kind: string; label: string }) => j.kind === "object-model" || (j.kind === "vision-models" && j.label === "Object model");

/** Whether the model can run and is installed, and how far its download is. */
export function useObjectModel() {
  const [status, setStatus] = useState<{ sizeMb: number; downloaded: boolean; unavailable: string | null } | null>(null);
  const downloading = useEditor((s) => Object.values(s.jobs).find((j) => j.status === "running" && MODEL_JOB(j))?.progress ?? null);
  const busy = downloading !== null;
  const exported = useEditor((s) => Object.values(s.jobs).filter((j) => j.kind === "export" && j.status !== "running").length);
  useEffect(() => {
    if (busy) return;
    let current = true;
    api
      .visionModels("object")
      .then((s) => {
        if (!current) return;
        setStatus(s);
        const { wanted } = useObject.getState();
        if (!wanted) return;
        const { selection } = useEditor.getState();
        useObject.setState({ wanted: null });
        if (s.downloaded && selection.length === 1 && selection[0] === wanted) startMarking(wanted);
      })
      .catch(() => current && setStatus(null));
    return () => {
      current = false;
    };
  }, [busy, exported]);
  return status && { ...status, downloading };
}

/** How long the edit rests before it is asked again, so a trim does not ask at every step. */
const SETTLED_MS = 200;

/** How far following the object of this clip is and where it needs a look, asked again when the project changes and as it goes on. */
export function useFollowing(clipId: string, wanted: boolean): Following | null {
  const [found, setFound] = useState<Following | null>(null);
  const revision = useEditor((s) => s.snap!.revision);
  // Every tenth of the way, so parts it is not sure of show while it goes on.
  const steps = useEditor((s) => {
    let sum = 0;
    for (const j of Object.values(s.jobs)) if (j.kind === "object") sum += j.status === "running" ? Math.floor(j.progress * 10) : 100;
    return sum;
  });
  useEffect(() => {
    if (!wanted) return;
    let current = true;
    const epoch = currentEpoch();
    const ask = setTimeout(() => {
      api
        .following([clipId], epoch)
        .then((f) => current && currentEpoch() === epoch && setFound(f))
        .catch(() => current && setFound(null));
    }, SETTLED_MS);
    return () => {
      current = false;
      clearTimeout(ask);
    };
  }, [clipId, wanted, revision, steps]);
  return wanted ? found : null;
}
