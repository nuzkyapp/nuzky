/** What the face check found and how to move it. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import type { EditCmd } from "./types";

/** A caption, title, sticker or graphic over a face, as `nuzky_vision::covered::Covered` reports it. */
export interface Covered {
  clip_id: string;
  kind: "caption" | "text" | "sticker" | "graphic";
  label: string;
  start_us: number;
  end_us: number;
  time_us: number;
  suggestion: { edits: EditCmd[] } | null;
}

/** The findings of one check, for the revision of the project it looked at. */
export type FaceCheck = { covered: Covered[]; revision: number; sessionEpoch: string };

export const COVERED_KIND: Record<Covered["kind"], string> = { caption: "Caption", text: "Text", sticker: "Sticker", graphic: "Graphic" };

export const NOTHING_COVERED = "No caption, text, sticker or graphic covers a face.";
export const CHECK_STALE = "The project changed since the check. Find text over faces again to move them.";
export const NO_FREE_PLACE = "No free place nearby keeps clear of the face";

/** Whether the findings still describe the project: any edit after the check may have moved what they name. */
export const describes = (found: FaceCheck | null, now: { revision: number; sessionEpoch: string } | null) =>
  !!found && !!now && now.revision === found.revision && now.sessionEpoch === found.sessionEpoch;

/** The edits that move every finding with a free place, and what they come to. */
export function moveOffFaces(covered: Covered[]): { cmds: EditCmd[]; text: string } {
  const movable = covered.filter((c) => c.suggestion);
  const counted = (["caption", "text", "sticker", "graphic"] as const).flatMap((kind) => {
    const n = movable.filter((c) => c.kind === kind).length;
    return n ? [`${n} ${kind}${n === 1 ? "" : "s"}`] : [];
  });
  const left = covered.length - movable.length;
  return {
    cmds: movable.flatMap((c) => c.suggestion!.edits),
    text: `Moved ${counted.join(" and ")} off the face` + (left > 0 ? `, ${left} had no free place` : ""),
  };
}
