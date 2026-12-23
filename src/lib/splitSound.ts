import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { aiLocked, currentEpoch, splitSoundBlocker, useEditor, whenIdle, findClip } from "./store";
import type { JobEvent, Snapshot } from "./types";
import { sameTimeline } from "./timelineViews";

interface SplitSoundState {
  /** The running split and the clips it was started for. */
  job: string | null;
  clipIds: string[];
  /** The model is missing: what its download adds up to, asked before anything starts. */
  asking: { clipIds: string[]; sizeMb: number; epoch: string | undefined } | null;
  /** What the last split did, offered for Undo while it is the newest step. */
  done: { snap: Snapshot; text: string } | null;
}

export const useSplitSound = create<SplitSoundState>(() => ({ job: null, clipIds: [], asking: null, done: null }));

// Another project opened: a split of the one before stopped with it (`jobs::stop_project_work`).
useEditor.subscribe((s, prev) => {
  if (prev.snap && s.snap?.sessionEpoch !== prev.snap.sessionEpoch) useSplitSound.setState({ job: null, clipIds: [], asking: null, done: null });
  // The clips asked about are on the timeline left.
  else if (prev.snap && useSplitSound.getState().asking && !sameTimeline(s.snap, prev.snap)) useSplitSound.setState({ asking: null });
});

/** Why no clip can be split now, whatever is selected. */
export const SPLITTING = "Another sound is being split";

/** Between a click and the job's id, when a second click would start another. */
let starting = false;

const fail = (e: unknown) => useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });

/**
 * Splits the sound of these clips into the voice and the background, each a clip on an audio track, as one undo step
 * once it is done; editing goes on meanwhile. The first time it asks before downloading the model.
 */
export async function splitSound(clipIds: string[]) {
  if (aiLocked() || starting || useSplitSound.getState().job || useSplitSound.getState().asking) return;
  await whenIdle();
  const { snap } = useEditor.getState();
  if (!snap) return;
  const ids = clipIds.filter((id) => {
    const found = findClip(snap.project, id);
    return found && !splitSoundBlocker(snap.project, found.clip);
  });
  if (ids.length === 0) return;
  const epoch = snap.sessionEpoch;
  try {
    const models = await api.visionModels("separation");
    if (currentEpoch() !== epoch) return;
    if (models.unavailable) return fail(models.unavailable);
    if (!models.downloaded) return useSplitSound.setState({ asking: { clipIds: ids, sizeMb: models.sizeMb, epoch } });
    await start(ids, epoch);
  } catch (e) {
    fail(e);
  }
}

async function start(clipIds: string[], epoch: string | undefined) {
  if (starting) return;
  starting = true;
  useSplitSound.setState({ done: null });
  const id = await api.startSplitSound(clipIds, epoch).finally(() => (starting = false));
  if (currentEpoch() !== epoch) return;
  useSplitSound.setState({ job: id, clipIds });
  // A job that failed at once may have ended before its id came back.
  const ended = useEditor.getState().jobs[id];
  if (ended && ended.status !== "running") onSplitSoundJob(ended);
}

/** The answer to the question about the model; the job downloads it first. */
export function answerSplitSound(download: boolean) {
  const { asking } = useSplitSound.getState();
  useSplitSound.setState({ asking: null });
  if (download && asking && asking.epoch === currentEpoch() && !aiLocked()) start(asking.clipIds, asking.epoch).catch(fail);
}

/** Scrolls the timeline down to a clip under its edge, such as the background on its new track, and never sideways. */
export function showLane(clipId: string) {
  const timeline = document.querySelector<HTMLElement>("[data-timeline]");
  const clip = timeline?.querySelector(`[data-clip-id="${CSS.escape(clipId)}"]`);
  if (!timeline || !clip) return;
  const below = clip.getBoundingClientRect().bottom - timeline.getBoundingClientRect().top - timeline.clientHeight;
  if (below > 0) timeline.scrollTop += below + 4;
}

export function onSplitSoundJob(job: JobEvent) {
  const { job: id, clipIds } = useSplitSound.getState();
  if (job.id !== id || job.status === "running") return;
  useSplitSound.setState({ job: null, clipIds: [] });
  const { snap, toast } = useEditor.getState();
  if (job.status === "failed")
    toast({
      kind: "error",
      text: `The sound could not be split: ${plainError(job.message ?? "")}`,
      action: { label: "Try again", run: () => void splitSound(clipIds), valid: () => !useSplitSound.getState().job && !aiLocked() },
    });
  if (job.status !== "done" || !job.output || !snap) return;
  const out = JSON.parse(job.output) as { revision: number; sessionEpoch: string; clips: string[] };
  if (snap.sessionEpoch !== out.sessionEpoch) return;
  showLane(out.clips[1]);
  // The project-changed event of the edit came before the job's end; a later edit already moved past it.
  if (snap.revision === out.revision) useSplitSound.setState({ done: { snap, text: "Voice and background are on their own tracks" } });
  else toast({ kind: "success", text: "Voice and background are on their own tracks" });
}
