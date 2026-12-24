import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { aiLocked, currentEpoch, useEditor, whenIdle } from "./store";
import { NOTHING_COVERED, describes, moveOffFaces, type FaceCheck } from "./covered";
import { openTimelineOf } from "./timelineViews";
import type { JobEvent, Snapshot } from "./types";

interface FacesState {
  job: string | null;
  /** The timeline the last check looks at or looked at. */
  on: string | undefined;
  /** The revision that shows what the running check looks at: it stays with it while only other timelines are opened. */
  at: number | null;
  /** What the last check found, for the revision it looked at, and the one shown. */
  found: (FaceCheck & { at: number; unseen?: boolean }) | null;
  /** The step that moved them, offered for Undo while it is the newest. */
  moved: { snap: Snapshot; text: string } | null;
}

export const useFaces = create<FacesState>(() => ({ job: null, on: undefined, at: null, found: null, moved: null }));

// Another project opened: the face check of the one before stopped with it (`jobs::stop_project_work`).
useEditor.subscribe((s, prev) => {
  if (prev.snap && s.snap?.sessionEpoch !== prev.snap.sessionEpoch) useFaces.setState({ job: null });
});

export async function checkFaces() {
  if (aiLocked() || useFaces.getState().job) return;
  await whenIdle();
  const { snap } = useEditor.getState();
  useFaces.setState({ on: openTimelineOf(snap)?.id, at: snap?.revision ?? null, found: null, moved: null });
  try {
    const id = await api.startFaceCheck(currentEpoch());
    useFaces.setState({ job: id });
    const ended = useEditor.getState().jobs[id];
    if (ended && ended.status !== "running") onFacesJob(ended);
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
  }
}

export function onFacesJob(job: JobEvent) {
  if (job.id !== useFaces.getState().job || job.status === "running") return;
  useFaces.setState({ job: null });
  const { toast, snap } = useEditor.getState();
  if (job.status === "done" && job.output) {
    const out = JSON.parse(job.output) as FaceCheck;
    // Another project was opened meanwhile: the result names clips of a project no longer open.
    if (snap?.sessionEpoch !== out.sessionEpoch) return;
    if (out.covered.length === 0) toast({ kind: "success", text: NOTHING_COVERED });
    else {
      const { on, at } = useFaces.getState();
      const here = openTimelineOf(snap)?.id === on;
      useFaces.setState({ found: { ...out, revision: at ?? out.revision, at: 0, unseen: !here } });
      if (here) return show(0);
      const there = snap?.timelines.find((t) => t.id === on);
      if (there) toast({ kind: "info", text: `Something covers a face on “${there.name}”. Open it to see where.` });
    }
  }
  if (job.status === "failed") {
    const message = job.message ?? "";
    toast({
      kind: "error",
      text: message.includes("VISION_UNAVAILABLE") ? "Faces can't be found on this computer, so the check did not run." : `The face check failed: ${plainError(message)}`,
    });
  }
}

/** The user went to another timeline, from the snapshot `before` to `now`: nothing a check found has changed by that. */
export function facesStay(before: Snapshot, now: Snapshot) {
  const { job, at, found, on } = useFaces.getState();
  const same = (revision: number | null) => (revision === before.revision ? now.revision : revision);
  if (job) useFaces.setState({ at: same(at) });
  if (!found || found.sessionEpoch !== now.sessionEpoch) return;
  useFaces.setState({ found: { ...found, revision: same(found.revision) ?? found.revision } });
  if (found.unseen && openTimelineOf(now)?.id === on) setTimeout(() => show(0));
}

/** Selects the finding `at` and puts the playhead where it was seen over the face, the time the chip shows. */
export function show(at: number) {
  const found = useFaces.getState().found;
  const item = found?.covered[at];
  if (!found || !item) return;
  useFaces.setState({ found: { ...found, at, unseen: false } });
  const { select, seek } = useEditor.getState();
  select([item.clip_id]);
  seek(item.time_us);
}

/** Moves every finding that has a free place there, as one undo step. */
export async function moveAll() {
  const { found } = useFaces.getState();
  if (!found || !describes(found, useEditor.getState().snap)) return;
  const { cmds, text } = moveOffFaces(found.covered);
  const snap = await useEditor.getState().edit(cmds);
  if (!snap) return;
  useFaces.setState({ found: null, moved: { snap, text } });
}
