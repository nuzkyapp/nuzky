import { insideCorners, maskCorners } from "./maskShape";
import { isLine } from "./shapes";
import type { Clip, LayerBounds, Mask, ShapeKind } from "./types";

// Which layer of the picture a click or a finger lands on, in canvas pixels, for the desktop's preview and the phone's.

export type Pt = [number, number];

/** Convex quad test: the point is on the same side of every edge. */
export function inQuad(p: Pt, q: Pt[]) {
  let sign = 0;
  for (let i = 0; i < q.length; i++) {
    const [ax, ay] = q[i];
    const [bx, by] = q[(i + 1) % q.length];
    const cross = (bx - ax) * (p[1] - ay) - (by - ay) * (p[0] - ax);
    if (cross !== 0) {
      if (sign !== 0 && Math.sign(cross) !== sign) return false;
      sign = Math.sign(cross);
    }
  }
  return true;
}

/** Where `p` lies along the top and left edges of a quad, 0 at the top-left corner and 1 at the far ends. */
export function alongQuad(q: Pt[], p: Pt): Pt {
  const along = (end: Pt) => {
    const [ex, ey] = [end[0] - q[0][0], end[1] - q[0][1]];
    return ((p[0] - q[0][0]) * ex + (p[1] - q[0][1]) * ey) / Math.max(1e-6, ex * ex + ey * ey);
  };
  return [along(q[1]), along(q[3])];
}

/** An ellipse fills its whole box: as a mask of the box, so a click outside its curve reaches the layer below. */
const ELLIPSE: Mask = { kind: "circle", x: 0, y: 0, width: 1, height: 1, rotation: 0, feather: 0 };

/** Whether a click at `p` lands on a shape drawn over its whole box `frame`: inside an ellipse's curve or a rounded
 * rectangle's corners, which a crop does not change. */
function inShape(p: Pt, frame: Pt[], shape: ShapeHit | null | undefined) {
  if (shape?.kind === "ellipse") return inMask(p, frame, ELLIPSE);
  if (shape?.kind === "roundedRectangle") return inRounded(p, frame, shape.radius);
  return true;
}

/** The quad made at least `min` across each way about its centre, so a thin line can be clicked. */
function widened(q: Pt[], min: number): Pt[] {
  const grow = (a: Pt, b: Pt): Pt => {
    const len = Math.hypot(b[0] - a[0], b[1] - a[1]);
    if (len >= min) return [0, 0];
    // A box with no length at all has no direction to grow in.
    const k = len > 1e-6 ? (min - len) / 2 / len : 0;
    return [(b[0] - a[0]) * k, (b[1] - a[1]) * k];
  };
  const [w, h] = [grow(q[0], q[1]), grow(q[0], q[3])];
  const sx = [-1, 1, 1, -1];
  const sy = [-1, -1, 1, 1];
  return q.map(([x, y], i): Pt => [x + sx[i] * w[0] + sy[i] * h[0], y + sx[i] * w[1] + sy[i] * h[1]]);
}

/** Whether `p` is inside a quad with rounded corners, so a click beside a circle reaches the layer below. */
function inRounded(p: Pt, q: Pt[], radius: number) {
  if (radius <= 0) return true;
  const [u, v] = alongQuad(q, p);
  const [w, h] = [Math.hypot(q[1][0] - q[0][0], q[1][1] - q[0][1]), Math.hypot(q[3][0] - q[0][0], q[3][1] - q[0][1])];
  const r = (radius * Math.min(w, h)) / 2;
  const [x, y] = [Math.max(0, Math.abs(u - 0.5) * w - w / 2 + r), Math.max(0, Math.abs(v - 0.5) * h - h / 2 + r)];
  return Math.hypot(x, y) <= r;
}

/** A layer's width and height in canvas pixels. */
export const sidesOf = (frame: Pt[]): Pt => [Math.hypot(frame[1][0] - frame[0][0], frame[1][1] - frame[0][1]), Math.hypot(frame[3][0] - frame[0][0], frame[3][1] - frame[0][1])];

/** The mask's half width and height in canvas pixels over `frame`. */
export function maskHalf(frame: Pt[], m: Mask): Pt {
  const [w, h] = sidesOf(frame);
  return [(m.width * w) / 2, (m.height * h) / 2];
}

/** `p` from the middle of the mask along its turned axes, in canvas pixels. */
export function alongMask(p: Pt, frame: Pt[], m: Mask): Pt {
  const [u, v] = alongQuad(frame, p);
  const [w, h] = sidesOf(frame);
  const [dx, dy] = [(u - 0.5 - m.x) * w, (v - 0.5 - m.y) * h];
  const r = (m.rotation * Math.PI) / 180;
  return [dx * Math.cos(r) + dy * Math.sin(r), dy * Math.cos(r) - dx * Math.sin(r)];
}

/** Whether `p` is in the mask's shape, whatever it does there; a linear mask's is the side it shows. */
function inMask(p: Pt, frame: Pt[], m: Mask) {
  const [x, y] = alongMask(p, frame, m);
  const [hw, hh] = maskHalf(frame, m).map((half) => Math.max(half, 1e-6));
  const corners = maskCorners(m);
  if (corners) return insideCorners([x / hw / 2 + 0.5, y / hh / 2 + 0.5], corners);
  if (m.kind === "linear") return y <= 0;
  if (m.kind === "mirror") return Math.abs(y) <= hh;
  return m.kind === "rectangle" ? Math.abs(x) <= hw && Math.abs(y) <= hh : (x / hw) ** 2 + (y / hh) ** 2 <= 1;
}

/** Whether the masks show the layer at `p`, so a click where they hide the picture reaches the layer below. */
function inMasks(p: Pt, frame: Pt[], masks: Mask[]) {
  if (masks.length === 0) return true;
  return masks.reduce((shown, m) => {
    const covers = inMask(p, frame, m) !== !!m.invert;
    return m.mode === "subtract" ? shown && !covers : shown || covers;
  }, masks[0].mode === "subtract");
}

/** A shape's kind and a rounded rectangle's corner radius, for clicks. */
export interface ShapeHit {
  kind: ShapeKind;
  radius: number;
}

export function shapeHit(clip: Clip | undefined): ShapeHit | null {
  const c = clip?.content;
  return c?.type === "shape" ? { kind: c.kind, radius: c.style.radius ?? 0 } : null;
}

/** What of a layer lets a click through to the layer below, or catches one beside a thin line. */
export interface LayerEdge {
  /** Corner radius as a share of half the shorter visible side. */
  radius: number;
  masks?: Mask[];
  shape?: ShapeHit | null;
}

/** Whether a click at `p` lands on the layer; a line or an arrow catches one at least `least` pixels across. */
export function onLayer(p: Pt, { corners, frame }: LayerBounds, { radius, masks = [], shape }: LayerEdge, least: number) {
  const box = shape && isLine(shape.kind) ? widened(corners as Pt[], least) : (corners as Pt[]);
  return inQuad(p, box) && inRounded(p, corners as Pt[], radius) && inMasks(p, frame as Pt[], masks) && inShape(p, frame as Pt[], shape);
}
