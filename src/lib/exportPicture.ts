import { api } from "./api";
import { useEditor } from "./store";
import { openTimelineOf } from "./timelineViews";

let last: { of: string; image: Promise<string | null> } | null = null;

/** A frame of the open timeline as it is now, drawn once for each state of it. */
export function exportPicture(): Promise<string | null> {
  const { snap } = useEditor.getState();
  if (!snap) return Promise.resolve(null);
  const of = [snap.sessionEpoch, openTimelineOf(snap)?.id, snap.revision].join();
  if (last?.of !== of) last = { of, image: api.exportPicture(snap.sessionEpoch).catch(() => null) };
  return last.image;
}
