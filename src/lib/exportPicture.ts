import { api } from "./api";
import { useEditor } from "./store";
import { openTimelineOf } from "./timelineViews";

let last: { of: string; image: Promise<string | null> } | null = null;

/** A frame of the timeline as it is now, the open one when `timelineId` is left out, drawn once for each state of it. */
export function exportPicture(timelineId?: string): Promise<string | null> {
  const { snap } = useEditor.getState();
  const id = timelineId ?? openTimelineOf(snap)?.id;
  if (!snap || !id) return Promise.resolve(null);
  const of = [snap.sessionEpoch, id, snap.revision].join();
  if (last?.of !== of) last = { of, image: api.exportPicture(id, snap.sessionEpoch).catch(() => null) };
  return last.image;
}
