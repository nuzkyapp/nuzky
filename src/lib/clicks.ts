import { create } from "zustand";
import { api } from "./api";
import { aiLocked, enqueue, findClip, undoAction, useEditor } from "./store";
import type { Snapshot, ZoomedOnClicks } from "./types";

/** How many clicks each video of the open project kept, by asset id: only screen recordings made in Nuzky have any. */
export const useClicks = create<{ byAsset: Record<string, number> }>(() => ({ byAsset: {} }));

let asked = "";
// Asked for again whenever the project's media changes.
useEditor.subscribe((s, prev) => {
  if (!s.snap || s.snap.project.assets === prev.snap?.project.assets) return;
  const key = `${s.snap.sessionEpoch}:${s.snap.project.assets.map((a) => `${a.id}=${a.path}`).join("|")}`;
  if (key === asked) return;
  asked = key;
  void api.recordedClicks().then(
    (list) => asked === key && useClicks.setState({ byAsset: Object.fromEntries(list.map((r) => [r.assetId, r.clicks])) }),
    () => undefined,
  );
});

const clicks = (n: number) => `${n} click${n === 1 ? "" : "s"}`;

async function zoom(clipIds: string[], fresh: boolean) {
  if (aiLocked()) return;
  const out: { done?: ZoomedOnClicks } = {};
  await enqueue(async (epoch) => (out.done = await api.zoomOnClicks(clipIds, fresh, epoch)).snapshot);
  const done = out.done;
  const { toast } = useEditor.getState();
  if (!done) return;
  if (done.snapshot) toast({ kind: "info", text: `Zoomed in on ${clicks(done.clicks)}`, action: undoAction(done.snapshot) });
  else if (!fresh) toast({ kind: "info", text: done.zooms > 0 ? "It already zooms in on its clicks" : "No clicks in this clip to zoom on" });
}

/** Zooms clips of a screen recording just placed on the timeline in on their clicks, as an undo step of its own. */
export function zoomPlaced(snap: Snapshot | null) {
  const { byAsset } = useClicks.getState();
  const placed = (snap?.select ?? []).filter((id) => {
    const clip = snap && findClip(snap.project, id)?.clip;
    return clip?.content.type === "media" && (byAsset[clip.content.assetId] ?? 0) > 0 && clip.keyframes.length === 0;
  });
  if (placed.length > 0) void zoom(placed, true);
}

/** Zooms the clip in on its clicks again, replacing its keyframes. */
export function zoomOnClicks(clipId: string) {
  return zoom([clipId], false);
}
