import { withEdge } from "./crop";
import { alongQuad, type Pt } from "./hit";
import { LIMITS } from "./limits";
import { NO_CROP } from "./presets";
import type { Crop, Transform } from "./types";

// The box around a layer in the preview and what dragging it by an edge does, in canvas pixels, for the desktop's
// pointer and a finger on the phone. A box is its corners from the top left, clockwise as the layer sees itself.

export type Edge = keyof Crop;

/** Each edge handle sits in the middle of its edge of the box (top-left, top-right, bottom-right, bottom-left). */
export const EDGE_CORNERS: { edge: Edge; from: number; to: number }[] = [
  { edge: "top", from: 0, to: 1 },
  { edge: "right", from: 1, to: 2 },
  { edge: "bottom", from: 2, to: 3 },
  { edge: "left", from: 3, to: 0 },
];

export const centreOf = (q: Pt[]): Pt => [(q[0][0] + q[2][0]) / 2, (q[0][1] + q[2][1]) / 2];

/** The part of a quad between the crop's edges. */
export function cropQuad(q: Pt[], c: Crop): Pt[] {
  const at = (u: number, v: number): Pt => [q[0][0] + u * (q[1][0] - q[0][0]) + v * (q[3][0] - q[0][0]), q[0][1] + u * (q[1][1] - q[0][1]) + v * (q[3][1] - q[0][1])];
  return [at(c.left, c.top), at(1 - c.right, c.top), at(1 - c.right, 1 - c.bottom), at(c.left, 1 - c.bottom)];
}

export function rotateAbout(p: Pt, c: Pt, deg: number): Pt {
  const r = (deg * Math.PI) / 180;
  const [dx, dy] = [p[0] - c[0], p[1] - c[1]];
  return [c[0] + dx * Math.cos(r) - dy * Math.sin(r), c[1] + dx * Math.sin(r) + dy * Math.cos(r)];
}

const apart = (a: Pt, b: Pt) => Math.hypot(a[0] - b[0], a[1] - b[1]);
const between = (a: Pt, b: Pt): Pt => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];

/** The round handle that turns a box: the end of its stem on the box's edge, and its middle. */
export interface TurnHandle {
  from: Pt;
  at: Pt;
}

/**
 * Where the round handle of the box `q` goes, `gap` from the middle of an edge: above the top edge; with no room there,
 * under it inside the box; and in a box too small for that, which it would cover, beside another edge. `pin` brings a
 * point into the visible area, where the box's other handles are kept too. The handle stays `clear` of those and of
 * `pivot`, around which the box turns: a drag from there has no direction.
 */
export function turnHandle(q: Pt[], pivot: Pt | null, pin: (p: Pt) => Pt, gap: number, clear: number): TurnHandle {
  const c = centreOf(q);
  const edges = EDGE_CORNERS.map(({ from, to }) => {
    const mid = between(q[from], q[to]);
    const len = apart(mid, c) || 1;
    return { from: pin(mid), out: [(mid[0] - c[0]) / len, (mid[1] - c[1]) / len] as Pt };
  });
  const [top, right, bottom, left] = edges;
  const beside = ({ from, out }: (typeof edges)[number], by: number): TurnHandle => ({ from, at: [from[0] + out[0] * by, from[1] + out[1] * by] });
  const inside = beside(top, -gap);
  const deep = apart(q[0], q[3]) >= 3 * gap;
  const taken = [...q.map(pin), ...edges.map((e) => e.from), ...(pivot ? [pivot] : [])];
  const free = ({ at }: TurnHandle) => apart(pin(at), at) < 0.01 && taken.every((p) => apart(p, at) >= clear);
  const places = [beside(top, gap), ...(deep ? [inside] : []), beside(bottom, gap), beside(right, gap), beside(left, gap)];
  return places.find(free) ?? { from: top.from, at: pin(inside.at) };
}

/** A point of the box along one axis and how far it moves per unit of the gesture. */
type Feature = { at: number; rate: number };

/** The box's outermost points along axis `a`, plus its centre when moving, given how far each corner moves per unit of the gesture. */
function features(q: Pt[], vel: Pt[], a: 0 | 1, centre: boolean): Feature[] {
  const lo = q.reduce((m, p, i) => (p[a] < q[m][a] ? i : m), 0);
  const hi = q.reduce((m, p, i) => (p[a] > q[m][a] ? i : m), 0);
  const ends = [
    { at: q[lo][a], rate: vel[lo][a] },
    { at: q[hi][a], rate: vel[hi][a] },
  ];
  return centre ? [...ends, { at: centreOf(q)[a], rate: (vel[0][a] + vel[2][a]) / 2 }] : ends;
}

/** The edges and middle of the frame along each axis. */
const frameLines = (size: Pt, a: 0 | 1) => [0, size[a] / 2, size[a]];

/**
 * How far to take the gesture so a box point lands on a frame line, moving no corner more than `tol`; 0 when none is that close.
 * The limit is on the corners, not the point: an edge near the pivot of a scale would need a large change to reach a line.
 */
export function snapBy(q: Pt[], vel: Pt[], size: Pt, tol: number, centre: boolean) {
  const reach = Math.max(...vel.map(([x, y]) => Math.hypot(x, y)));
  let by = 0;
  let best = tol;
  for (const a of [0, 1] as const)
    for (const f of features(q, vel, a, centre))
      for (const line of frameLines(size, a)) {
        const step = Math.abs(f.rate) > 1e-9 ? (line - f.at) / f.rate : Infinity;
        if (Math.abs(step) * reach < best) {
          best = Math.abs(step) * reach;
          by = step;
        }
      }
  return by;
}

/** Frame lines in canvas pixels: `x` vertical, `y` horizontal. */
export interface Guides {
  x: number[];
  y: number[];
}

/** The frame lines a point moved by the gesture sits on, where a guide shows. */
export function guidesOf(q: Pt[], vel: Pt[], size: Pt, centre: boolean): Guides {
  const on = (a: 0 | 1) => frameLines(size, a).filter((line) => features(q, vel, a, centre).some((f) => f.rate !== 0 && Math.abs(f.at - line) < 0.01));
  return { x: on(0), y: on(1) };
}

/** An edge of a layer's box held at `from`: the box, the whole layer before its crop, and its transform then. */
export interface EdgeDrag {
  edge: Edge;
  corners: Pt[];
  frame: Pt[];
  base: Transform;
  from: Pt;
}

/**
 * The crop with the dragged edge taken along to `to`, snapping to the lines of a frame of `size` within `tol`. The
 * edge moves as far as the pointer, which may hold it beside its place; the picture itself stays put.
 */
export function cropDrag({ edge, corners, frame, base, from: start }: EdgeDrag, to: Pt, size: Pt, tol: number) {
  const [[u, v], [u0, v0]] = [alongQuad(frame, to), alongQuad(frame, start)];
  const crop = base.crop ?? NO_CROP;
  const at = { left: crop.left + u - u0, right: crop.right - u + u0, top: crop.top + v - v0, bottom: crop.bottom - v + v0 }[edge];
  const { from, to: until } = EDGE_CORNERS.find((e) => e.edge === edge)!;
  const [a, b] = edge === "left" || edge === "right" ? [frame[0], frame[1]] : [frame[0], frame[3]];
  const sign = edge === "left" || edge === "top" ? 1 : -1;
  const vel = corners.map((_, i): Pt => (i === from || i === until ? [sign * (b[0] - a[0]), sign * (b[1] - a[1])] : [0, 0]));
  const by = snapBy(cropQuad(frame, { ...crop, [edge]: at }), vel, size, tol, false);
  // A snapped edge keeps its exact place; otherwise the crop stays a tidy number.
  const next = withEdge(crop, edge, by ? at + by : Math.round(at * 1000) / 1000);
  const box = cropQuad(frame, next);
  return { crop: next, corners: box, guides: guidesOf(box, vel, size, false) };
}

/** A shape's width and height in canvas pixels before its scale. */
export interface ShapeSize {
  width: number;
  height: number;
}

/**
 * A shape of the size `shape` stretched by its edge to `to`: the dragged visible edge follows the pointer along the
 * shape's own axis and the visible edge across from it stays put. The whole shape grows by `f`, its crop keeping its
 * shares, so it moves by `shift` of its old size.
 */
export function stretchDrag({ edge, corners, frame, base, from: start }: EdgeDrag, shape: ShapeSize, to: Pt, size: Pt, tol: number) {
  const across = edge === "left" || edge === "right";
  const [[u, v], [u0, v0]] = [alongQuad(frame, to), alongQuad(frame, start)];
  const sign = edge === "right" || edge === "bottom" ? 1 : -1;
  const axis: Pt = across ? [frame[1][0] - frame[0][0], frame[1][1] - frame[0][1]] : [frame[3][0] - frame[0][0], frame[3][1] - frame[0][1]];
  const crop = base.crop ?? NO_CROP;
  const [near, far] = across ? [crop.left, crop.right] : [crop.top, crop.bottom];
  const shown = Math.max(1e-6, 1 - near - far);
  const anchor = sign > 0 ? near : far;
  const shift = (f: number) => sign * (f - 1) * (0.5 - anchor);
  // Corners on the axis's start side and on its end side move by the shift less and plus half the growth.
  const end = across ? [1, 2] : [2, 3];
  const stretched = (f: number) =>
    frame.map(([x, y], i): Pt => {
      const by = shift(f) + ((end.includes(i) ? 1 : -1) * (f - 1)) / 2;
      return [x + by * axis[0], y + by * axis[1]];
    });
  const { from, to: until } = EDGE_CORNERS.find((e) => e.edge === edge)!;
  const vel = corners.map((_, i): Pt => (i === from || i === until ? [sign * shown * axis[0], sign * shown * axis[1]] : [0, 0]));
  let f = 1 + (sign * (across ? u - u0 : v - v0)) / shown;
  f += snapBy(cropQuad(stretched(f), crop), vel, size, tol, false);
  // From one canvas pixel, whatever the scale, to the longest side the engine keeps, in whole pixels.
  const side = across ? shape.width : shape.height;
  const length = Math.max(1, Math.min(LIMITS.maxShapeSide * Math.min(...size), Math.round(side * f)));
  f = length / side;
  const whole = stretched(f);
  const box = cropQuad(whole, crop);
  return {
    patch: { x: base.x + (shift(f) * axis[0]) / size[0], y: base.y + (shift(f) * axis[1]) / size[1] },
    size: (across ? { width: length } : { height: length }) as Partial<ShapeSize>,
    corners: box,
    frame: whole,
    guides: guidesOf(box, vel, size, false),
  };
}
