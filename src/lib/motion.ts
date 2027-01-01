import { clipOffset, motionOf, ownTransform, transformAt } from "./keyframes";
import { US } from "./time";
import type { Canvas, Clip, EditCmd, MotionKind, TimeRange, TranscriptView } from "./types";
import { endsSentence } from "./writing";

// The slow camera moves of a picture, for the desktop's Motion section and the phone's.

export const MOTIONS: { kind: MotionKind; label: string; title: string }[] = [
  { kind: "pushIn", label: "Push in", title: "Slowly zoom in" },
  { kind: "pullOut", label: "Pull out", title: "Start zoomed in and slowly zoom out to the clip's framing" },
  { kind: "kenBurns", label: "Ken Burns", title: "Slowly zoom in while drifting right" },
];
export const MOTION_STRENGTHS = [0.06, 0.1, 0.15];
export const DEFAULT_MOTION_STRENGTH = 0.1;

/** A pause this long ends a sentence, as in the engine's emphasis analysis. */
const SENTENCE_GAP_US = 600_000;

/** Why the rest of a sentence has no place to start, or null: the playhead has to be over the clip. */
export function sentenceBlocker(clip: Clip, timeUs: number, fps: number): string | null {
  return timeUs < clip.startUs || timeUs > clip.startUs + clip.durationUs - US / fps ? "Move the playhead over this clip first." : null;
}

/** From the playhead to the end of the sentence said there, inside the clip; or why not. */
export function sentenceRange(clip: Clip, timeUs: number, view: TranscriptView): TimeRange | string {
  const end = clip.startUs + clip.durationUs;
  const words = view.words.filter((w) => w.endUs > timeUs);
  if (words.length === 0 || words[0].startUs >= end)
    return view.untranscribed.length > 0 ? "Transcribe the timeline first, so the sentence end is known." : "No speech after the playhead in this clip.";
  const last = words.find((w, i) => endsSentence(w.text) || (i + 1 < words.length && words[i + 1].startUs - w.endUs >= SENTENCE_GAP_US));
  return { startUs: Math.round(timeUs), endUs: Math.min(end, (last ?? words[words.length - 1]).endUs) };
}

/** How many keyframes of the user's own a clip has, which a motion replaces. */
export const ownKeyframes = (clip: Clip, canvas: Canvas) => (motionOf(clip, canvas) ? 0 : clip.keyframes.length);

/**
 * The edits that write the motion over `range`, or the whole clip with null, or with `kind` null take it off.
 * Keyframes of the user's own are replaced, starting from the picture at `timeUs`.
 */
export function motionEdits(clip: Clip, canvas: Canvas, timeUs: number, kind: MotionKind | null, strength: number, range: TimeRange | null): EditCmd[] {
  const cmds: EditCmd[] = [];
  if (ownKeyframes(clip, canvas) > 0) cmds.push({ type: "updateClip", clipId: clip.id, transform: transformAt(clip, ownTransform(clip), clipOffset(clip, timeUs)) });
  if (clip.keyframes.length > 0) cmds.push({ type: "setKeyframes", clipId: clip.id, keyframes: [] });
  if (kind) cmds.push({ type: "applyMotion", clipId: clip.id, range, kind, strength });
  return cmds;
}

/** What a motion did to `own` keyframes of the user's own. */
export function replacedText(own: number, kind: MotionKind | null) {
  const n = `${own} keyframe${own === 1 ? "" : "s"}`;
  const label = MOTIONS.find((m) => m.kind === kind)?.label;
  return label ? `Replaced ${n} with ${label}` : `Removed ${n}`;
}

/** The part of the timeline the clip's motion runs over, and whether that is less than the whole clip. */
export function motionSpan(clip: Clip): { range: TimeRange; part: boolean } {
  const ks = clip.keyframes;
  return { range: { startUs: clip.startUs + ks[0].tUs, endUs: clip.startUs + ks[1].tUs }, part: ks[0].tUs > 0 || ks[1].tUs < clip.durationUs };
}
