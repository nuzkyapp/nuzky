/** What reels from a long video are asked for, judged and shown by. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import { mainClips, projectDuration } from "./project";
import { US } from "./time";
import type { MadeReel, Project, ReelCandidate, TranscriptWord } from "./types";

/** From this length on the Transcript tab offers Reels from a long video. */
export const LONG_VIDEO_US = 180 * US;
/** The longest reel propose_reels suggests; a longer one gets a warning but can still be made. */
export const REEL_LIMIT_US = 60 * US;
/** How much of a reel Hear the ending plays. */
export const ENDING_US = 3 * US;

/** What Find reels asks the AI panel's agent; the guide it reads tells it how. */
export const FIND_REELS =
  "Find the moments in this video that work as reels on their own and propose them for me to pick. Transcribe it first if it has no transcript. Don't change the video itself.";

export const candidateOf = (project: Project | undefined, id: string | null) => project?.reelCandidates?.find((c) => c.id === id);

/** Long enough to look for reels in, or already holding some. */
export const offersReels = (project: Project) => projectDuration(project) >= LONG_VIDEO_US || (project.reelCandidates?.length ?? 0) > 0;

/** A cut made since the reel was found moved its words, so making it would cut others. */
export const moved = (c: ReelCandidate, words: TranscriptWord[] | null) =>
  !!words && c.status !== "made" && !(words[c.from]?.startUs === c.startUs && words[c.to]?.endUs === c.endUs);

/** Why the reel `id` cannot go from word `from` to word `to`, or null: reels that can still be made never share words. */
export function runsInto(project: Project | undefined, id: string, from: number, to: number): string | null {
  const open = (project?.reelCandidates ?? []).filter((c) => c.id !== id && (c.status === "proposed" || c.status === "picked"));
  const other = open.find((c) => c.from <= to && from <= c.to);
  return other ? `The reel would run into “${other.title}”.` : null;
}

/** Width over height of the picture the reel starts on, which Center crop cuts to 9:16; 0 when there is none. */
export function pictureAspect(project: Project | undefined, id: string | null): number {
  const c = candidateOf(project, id);
  const clip = c && project && mainClips(project).find((k) => k.startUs <= c.startUs && c.startUs < k.startUs + k.durationUs);
  const asset = clip?.content.type === "media" ? project?.assets.find((a) => clip.content.type === "media" && a.id === clip.content.assetId) : undefined;
  return asset && asset.width > 0 && asset.height > 0 ? asset.width / asset.height : 0;
}

/**
 * What Center crop keeps of a picture `picture` wide for its height, fitted into a canvas `canvas` wide for its height as a
 * clip is: its middle 9:16, in shares of the canvas; null when that is all of it.
 */
export function keptByCrop(canvas: number, picture: number) {
  const [pw, ph] = picture >= canvas ? [1, canvas / picture] : [picture / canvas, 1];
  const width = Math.min(pw, (ph * 9) / 16 / canvas);
  const height = Math.min(ph, (pw * canvas * 16) / 9);
  if (width > pw - 0.001 && height > ph - 0.001) return null;
  return { left: (1 - width) / 2, top: (1 - height) / 2, width, height };
}

/** The steps left out of the reels and why, each once: "Zooms: the sound of the clips is still being prepared". */
export const leftOut = (reels: Pick<MadeReel, "skipped">[]) => [...new Set(reels.flatMap((reel) => reel.skipped.map((step) => step.replace(/\.$/, ""))))];

/** Why no reels were made, in words that say what to do next, for what only making reels runs into; else null. */
export function whyNoReels(text: string): string | null {
  if (text.includes("SPEECH_CHANGED")) return "The video changed since these reels were found. Use Find again.";
  if (text.includes("STALE_REVISION")) return "The video was edited while its reels were being made, so none were made. Make them again.";
  if (text.includes("RUN_ACTIVE")) return "The AI started editing, so no reels were made. Try again when it's done.";
  return null;
}
