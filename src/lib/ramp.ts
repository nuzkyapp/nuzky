import { LIMITS } from "./limits";
import { rampSpeed } from "./retime";
import type { SpeedPoint } from "./types";

// Changing the points of a speed ramp, for the desktop's curve and the phone's.

/** The closest two points may come, as a share of the clip. */
const GAP = 0.02;
const MAX_POINTS = 16;

const roundSpeed = (s: number) => Math.round(Math.min(LIMITS.maxSpeed, Math.max(LIMITS.minSpeed, s)) * 100) / 100;
const roundAt = (at: number) => Math.round(at * 1000) / 1000;

/** Where a speed stands on the curve's logarithmic scale, from 0 at the slowest to 1 at the fastest, and back. */
export const speedShare = (speed: number) => Math.log(speed / LIMITS.minSpeed) / Math.log(LIMITS.maxSpeed / LIMITS.minSpeed);
export const speedOfShare = (share: number) => LIMITS.minSpeed * (LIMITS.maxSpeed / LIMITS.minSpeed) ** share;

/** Point `i` moved to `at` and `speed`; the first and last stay at the clip's edges, the others between their neighbours. */
export function movePoint(points: SpeedPoint[], i: number, at: number, speed: number): SpeedPoint[] {
  const last = points.length - 1;
  const lo = i === 0 ? 0 : points[i - 1].at + GAP;
  const hi = i === last ? 1 : points[i + 1].at - GAP;
  const placed = i === 0 ? 0 : i === last ? 1 : roundAt(Math.min(hi, Math.max(lo, at)));
  return points.map((p, j) => (j === i ? { at: placed, speed: roundSpeed(speed) } : p));
}

/** The points with one more at `at`, at the speed the curve has there, and its index; null where none fits. */
export function addPoint(points: SpeedPoint[], at: number): { points: SpeedPoint[]; index: number } | null {
  if (points.length >= MAX_POINTS || points.some((p) => Math.abs(p.at - at) < GAP)) return null;
  const next = [...points, { at: roundAt(at), speed: roundSpeed(rampSpeed(points, at)) }].sort((a, b) => a.at - b.at);
  return { points: next, index: next.findIndex((p) => p.at === roundAt(at)) };
}

/** A place for a new point after point `i`, half way to the next one; before it when it is the last. */
export function besidePoint(points: SpeedPoint[], i: number): number {
  const next = points[i + 1] ?? points[i - 1];
  return (points[i].at + next.at) / 2;
}

/** The points without point `i`; null for the first and last, which always stay. */
export const removePoint = (points: SpeedPoint[], i: number) => (i === 0 || i === points.length - 1 ? null : points.filter((_, j) => j !== i));

export const pointName = (points: SpeedPoint[], i: number) => (i === 0 ? "Start" : i === points.length - 1 ? "End" : `Point ${i + 1}`);

/** Ramp points equal to a preset's, so its tile shows chosen. */
export const samePoints = (a: SpeedPoint[], b: SpeedPoint[]) => a.length === b.length && a.every((p, i) => Math.abs(p.at - b[i].at) < 1e-3 && Math.abs(p.speed - b[i].speed) < 5e-3);

/** The ramp as a line through `steps` even places and its own points: `[share of the clip, speed]`. */
export const rampLine = (points: SpeedPoint[], steps: number): [number, number][] =>
  Array.from({ length: steps + 1 }, (_, k) => k / steps)
    .concat(points.map((p) => p.at))
    .sort((a, b) => a - b)
    .map((x) => [x, rampSpeed(points, x)]);
