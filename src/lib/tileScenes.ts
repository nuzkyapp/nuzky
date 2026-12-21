import type { AnimationKind, Clip, TileScene, TransitionKind } from "./types";

type Scene = Extract<TileScene, { type: "edits" }>;

/** A transition tile plays its transition with this much of each clip around it, so the change reads as one. */
const AROUND_US = 400_000;

/** The cut before `clipId` at `atUs` with the transition, drawn half way through it, where the engine centres it on the cut, and playing it. */
export const transitionScene = (clipId: string, atUs: number, kind: TransitionKind, durationUs: number): Scene => ({
  type: "edits",
  cmds: [{ type: "setTransition", clipId, transition: { kind, durationUs } }],
  atUs,
  fromUs: atUs - durationUs / 2 - AROUND_US,
  untilUs: atUs + durationUs / 2 + AROUND_US,
});

/**
 * How far through each animation its tile's still is drawn, so no two tiles look alike when still: Pop at its
 * overshoot, the others half way, Typewriter part-typed.
 */
const SHOWN: Partial<Record<AnimationKind, number>> = { pop: 0.6 };
/** A tile plays its animation with this much of the clip still around it, so the move reads as one. */
const HOLD_US = 600_000;

/** The clip with the animation, drawn half way through it and playing it, as the export shows it. */
export function animationScene(clip: Clip, slot: "in" | "out", kind: AnimationKind, durationUs: number): Scene {
  const end = clip.startUs + clip.durationUs;
  const through = SHOWN[kind] ?? 0.5;
  const atUs = Math.round(slot === "in" ? clip.startUs + durationUs * through : end - durationUs * (1 - through));
  const [fromUs, untilUs] = slot === "in" ? [clip.startUs, clip.startUs + durationUs + HOLD_US] : [end - durationUs - HOLD_US, end];
  return { type: "edits", cmds: [{ type: "setAnimation", clipId: clip.id, slot, animation: { kind, durationUs } }], atUs, fromUs, untilUs };
}
