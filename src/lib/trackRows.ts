import { MAIN_TRACK } from "./project";
import type { Project, Track } from "./types";

export const RULER_H = 37;
export const ROW_GAP = 6;
export const OVERLAY_LANE_H = 20;
/** The chapters under the ruler. */
export const BAND_H = 24;
/** The toolbar over the tracks. `compact`: in a short window. */
export const toolsHeight = (compact: boolean) => (compact ? 44 : 56);
const tabsHeight = (compact: boolean) => (compact ? 28 : 32);
/** What stays free under the last track: the scrollbar and a strip to drop on. */
const REST = 13;

export function rowHeight(track: Track, compact: boolean) {
  if (track.id === MAIN_TRACK) return compact ? 56 : 70;
  if (track.kind === "video") return compact ? 34 : 40;
  if (track.kind === "audio") return compact ? 40 : 58;
  return compact ? 28 : 36;
}

/** Without a picture over the video, an empty lane above the main track takes one. */
export const hasOverlayLane = (project: Project) => !project.tracks.some((t) => t.kind === "video" && t.id !== MAIN_TRACK);

/** The height at which the timeline shows every track of `project` whole. */
export function wholeTimelineHeight(project: Project, tabs: boolean, compact: boolean) {
  const rows = project.tracks.reduce((sum, t) => sum + rowHeight(t, compact) + ROW_GAP, 0);
  return (tabs ? tabsHeight(compact) : 0) + toolsHeight(compact) + RULER_H + (project.chapters?.length ? BAND_H : 0) + (hasOverlayLane(project) ? OVERLAY_LANE_H + ROW_GAP : 0) + rows + REST;
}
