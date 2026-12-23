import { hitEdit } from "./effects";
import type { LOOPS } from "./presets";
import { projectDuration } from "./project";
import { US } from "./time";
import type { AnimationKind, Clip, Effect, LoopAnimation, LoopKind, Project, TileScene, TransitionKind } from "./types";

type Scene = Extract<TileScene, { type: "edits" }>;

/** A tile of a transition or a hit plays it with this much of the video on both sides, so the change reads as one. */
const AROUND_US = 400_000;

/** The cut before `clipId` at `atUs` with the transition, drawn half way through it, where the engine centres it on the cut, and playing it. */
export const transitionScene = (clipId: string, atUs: number, kind: TransitionKind, durationUs: number, look?: Effect): Scene => ({
  type: "edits",
  cmds: [{ type: "setTransition", clipId, transition: { kind, durationUs, look } }],
  atUs,
  fromUs: atUs - durationUs / 2 - AROUND_US,
  untilUs: atUs + durationUs / 2 + AROUND_US,
});

/**
 * How far through each animation its tile's still is drawn, so no two tiles look alike when still: Pop at its
 * overshoot, those that turn or uncover the clip while they still do, the others half way, Typewriter part-typed.
 */
const SHOWN: Partial<Record<AnimationKind, number>> = { pop: 0.6, blur: 0.25, rise: 0.2, wipe: 0.2, bounce: 0.25, swing: 0.3, spin: 0.35, flip: 0.15 };
/** The same for a loop, in rounds: at its farthest from rest. */
const LOOP_SHOWN: Record<LoopKind, number> = { pulse: 0.5, bounce: 0.5, float: 0.25, sway: 0.25, shake: 0.07, jelly: 0.25, blink: 0.55, spin: 0.08 };
/** A tile plays its animation with this much of the clip still around it, so the move reads as one. */
const HOLD_US = 600_000;
/** A loop's tile plays whole rounds up to this long, so it goes round without a jump. */
const LOOP_PLAYED_US = 4 * US;

/** The clip with the animation, drawn part way through it and playing it, as the export shows it. */
export function animationScene(clip: Clip, slot: "in" | "out", kind: AnimationKind, durationUs: number): Scene {
  const end = clip.startUs + clip.durationUs;
  const through = SHOWN[kind] ?? 0.5;
  // An exit is its entry backwards, Pop apart, which overshoots at the same point of both.
  const atUs = Math.round(slot === "in" ? clip.startUs + durationUs * through : end - durationUs * (kind === "pop" ? 1 - through : through));
  const [fromUs, untilUs] = slot === "in" ? [clip.startUs, clip.startUs + durationUs + HOLD_US] : [end - durationUs - HOLD_US, end];
  return { type: "edits", cmds: [{ type: "setAnimation", clipId: clip.id, slot, animation: { kind, durationUs } }], atUs, fromUs, untilUs };
}

/** The loop a preset gives the clip. Another kind starts at its own pace, as a round of Spin and one of Shake have nothing in common. */
export const loopOf = (clip: Clip, preset: (typeof LOOPS)[number]): LoopAnimation =>
  clip.animLoop?.kind === preset.kind ? clip.animLoop : { kind: preset.kind, durationUs: preset.durationUs };

/** The clip with the preset's loop, drawn at its farthest from rest and playing whole rounds, between the entry and the exit, so the tile shows the loop alone. */
export function loopScene(clip: Clip, preset: (typeof LOOPS)[number]): Scene {
  const loop = loopOf(clip, preset);
  const round = loop.durationUs;
  const entered = Math.min(clip.animIn?.durationUs ?? 0, clip.durationUs / 2);
  const leaves = clip.durationUs - Math.min(clip.animOut?.durationUs ?? 0, clip.durationUs / 2);
  const played = Math.floor(Math.min(LOOP_PLAYED_US, leaves - entered) / round) * round || Math.min(LOOP_PLAYED_US, leaves - entered);
  const farthest = round * LOOP_SHOWN[preset.kind];
  const first = farthest + Math.max(0, Math.ceil((entered - farthest) / round)) * round;
  const at = first < leaves ? first : (entered + leaves) / 2;
  return { type: "edits", cmds: [{ type: "setLoop", clipId: clip.id, loop }], atUs: clip.startUs + at, fromUs: clip.startUs + entered, untilUs: clip.startUs + entered + played };
}

/** The effect hitting at `timeUs`, drawn a fifth of the way in, where each one is still strong. */
export function hitScene(project: Project, effect: Effect, timeUs: number): Scene {
  const cmd = hitEdit(project, effect, timeUs);
  const [from, long] = [cmd.startUs, cmd.durationUs ?? 0];
  return { type: "edits", cmds: [cmd], atUs: from + long / 5, fromUs: Math.max(0, from - AROUND_US), untilUs: Math.min(projectDuration(project), from + long + AROUND_US) };
}
