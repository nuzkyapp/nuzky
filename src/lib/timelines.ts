import { create } from "zustand";
import { api } from "./api";
import { canvasSize, formatLabel } from "./presets";
import { facesStay } from "./faces";
import { reframe } from "./reframe";
import { aiLocked, enqueue, notedOpening, openExport, undoAction, useEditor } from "./store";
import { leaveTimeline, openTimelineOf, viewOf } from "./timelineViews";
import type { Snapshot, TimelineInfo } from "./types";
import { useVoiceover } from "./voiceover";

/** The timeline whose name is being typed, by id. */
export const useTimelines = create<{ renaming: string | null }>(() => ({ renaming: null }));

const RECORDING = "Stop the voiceover first. It belongs to this timeline.";

/** Why another timeline cannot be opened or made now, besides the AI lock; null when it can. */
export function switchBlocked(phase = useVoiceover.getState().phase): string | null {
  return phase === "countdown" || phase === "recording" || phase === "stopping" ? RECORDING : null;
}

/** Whether timelines may change hands now; says why when not. */
function free() {
  const { snap, toast } = useEditor.getState();
  const why = switchBlocked();
  if (why) toast({ kind: "info", text: why });
  // Looking at another timeline is no edit, so a project open to look at allows it.
  return !why && (snap?.readOnly || !aiLocked());
}

/** Opens a timeline where the user left it, after the edits queued for the one open now. */
export function openTimeline(id: string): Promise<Snapshot | null> {
  if (openTimelineOf(useEditor.getState().snap)?.id === id || !free()) return Promise.resolve(null);
  return enqueue(async (epoch) => {
    const { snap } = useEditor.getState();
    if (!snap) return null;
    const there = await api.openTimeline(id, viewOf(snap.path, id)?.timeUs ?? 0, epoch);
    facesStay(snap, there);
    notedOpening(snap, there);
    return there;
  });
}

/** Opens the timeline beside the open one in the strip, going round at its ends. */
export function openNextTimeline(by: 1 | -1) {
  const timelines = useEditor.getState().snap?.timelines ?? [];
  if (timelines.length < 2) return;
  const at = timelines.findIndex((t) => t.open);
  void openTimeline(timelines[(at + by + timelines.length) % timelines.length].id);
}

/** A new empty timeline after the others, open, with its name ready to be typed over. */
export async function addTimeline() {
  if (!free()) return;
  const snap = await useEditor.getState().edit({ type: "addTimeline" });
  if (snap) useTimelines.setState({ renaming: openTimelineOf(snap)?.id ?? null });
}

/** A copy of a timeline right after it, open, in the format of `format` when given, as Ratio would change it. */
export async function duplicateTimeline(timeline: TimelineInfo, format?: { width: number; height: number }) {
  if (!free()) return;
  const size = format && canvasSize(format, Math.min(timeline.width, timeline.height));
  const snap = await useEditor.getState().edit({ type: "duplicateTimeline", timelineId: timeline.id, ...size });
  const copy = openTimelineOf(snap);
  if (!snap || !copy) return;
  const pictures = snap.project.tracks.some((t) => t.kind === "video" && t.clips.some((c) => c.content.type === "media"));
  if (size && pictures) {
    useEditor.getState().toast({
      kind: "info",
      text: `The copy is ${formatLabel(size.width, size.height)}. Reframe fills the frame and follows the face.`,
      action: { label: "Reframe", run: () => void reframe(size.width, size.height), valid: () => openTimelineOf(useEditor.getState().snap)?.id === copy.id },
    });
  }
}

export function renameTimeline(id: string, name: string) {
  return useEditor.getState().edit({ type: "renameTimeline", timelineId: id, name });
}

export function moveTimeline(id: string, index: number) {
  return useEditor.getState().edit({ type: "moveTimeline", timelineId: id, index });
}

/** Deletes a timeline at once; the toast's Undo brings it back with everything on it. */
export async function deleteTimeline(timeline: TimelineInfo) {
  if (!free()) return;
  const snap = await useEditor.getState().edit({ type: "deleteTimeline", timelineId: timeline.id });
  if (snap) useEditor.getState().toast({ kind: "info", text: `Deleted “${timeline.name}”. Its media stays in the project.`, action: undoAction(snap) });
}

/** Copies the selected clips after everything on another timeline, which stays closed. */
export async function copyToTimeline(timeline: TimelineInfo) {
  const { selection, edit, toast } = useEditor.getState();
  const n = selection.length;
  const snap = await edit({ type: "copyClipsToTimeline", clipIds: selection, timelineId: timeline.id });
  if (!snap) return;
  toast({ kind: "info", text: `${n === 1 ? "Clip" : `${n} clips`} copied to the end of “${timeline.name}”`, action: { label: "Open", run: () => void openTimeline(timeline.id) } });
}

/** Opens a timeline and its export. */
export async function exportTimeline(id: string) {
  await openTimeline(id);
  if (openTimelineOf(useEditor.getState().snap)?.id === id) openExport();
}

let resting = 0;
/** Where the user is on the open timeline is kept once it rests, so it is there again also after Nuzky was closed. */
useEditor.subscribe((s, prev) => {
  if (!s.snap || s.snap.timelines.length < 2 || s.playing || (s.timeUs === prev.timeUs && s.zoom === prev.zoom)) return;
  window.clearTimeout(resting);
  resting = window.setTimeout(() => {
    const { snap, timeUs, zoom } = useEditor.getState();
    if (snap && snap.timelines.length > 1) leaveTimeline(snap, { timeUs, zoom });
  }, 500);
});

// A project with several timelines opens where the user was on the one it was left on.
useEditor.subscribe((s, prev) => {
  if (!s.snap || s.snap.sessionEpoch === prev.snap?.sessionEpoch || s.snap.timelines.length < 2) return;
  const { path, sessionEpoch } = s.snap;
  const there = viewOf(path, openTimelineOf(s.snap)?.id ?? "");
  // What opens a project puts the playhead at its start right after.
  if (there)
    window.setTimeout(() => {
      const now = useEditor.getState();
      // A result of a search opens the project at its words.
      if (now.snap?.sessionEpoch !== sessionEpoch || now.timeUs !== 0) return;
      useEditor.getState().setZoom(there.zoom);
      useEditor.getState().seek(there.timeUs);
    });
});
