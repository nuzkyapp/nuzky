import type { WelcomeStep } from "../../lib/welcome";

/** The take is drawn in units: 1440 wide and 760 tall, whatever the window. */
export const TAKE_W = 1440;
export const TAKE_H = 760;
/** Where the six pieces of the take start and end; the five edges inside are the cuts. */
export const EDGES = [0, 220, 460, 720, 980, 1220, 1440];
export const PIECES = [0, 1, 2, 3, 4, 5];
export const CUTS = [0, 1, 2, 3, 4];

/** The cut each question stands in. */
export const CUT_OF: Partial<Record<WelcomeStep, number>> = { editor: 0, keys: 1, ai: 2, account: 3, improve: 4 };

type GapSize = { width: number; left: number };
/** `left`: the share of the room beside the question that the pieces before the cut keep. */
const ROOMY: Record<number, GapSize> = { 0: { width: 640, left: 0.15 }, 1: { width: 1140, left: 0.5 }, 2: { width: 680, left: 0.5 }, 3: { width: 520, left: 0.6957 }, 4: { width: 600, left: 0.9048 } };
const COMPACT: Record<number, GapSize> = { 0: { width: 640, left: 0.2708 }, 1: { width: 920, left: 0.5 }, 2: { width: 640, left: 0.6354 }, 3: { width: 680, left: 0.66 }, 4: { width: 584, left: 0.8091 } };

const SMALLEST_ROOMY = { w: 1240, h: 860 };
/** How much of the sky a wide window may cut off before the mountains repeat at the sides instead. */
const LEAST_HEIGHT = 700;

export type Layout = ReturnType<typeof layoutOf>;

/** Every measure of setup in a window of this size, in px; `z` is px per unit of the take. */
export function layoutOf(w: number, h: number) {
  const compact = w < SMALLEST_ROOMY.w || h < SMALLEST_ROOMY.h;
  const stage = h - (compact ? 116 : 140);
  const z = Math.max(stage / TAKE_H, Math.min(w / TAKE_W, stage / LEAST_HEIGHT));
  const stripX = (units: number) => (units / TAKE_W) * w;
  const firstCutOverPlayhead = stripX(EDGES[1]) - EDGES[1] * z;
  const x = Math.round(firstCutOverPlayhead);
  const edges = EDGES.map((e) => Math.round(e * z));
  const gap = (cut: number) => {
    const { width, left } = (compact ? COMPACT : ROOMY)[cut];
    const at = Math.round(Math.max(0, w - width) * left);
    return { left: at, right: at + Math.min(width, w), width: Math.min(width, w) };
  };
  /** How far each piece stands from its place in the whole take while `cut` is open. */
  const shifts = (cut: number | undefined) => {
    if (cut === undefined) return PIECES.map(() => 0);
    const { left, right } = gap(cut);
    const at = x + edges[cut + 1];
    return PIECES.map((piece) => (piece <= cut ? left : right) - at);
  };
  return {
    w,
    h,
    compact,
    stage,
    /** Room for what the small window leaves out: the AI's small timeline and the report. */
    roomy: stage >= 690,
    z,
    x,
    y: Math.round(stage - TAKE_H * z),
    edges,
    strip: stage + (compact ? 8 : 14),
    stripX,
    gap,
    shifts,
    /** The take is narrower than the window, so its mountains go on at the sides, mirrored. */
    wider: x > 0 || x + TAKE_W * z < w,
  };
}
