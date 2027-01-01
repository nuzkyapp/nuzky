import { flipMask, flipsOf, NO_FLIPS, type Flips } from "./flip";
import { alongMask, alongQuad, maskHalf, sidesOf, type Pt } from "./hit";
import { masksOf, transformEdits, withMasks } from "./keyframes";
import { LIMITS } from "./limits";
import { maskCorners } from "./maskShape";
import type { Asset, Clip, EditCmd, Mask, MaskKind, MaskMode, Transform } from "./types";

// A clip's masks, for the desktop's inspector and preview and the phone's panel and gestures.

/** The shapes in the order every list offers them. */
export const MASK_SHAPES: { kind: MaskKind; label: string; title: string }[] = [
  { kind: "circle", label: "Circle", title: "Everything inside a circle" },
  { kind: "rectangle", label: "Rectangle", title: "Everything inside a rectangle" },
  { kind: "linear", label: "Linear", title: "Everything on one side of a line" },
  { kind: "mirror", label: "Mirror", title: "A band across the picture" },
  { kind: "heart", label: "Heart", title: "Everything inside a heart" },
  { kind: "star", label: "Star", title: "Everything inside a star" },
  { kind: "path", label: "Draw", title: "Draw your own shape, point by point" },
];

export const maskName = (kind: MaskKind) => (kind === "path" ? "Drawn shape" : MASK_SHAPES.find((s) => s.kind === kind)!.label);
export const isSubtracted = (m: Mask) => m.mode === "subtract";
export const hasWidth = (kind: MaskKind) => kind !== "linear" && kind !== "mirror";
export const hasHeight = (kind: MaskKind) => kind !== "linear";
export const tooManyMasks = (count: number) => (count >= LIMITS.maxMasks ? `a clip has at most ${LIMITS.maxMasks} masks` : null);

/** A new mask: round, half the picture's shorter side across, in its middle. */
export function newMask(kind: MaskKind, asset: Asset): Mask {
  const short = Math.min(asset.width, asset.height);
  return { kind, x: 0, y: 0, width: (0.5 * short) / asset.width, height: (0.5 * short) / asset.height, rotation: 0, feather: 0 };
}

/**
 * Gives the clip's own transform and every keyframe the masks `change` makes of theirs, so which masks there are, their
 * shapes and what they do are the same through the whole clip while their place, size, turn and feather can move.
 */
const everywhere = (clip: Clip, change: (masks: Mask[]) => Mask[]) => transformEdits(clip, (t) => ({ ...t, ...withMasks(change(masksOf(t))) }));

/** Adds the mask, given as the clip's box shows it once its picture is flipped, as every mask below is. */
export const addMask = (clip: Clip, mask: Mask) => everywhere(clip, (all) => [...all, flipMask(mask, flipsOf(clip))]);
export const removeMask = (clip: Clip, index: number) => everywhere(clip, (all) => all.filter((_, i) => i !== index));
export const changeMask = (clip: Clip, index: number, change: (mask: Mask) => Mask) =>
  everywhere(clip, (all) => all.map((m, i) => (i === index ? flipMask(change(flipMask(m, flipsOf(clip))), flipsOf(clip)) : m)));

export function moveMask(clip: Clip, from: number, to: number) {
  return everywhere(clip, (all) => {
    const rest = all.filter((_, i) => i !== from);
    return [...rest.slice(0, to), ...all.slice(from, from + 1), ...rest.slice(to)];
  });
}

/** Another shape in the mask's place and size. */
export const maskShape = (clip: Clip, index: number, kind: MaskKind) => changeMask(clip, index, ({ points: _, ...m }) => ({ ...m, kind }));
export const maskMode = (clip: Clip, index: number, mode: MaskMode) => changeMask(clip, index, (m) => ({ ...m, mode }));
export const maskInvert = (clip: Clip, index: number, invert: boolean) => changeMask(clip, index, (m) => ({ ...m, invert }));

/** The transform's masks with the mask at `index` changed, as a keyframe can hold it; `values` are those the box of a clip with `flips` shows. */
export const maskValues = (t: Transform, index: number, values: Partial<Mask>, flips: Flips = NO_FLIPS) =>
  withMasks(masksOf(t).map((m, i) => (i === index ? flipMask({ ...flipMask(m, flips), ...values }, flips) : m)));

/** The picture's sides in shares of the shorter one, in which a mask's width and height read. */
export function maskSides(asset: Asset) {
  const short = Math.min(asset.width, asset.height) || 1;
  return { width: asset.width / short, height: asset.height / short };
}

/** The point `[sx, sy]` from the mask's centre along its turned axes, in canvas pixels over `frame`. */
export function maskPoint(frame: Pt[], m: Mask, [sx, sy]: Pt): Pt {
  const [w, h] = sidesOf(frame);
  const r = (m.rotation * Math.PI) / 180;
  const [u, v] = [0.5 + m.x + (sx * Math.cos(r) - sy * Math.sin(r)) / Math.max(w, 1e-6), 0.5 + m.y + (sx * Math.sin(r) + sy * Math.cos(r)) / Math.max(h, 1e-6)];
  return [frame[0][0] + u * (frame[1][0] - frame[0][0]) + v * (frame[3][0] - frame[0][0]), frame[0][1] + u * (frame[1][1] - frame[0][1]) + v * (frame[3][1] - frame[0][1])];
}

/** The mask's edge over `frame`: closed outlines, or lines reaching past the layer. */
export function maskOutline(frame: Pt[], m: Mask): { closed: boolean; lines: Pt[][] } {
  const [hw, hh] = maskHalf(frame, m);
  const over = (points: Pt[]) => points.map((p) => maskPoint(frame, m, p));
  if (!hasWidth(m.kind)) {
    const reach = Math.hypot(frame[2][0] - frame[0][0], frame[2][1] - frame[0][1]) * (2 + Math.abs(m.x) + Math.abs(m.y));
    return { closed: false, lines: (m.kind === "linear" ? [0] : [-hh, hh]).map((y) => over([[-reach, y], [reach, y]])) };
  }
  const corners = maskCorners(m);
  if (corners) return { closed: true, lines: [over(corners.map(([x, y]) => [(2 * x - 1) * hw, (2 * y - 1) * hh]))] };
  if (m.kind === "rectangle") return { closed: true, lines: [over([[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]])] };
  return { closed: true, lines: [over(Array.from({ length: 64 }, (_, i) => [hw * Math.cos((i * Math.PI) / 32), hh * Math.sin((i * Math.PI) / 32)]))] };
}

const LEAST_SIZE = 0.01;
const SMALLEST = 0.0001;
const MOST_SIZE = 4;
const MOST_OFFSET = 2;
const tidy = (v: number) => Math.round(v * 100000) / 100000;
const within = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** The path with its corners at `points`, given in its box as they are but free to leave it: the box follows them, so the
 * shape stays where they put it. */
function boxed(m: Mask, points: Pt[], [w, h]: Pt): Mask {
  const [xs, ys] = [points.map((p) => p[0]), points.map((p) => p[1])];
  const [left, right, top, bottom] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  const r = (m.rotation * Math.PI) / 180;
  const [dx, dy] = [((left + right) / 2 - 0.5) * m.width * w, ((top + bottom) / 2 - 0.5) * m.height * h];
  return {
    ...m,
    kind: "path",
    x: m.x + (dx * Math.cos(r) - dy * Math.sin(r)) / w,
    y: m.y + (dx * Math.sin(r) + dy * Math.cos(r)) / h,
    width: m.width * (right - left),
    height: m.height * (bottom - top),
    points: points.map(([x, y]) => [within((x - left) / (right - left), 0, 1), within((y - top) / (bottom - top), 0, 1)]),
  };
}

/** `boxed`, or the mask as it was when the points would make it a line or larger than a mask can be. */
function pathThrough(m: Mask, points: Pt[], size: Pt): Mask {
  const next = boxed(m, points, size);
  const takes = (side: number, was: number) => side >= Math.min(LEAST_SIZE, was) && side <= MOST_SIZE;
  return points.length >= 3 && takes(next.width, m.width) && takes(next.height, m.height) ? next : m;
}

/** Gives the path at `index` these corners in every keyframe alike, as `held`, the one they were moved in, takes them. */
export function reshapePath(clip: Clip, index: number, held: Mask, points: Pt[], size: Pt): EditCmd[] | null {
  if (pathThrough(held, points, size) === held) return null;
  const side = (v: number) => within(v, SMALLEST, MOST_SIZE);
  return changeMask(clip, index, (m) => {
    const next = boxed(m, points, size);
    return { ...next, width: side(next.width), height: side(next.height) };
  });
}

/** Gives the mask at `index` the shape `drawn` where `held` is now, moving, growing and turning from there as it did. */
export function redrawMask(clip: Clip, index: number, held: Mask, drawn: Mask): EditCmd[] {
  const side = (v: number) => within(v, SMALLEST, MOST_SIZE);
  const place = (v: number) => within(v, -MOST_OFFSET, MOST_OFFSET);
  return changeMask(clip, index, (m) => ({
    ...m,
    kind: drawn.kind,
    points: drawn.points,
    x: place(drawn.x + m.x - held.x),
    y: place(drawn.y + m.y - held.y),
    width: side((drawn.width * m.width) / held.width),
    height: side((drawn.height * m.height) / held.height),
    rotation: drawn.rotation + m.rotation - held.rotation,
  }));
}

/** The mask drawn through `points` of the picture, each a share of its width and height; null for too few or a line. */
export function drawnMask(points: Pt[]): Mask | null {
  const whole: Mask = { kind: "path", x: 0, y: 0, width: 1, height: 1, rotation: 0, feather: 0 };
  const drawn = points.length < 3 ? whole : pathThrough(whole, points, [1, 1]);
  return drawn === whole ? null : drawn;
}

/** Why a mask cannot be made of the points drawn so far, or null when it can. */
export function whyNotDrawn({ points }: { points: Pt[] }) {
  if (points.length < 3) return "A shape needs at least 3 points";
  return drawnMask(points) ? null : "These points are on one line or too far from the clip";
}

/** What a drag of a mask holds: the mask itself, a corner, one side, its turn, its soft edge, or a corner of a path. */
export type MaskGrip = "move" | "corner" | "width" | "height" | "rotate" | "feather" | { point: number };

/** The corners of the path with the one at `index` taken from `from` to `to`, free to leave its box. */
export function pathPoints(frame: Pt[], base: Mask, index: number, from: Pt, to: Pt): Pt[] {
  const [a, b] = [alongMask(from, frame, base), alongMask(to, frame, base)];
  const [hw, hh] = maskHalf(frame, base);
  return (base.points ?? []).map(([x, y], i) => (i === index ? [x + (b[0] - a[0]) / (2 * hw), y + (b[1] - a[1]) / (2 * hh)] : [x, y]));
}

/** The mask taken from `from` to `to`, in canvas pixels; its middle lands on the picture's within `tol`. */
export function dragMask(frame: Pt[], base: Mask, grip: MaskGrip, from: Pt, to: Pt, tol: number, steps: boolean): Mask {
  const size = sidesOf(frame);
  const [a, b] = [alongMask(from, frame, base), alongMask(to, frame, base)];
  const sized = (across: number, down: number): Mask => ({
    ...base,
    width: tidy(within(base.width * across, Math.min(LEAST_SIZE, base.width), MOST_SIZE)),
    height: tidy(within(base.height * down, Math.min(LEAST_SIZE, base.height), MOST_SIZE)),
  });
  if (typeof grip === "object") return pathThrough(base, pathPoints(frame, base, grip.point, from, to), size);
  if (grip === "move") {
    const [[u, v], [u0, v0]] = [alongQuad(frame, to), alongQuad(frame, from)];
    const at = (value: number, side: number) => (Math.abs(value) * side < tol ? 0 : tidy(within(value, -MOST_OFFSET, MOST_OFFSET)));
    return { ...base, x: at(base.x + u - u0, size[0]), y: at(base.y + v - v0, size[1]) };
  }
  if (grip === "rotate") {
    const turned = base.rotation + ((Math.atan2(b[1], b[0]) - Math.atan2(a[1], a[0])) * 180) / Math.PI;
    const rotation = ((((turned + 180) % 360) + 360) % 360) - 180;
    return { ...base, rotation: steps ? Math.round(rotation / 15) * 15 : Math.round(rotation * 10) / 10 };
  }
  if (grip === "feather") return { ...base, feather: tidy(within(base.feather + (2 * (b[1] - a[1])) / Math.min(...size), 0, 1)) };
  if (grip === "corner") {
    const wanted = Math.hypot(...b) / Math.max(1e-6, Math.hypot(...a));
    const [least, most] = [Math.min(1, LEAST_SIZE / Math.min(base.width, base.height)), MOST_SIZE / Math.max(base.width, base.height)];
    const by = within(wanted, least, most);
    return sized(by, by);
  }
  const axis = grip === "width" ? 0 : 1;
  const by = Math.max(0, maskHalf(frame, base)[axis] + Math.sign(a[axis]) * (b[axis] - a[axis])) / Math.max(1e-6, maskHalf(frame, base)[axis]);
  return grip === "width" ? sized(by, 1) : sized(1, by);
}
