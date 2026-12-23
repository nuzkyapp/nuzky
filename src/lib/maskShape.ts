import type { Mask } from "./types";

// The corners of the masks drawn by them, as the engine's `Mask::outline`, for the preview's outlines and clicks.

type Point = [number, number];

const HEART_POINTS = 128;
const STAR_INNER = 0.381966;

/** The points moved and stretched so they reach every side of a box from [0, 0] to [1, 1]. */
function fillBox(points: Point[]): Point[] {
  const [xs, ys] = [points.map((p) => p[0]), points.map((p) => p[1])];
  const [left, right, top, bottom] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  return points.map(([x, y]) => [(x - left) / (right - left), (y - top) / (bottom - top)]);
}

const HEART = fillBox(
  Array.from({ length: HEART_POINTS }, (_, i): Point => {
    const t = (i / HEART_POINTS) * 2 * Math.PI;
    return [16 * Math.sin(t) ** 3, -(13 * Math.cos(t) - 5 * Math.cos(2 * t) - 2 * Math.cos(3 * t) - Math.cos(4 * t))];
  }),
);

const STAR = fillBox(
  Array.from({ length: 10 }, (_, i): Point => {
    const [turn, reach] = [(i * Math.PI) / 5, i % 2 === 0 ? 1 : STAR_INNER];
    return [Math.sin(turn) * reach, -Math.cos(turn) * reach];
  }),
);

/** A heart's, star's or path's corners from [0, 0] to [1, 1] of the mask's box; null for a shape that has none. */
export function maskCorners({ kind, points }: Pick<Mask, "kind" | "points">): Point[] | null {
  if (kind === "heart") return HEART;
  if (kind === "star") return STAR;
  return kind === "path" ? (points ?? []) : null;
}

/** Whether a line from `p` crosses the shape's sides an odd number of times. */
export function insideCorners([x, y]: Point, corners: Point[]) {
  let inside = false;
  for (let i = 0; i < corners.length; i++) {
    const [[ax, ay], [bx, by]] = [corners[(i || corners.length) - 1], corners[i]];
    if (ay > y !== by > y && x < ax + ((bx - ax) * (y - ay)) / (by - ay)) inside = !inside;
  }
  return inside;
}
