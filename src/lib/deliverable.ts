import { closeCover, useCover } from "./cover";
import { LONG_VIDEO_US, offersReels } from "./reelRules";
import { closeReels, openReels, useReels } from "./reels";
import type { Project } from "./types";

export type Deliverable = "video" | "reels";

const NO_REELS = `Reels come from a recording of ${LONG_VIDEO_US / 60_000_000} minutes or more`;

export const reelsBlocker = (project: Project | undefined): string | null => (project && offersReels(project) ? null : NO_REELS);

export function chooseDeliverable(kind: Deliverable) {
  if (useCover.getState().open) closeCover();
  if (kind === "video" && useReels.getState().open) closeReels();
  if (kind === "reels" && !useReels.getState().open) openReels();
}
