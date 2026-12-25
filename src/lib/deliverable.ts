import { closeCover, openCover, useCover } from "./cover";
import { LONG_VIDEO_US, offersReels } from "./reelRules";
import { closeReels, openReels, useReels } from "./reels";
import { projectDuration } from "./store";
import type { Project } from "./types";

export type Deliverable = "video" | "reels" | "cover";

export const useDeliverable = (): Deliverable => {
  const cover = useCover((s) => !!s.open);
  const reels = useReels((s) => s.open);
  return cover ? "cover" : reels ? "reels" : "video";
};

export const NO_COVER = "Add a clip to the timeline first";
export const NO_REELS = `Reels come from a recording of ${LONG_VIDEO_US / 60_000_000} minutes or more`;

/** Why `kind` cannot be chosen for `project`, or null. */
export function deliverableBlocker(kind: Deliverable, project: Project | undefined): string | null {
  if (kind === "cover") return project && projectDuration(project) > 0 ? null : NO_COVER;
  if (kind === "reels") return project && offersReels(project) ? null : NO_REELS;
  return null;
}

/**
 * Video, Reels or Cover: what the top bar delivers. The view left closes first, so the playhead and the selection it
 * keeps come back before the next one keeps them.
 */
export function chooseDeliverable(kind: Deliverable) {
  if (kind !== "cover" && useCover.getState().open) closeCover();
  if (kind !== "reels" && useReels.getState().open) closeReels();
  if (kind === "cover" && !useCover.getState().open) openCover();
  if (kind === "reels" && !useReels.getState().open) openReels();
}
