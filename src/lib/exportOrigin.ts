import { openTimelineOf } from "./timelineViews";
import type { Snapshot } from "./types";

/** The project and the timeline that were open when an export was asked for. */
export interface ExportOrigin {
  path: string | undefined;
  project: string;
  timelineId: string | undefined;
  timeline: string;
}

export const exportOrigin = (snap: Snapshot | null): ExportOrigin => ({
  path: snap?.path,
  project: snap?.project.name ?? "",
  timelineId: openTimelineOf(snap)?.id,
  timeline: openTimelineOf(snap)?.name ?? "",
});

/**
 * Why an export of `origin` cannot be tried again with `snap` open, null when it can: Retry and Replace write over the
 * file agreed to for that export, where nothing else may go. `anyTimeline`: the export names its timelines itself.
 */
export function openedElse(origin: ExportOrigin, snap: Snapshot | null, anyTimeline = false): string | null {
  if (origin.path !== snap?.path) return `This was an export of “${origin.project}”. Open that project to export it again.`;
  if (!anyTimeline && origin.timelineId !== openTimelineOf(snap)?.id) return `This was an export of the timeline “${origin.timeline}”. Open it to export it again.`;
  return null;
}
