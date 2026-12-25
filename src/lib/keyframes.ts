import { LIMITS } from "./limits";
import { NO_CROP } from "./presets";
import type { Canvas, Clip, Ease, EditCmd, Keyframe, Mask, MotionKind, Shape, Transform } from "./types";
import { US } from "./time";

const UNMOVED: Transform = { x: 0, y: 0, scale: 1, rotation: 0, opacity: 1 };

/** The clip's own transform, without keyframes; an adjustment layer covers the whole picture unmoved. */
export function ownTransform(clip: Clip): Transform {
  return clip.content.type === "adjustment" ? UNMOVED : clip.content.transform;
}

/** The edits that change the clip's transform and that of its every keyframe, with `shape` as its edge when given. */
export function transformEdits(clip: Clip, change: (t: Transform) => Transform, shape?: Shape): EditCmd[] {
  const cmds: EditCmd[] = [{ type: "updateClip", clipId: clip.id, transform: change(ownTransform(clip)), ...(shape ? { shape } : {}) }];
  if (clip.keyframes.length > 0) cmds.push({ type: "setKeyframes", clipId: clip.id, keyframes: clip.keyframes.map((k) => ({ ...k, transform: change(k.transform) })) });
  return cmds;
}

/** Keyframes closer than half a frame to the playhead count as "at the playhead". */
export function keyframeTolerance(fps: number) {
  return US / fps / 2;
}

/** The handles of a curve between two keyframes, `[x1, y1, x2, y2]` as CSS `cubic-bezier`. */
export type Curve = Extract<Ease, object>["curve"];

/** How far a curve's handles reach before one keyframe's values and past the next one's, as the engine's `CURVE_REACH`. */
export const CURVE_REACH = [-0.6, 1.6] as const;

/** The handles that draw each preset exactly, so a curve starts from the preset it is dragged out of. */
const PRESET_CURVES: Record<Exclude<Ease, object>, Curve> = {
  linear: [1 / 3, 1 / 3, 2 / 3, 2 / 3],
  easeIn: [1 / 3, 0, 2 / 3, 0],
  easeOut: [1 / 3, 1, 2 / 3, 1],
  smooth: [1 / 3, 0, 2 / 3, 1],
};

/** Without the noise of the engine's 32-bit numbers, which would put a handle at the limit just past it. */
export const curveOf = (ease: Ease): Curve => (typeof ease === "object" ? (ease.curve.map((v) => Math.round(v * 1e5) / 1e5) as Curve) : PRESET_CURVES[ease]);

const bezier = (a: number, b: number, t: number) => 3 * (1 - t) ** 2 * t * a + 3 * (1 - t) * t * t * b + t ** 3;

/** Share of the way to the next keyframe at `p` of the time between them, as the engine's `Ease::at`. */
export function eased(ease: Ease, p: number) {
  if (typeof ease === "object") {
    const [x1, y1, x2, y2] = ease.curve;
    let [from, to] = [0, 1];
    for (let i = 0; i < 32; i++) {
      const middle = (from + to) / 2;
      if (bezier(x1, x2, middle) < p) from = middle;
      else to = middle;
    }
    return bezier(y1, y2, (from + to) / 2);
  }
  switch (ease) {
    case "smooth":
      return p * p * (3 - 2 * p);
    case "easeIn":
      return p * p * p;
    case "easeOut":
      return 1 - (1 - p) ** 3;
    default:
      return p;
  }
}

/**
 * The keyframe whose curve the playhead is nearest: the one at the playhead, else the one before it; the first curve
 * before them all, and from the last keyframe on the curve that leads to it. -1 without two keyframes.
 */
export function curveIndex(clip: Clip, offsetUs: number, tol: number) {
  const at = keyframeIndexAt(clip, offsetUs, tol);
  const i = at >= 0 ? at : clip.keyframes.findLastIndex((k) => k.tUs < offsetUs);
  return clip.keyframes.length < 2 ? -1 : Math.min(Math.max(i, 0), clip.keyframes.length - 2);
}

export const EASES: { id: Exclude<Ease, object>; label: string; title: string }[] = [
  { id: "linear", label: "Linear", title: "Moves at an even pace" },
  { id: "easeIn", label: "Ease in", title: "Starts slowly" },
  { id: "easeOut", label: "Ease out", title: "Slows down at the end" },
  { id: "smooth", label: "Smooth", title: "Starts and ends gently" },
];

/** The keyframes with the curve from the one at `tUs` to the next set to `ease`; null when that one is gone or the last. */
export function withEase(clip: Clip, tUs: number, ease: Ease): Keyframe[] | null {
  const i = clip.keyframes.findIndex((k) => k.tUs === tUs);
  return i < 0 || i >= clip.keyframes.length - 1 ? null : clip.keyframes.map((k, j) => (j === i ? { ...k, ease } : k));
}

export const sameEase = (a: Ease, b: Ease) =>
  typeof a === "object" && typeof b === "object" ? a.curve.every((v, i) => Math.abs(v - b.curve[i]) < 1e-4) : a === b;

/** The keyframes with every curve between two of them set to `ease`; null when they all are. */
export function withEaseEverywhere(clip: Clip, ease: Ease): Keyframe[] | null {
  const between = clip.keyframes.slice(0, -1);
  return between.every((k) => sameEase(k.ease, ease)) ? null : clip.keyframes.map((k, i) => (i < between.length ? { ...k, ease } : k));
}

const rounded = (v: number) => Math.round(v * 1000) / 1000;

/** The curve with handle `end` moved to `x` of the time and `y` of the way, held to what the engine accepts. */
export function moveHandle(curve: Curve, end: 0 | 1, x: number, y: number): Curve {
  const [low, high] = CURVE_REACH;
  const [cx, cy] = [rounded(Math.min(1, Math.max(0, x))), rounded(Math.min(high, Math.max(low, y)))];
  return end === 0 ? [cx, cy, curve[2], curve[3]] : [curve[0], curve[1], cx, cy];
}

const MASK_VALUES = ["x", "y", "width", "height", "rotation", "feather"] as const;

/** A layer's masks from the first to the last; the project keeps a single one as `mask`. */
export const masksOf = (t: Pick<Transform, "mask" | "masks"> | null | undefined): Mask[] => (t?.masks?.length ? t.masks : t?.mask ? [t.mask] : []);

/** The part of a transform that gives it these masks in place of those it has. */
export const withMasks = (masks: Mask[]): Pick<Transform, "mask" | "masks"> => ({ mask: undefined, masks });

const samePoints = (a: Mask, b: Mask) => (a.points?.length ?? 0) === (b.points?.length ?? 0) && (a.points ?? []).every(([x, y], i) => x === b.points![i][0] && y === b.points![i][1]);
const sameShape = (a: Mask, b: Mask) => a.kind === b.kind && !a.invert === !b.invert && (a.mode ?? "add") === (b.mode ?? "add") && samePoints(a, b);

/** The masks between two keyframes, as the engine's `between`: a shape and what it does hold until the next one. */
function lerpMasks(a: Mask[], b: Mask[], m: (x: number, y: number) => number): Mask[] {
  if (a.length !== b.length) return a;
  return a.map((mask, i) => (sameShape(mask, b[i]) ? { ...mask, ...Object.fromEntries(MASK_VALUES.map((k) => [k, m(mask[k], b[i][k])])) } : mask));
}

function lerp(a: Transform, b: Transform, f: number): Transform {
  const m = (x: number, y: number) => x + (y - x) * f;
  const t: Transform = { x: m(a.x, b.x), y: m(a.y, b.y), scale: m(a.scale, b.scale), rotation: m(a.rotation, b.rotation), opacity: m(a.opacity, b.opacity) };
  const masks = lerpMasks(masksOf(a), masksOf(b), m);
  if (masks.length > 0) t.masks = masks;
  // A keyframe without a crop shows the whole layer.
  if (a.crop || b.crop) {
    const [ca, cb] = [a.crop ?? NO_CROP, b.crop ?? NO_CROP];
    t.crop = { left: m(ca.left, cb.left), top: m(ca.top, cb.top), right: m(ca.right, cb.right), bottom: m(ca.bottom, cb.bottom) };
  }
  return f >= 0 && f <= 1 ? t : drawable(t);
}

const LEAST = 0.01;

/** An overshoot stopped where a layer could not be drawn, as the engine's `drawable`. */
function drawable(t: Transform): Transform {
  const within = (v: number) => Math.min(1, Math.max(0, v));
  const sides = (from: number, to: number) => {
    const [a, b] = [Math.max(0, from), Math.max(0, to)];
    const fits = Math.min(1, (1 - LEAST) / Math.max(LEAST, a + b));
    return [a * fits, b * fits];
  };
  const out: Transform = { ...t, scale: Math.max(LEAST, t.scale), opacity: within(t.opacity) };
  if (t.masks) out.masks = t.masks.map((m) => ({ ...m, width: Math.max(LEAST, m.width), height: Math.max(LEAST, m.height), feather: within(m.feather) }));
  if (t.crop) {
    const [[left, right], [top, bottom]] = [sides(t.crop.left, t.crop.right), sides(t.crop.top, t.crop.bottom)];
    out.crop = { left, top, right, bottom };
  }
  return out;
}

/** Same rule as the renderer: along each keyframe's ease to the next, nearest one holds outside them. */
export function transformAt(clip: Clip, base: Transform, offsetUs: number): Transform {
  const ks = clip.keyframes;
  if (ks.length === 0) return base;
  if (offsetUs <= ks[0].tUs) return ks[0].transform;
  const last = ks[ks.length - 1];
  if (offsetUs >= last.tUs) return last.transform;
  const i = ks.findIndex((k) => k.tUs > offsetUs);
  const a = ks[i - 1];
  const b = ks[i];
  return lerp(a.transform, b.transform, eased(a.ease, (offsetUs - a.tUs) / (b.tUs - a.tUs)));
}

/** Playhead position inside the clip, clamped to its length. */
export function clipOffset(clip: Clip, timeUs: number) {
  return Math.round(Math.max(0, Math.min(clip.durationUs, timeUs - clip.startUs)));
}

/** Transform the renderer uses at the playhead, keyframes included. */
export function transformAtPlayhead(clip: Clip, timeUs: number): Transform {
  return transformAt(clip, ownTransform(clip), clipOffset(clip, timeUs));
}

/** The keyframe at `offsetUs`: of two a cut apart, such as Reframe writes at a cut inside a clip, the one shown there. */
export function keyframeIndexAt(clip: Clip, offsetUs: number, tol: number) {
  const shown = clip.keyframes.findLastIndex((k) => k.tUs <= offsetUs && offsetUs - k.tUs <= tol);
  return shown >= 0 ? shown : clip.keyframes.findIndex((k) => Math.abs(k.tUs - offsetUs) <= tol);
}

/**
 * Replaces the keyframe at `offsetUs` or inserts one, keeping the list sorted. A new keyframe
 * takes the curve of the one before it, so a smooth move stays smooth.
 */
export function upsertKeyframe(clip: Clip, offsetUs: number, transform: Transform, tol: number): Keyframe[] {
  const i = keyframeIndexAt(clip, offsetUs, tol);
  if (i >= 0) return clip.keyframes.map((k, j) => (j === i ? { ...k, transform } : k));
  const before = clip.keyframes.findLast((k) => k.tUs < offsetUs) ?? clip.keyframes[0];
  return [...clip.keyframes, { tUs: offsetUs, transform, ease: before?.ease ?? "linear" }].sort((a, b) => a.tUs - b.tUs);
}

/** The canvas point a motion preset zooms about, as the engine's `motion_centre`. */
function motionCentre(canvas: Canvas, kind: MotionKind): [number, number] {
  const { width: w, height: h } = canvas;
  const { left, top, right, bottom } = canvas.safeArea ?? { left: 0, top: 0, right: w, bottom: h };
  return [(kind === "kenBurns" ? right : (left + right) / 2) / w - 0.5, (top + bottom) / 2 / h - 0.5];
}

const near = (a: number, b: number) => Math.abs(a - b) < 1e-4;
const sameMasks = (a: Mask[], b: Mask[]) => a.length === b.length && a.every((m, i) => sameShape(m, b[i]) && MASK_VALUES.every((k) => near(m[k], b[i][k])));
/** The same transform, crop and masks included, so a keyframe edited by hand never passes for a preset. */
const close = (a: Transform, b: Transform) =>
  (["x", "y", "scale", "rotation", "opacity"] as const).every((k) => near(a[k], b[k])) &&
  !a.crop === !b.crop &&
  (!a.crop || !b.crop || (["left", "top", "right", "bottom"] as const).every((k) => near(a.crop![k], b.crop![k]))) &&
  sameMasks(masksOf(a), masksOf(b));

/**
 * The motion preset the clip's keyframes are, with its strength, or null for none or keyframes of
 * the user's own: two smooth keyframes from the clip's transform, zoomed about the preset's centre
 * by a strength the engine accepts.
 */
export function motionOf(clip: Clip, canvas: Canvas): { kind: MotionKind; strength: number } | null {
  const ks = clip.keyframes;
  const base = ownTransform(clip);
  if (ks.length !== 2 || ks.some((k) => k.ease !== "smooth")) return null;
  for (const kind of ["pushIn", "pullOut", "kenBurns"] as const) {
    const [still, zoomed] = kind === "pullOut" ? [ks[1], ks[0]] : [ks[0], ks[1]];
    const s = zoomed.transform.scale / base.scale;
    const [fx, fy] = motionCentre(canvas, kind);
    const expected = { ...base, x: base.x + (s - 1) * (base.x - fx), y: base.y + (s - 1) * (base.y - fy), scale: base.scale * s };
    const strength = Math.round((s - 1) * 1000) / 1000;
    const valid = strength >= LIMITS.minMotionStrength && strength <= LIMITS.maxMotionStrength;
    if (valid && close(still.transform, base) && close(zoomed.transform, expected)) return { kind, strength };
  }
  return null;
}

/** A transform's crop and masks, which have sections of their own, so Reset transform keeps them. */
export const cropAndMasks = (t: Transform): Pick<Transform, "crop" | "mask" | "masks"> => ({ crop: t.crop, ...withMasks(masksOf(t)) });
