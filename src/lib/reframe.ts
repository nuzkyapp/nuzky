import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { useFollow } from "./follow";
import { aiLocked, currentEpoch, useEditor, whenIdle } from "./store";
import type { JobEvent, Layout, Project, Snapshot } from "./types";

interface ReframeState {
  job: string | null;
  /** What the last reframe or layout did, offered for Undo while it is the newest step; `follow` after Fill. */
  done: { snap: Snapshot; text: string; follow?: boolean } | null;
}

export const useReframe = create<ReframeState>(() => ({ job: null, done: null }));

// Another project opened: a reframe of the one before stopped with it (`jobs::stop_project_work`).
useEditor.subscribe((s, prev) => {
  if (prev.snap && s.snap?.sessionEpoch !== prev.snap.sessionEpoch) useReframe.setState({ job: null });
});

/** The video and image clips among `ids` that a layout places: layer copies keep the framing they were given. */
export function picturedClips(project: Project, ids: string[]): string[] {
  return project.tracks
    .filter((t) => t.kind === "video")
    .flatMap((t) => t.clips)
    .filter((c) => c.content.type === "media" && !c.layer && ids.includes(c.id))
    .map((c) => c.id);
}

/**
 * Changes the canvas to `width`×`height` and places the selected video and image clips, or every one when none is
 * selected, to follow the face. The job applies it as one undo step; the preview then offers Undo.
 */
export async function reframe(width: number, height: number) {
  if (aiLocked() || useReframe.getState().job || useFollow.getState().job) return;
  // Edits made just before are part of what is reframed, not a change that would make it fail.
  await whenIdle();
  const { snap, selection, toast } = useEditor.getState();
  if (!snap) return;
  const ids = picturedClips(snap.project, selection);
  useReframe.setState({ done: null });
  useFollow.setState({ done: null, picking: null });
  try {
    const id = await api.startReframe(width, height, ids.length > 0 ? ids : null, currentEpoch());
    useReframe.setState({ job: id });
    // A job that failed at once may have ended before its id came back.
    const ended = useEditor.getState().jobs[id];
    if (ended && ended.status !== "running") onReframeJob(ended);
  } catch (e) {
    toast({ kind: "error", text: plainError(errorText(e)) });
  }
}

/**
 * Layout's Fade or Stack: changes the canvas to `width`×`height` and lays out the selected video and image clips, or
 * every one when none is selected, as one undo step; the preview then offers Undo. Fill is `reframe`.
 */
export async function layOut(width: number, height: number, layout: Layout) {
  if (aiLocked() || useReframe.getState().job || useFollow.getState().job) return;
  await whenIdle();
  const { snap, selection, edit, toast } = useEditor.getState();
  if (!snap) return;
  const ids = picturedClips(snap.project, selection);
  useReframe.setState({ done: null });
  useFollow.setState({ done: null, picking: null });
  const after = await edit({ type: "setLayout", width, height, clipIds: ids.length > 0 ? ids : null, layout });
  if (!after) return;
  if (after.revision === snap.revision) toast({ kind: "info", text: "Nothing to change: the clips already have this layout." });
  else useReframe.setState({ done: { snap: after, text: layout === "fade" ? "Layout: Fade" : "Layout: Stack" } });
}

export function onReframeJob(job: JobEvent) {
  if (job.id !== useReframe.getState().job || job.status === "running") return;
  useReframe.setState({ job: null });
  const { snap, toast } = useEditor.getState();
  if (job.status === "done" && job.output) {
    const out = JSON.parse(job.output) as { followed: number; centred: number; revision: number | null; sessionEpoch: string | null };
    if (out.revision === null) {
      toast({ kind: "info", text: "Nothing to change: the clips already follow the face." });
      return;
    }
    const clips = out.followed + out.centred;
    const text = `Reframed ${clips} clip${clips === 1 ? "" : "s"}` + (out.centred > 0 ? `, ${out.centred} had no face` : "");
    // The project-changed event of the edit came before the job's end; a later edit already moved past it.
    if (snap && snap.revision === out.revision && snap.sessionEpoch === out.sessionEpoch) useReframe.setState({ done: { snap, text, follow: true } });
  }
  if (job.status === "failed") {
    const message = job.message ?? "";
    toast({
      kind: "error",
      text: message.includes("VISION_UNAVAILABLE") ? "Faces can't be found on this computer, so the clips were not reframed." : `Reframe failed: ${plainError(message)}`,
    });
  }
}
