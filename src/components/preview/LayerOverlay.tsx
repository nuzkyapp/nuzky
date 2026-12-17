import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { followPointer } from "../../lib/drag";
import { NO_FLIPS, flipCrop, flipMask, flipsOf, type Flips } from "../../lib/flip";
import { NO_CROP } from "../../lib/presets";
import { LIMITS } from "../../lib/limits";
import { isLine } from "../../lib/shapes";
import { editClip, findClip, isCaptionTrack, placeCaptions, setClipTransform, transformAtPlayhead, transformEdit, useAiLocked, useEditor } from "../../lib/store";
import type { Crop, LayerBounds, Mask, Project, ShapeKind, Transform } from "../../lib/types";
import { withEdge } from "../inspector/ShapeSection";
import { useStyleUi } from "../inspector/TextSection";

type Pt = [number, number];
type Edge = keyof Crop;
type Mode = "move" | "scale" | "rotate" | Edge;

/** Each crop handle sits in the middle of its edge of the box (top-left, top-right, bottom-right, bottom-left). */
const EDGE_CORNERS: { edge: Edge; from: number; to: number }[] = [
  { edge: "top", from: 0, to: 1 },
  { edge: "right", from: 1, to: 2 },
  { edge: "bottom", from: 2, to: 3 },
  { edge: "left", from: 3, to: 0 },
];

const HANDLE = 9;
const CROP_BAR = 18;
const ROTATE_GAP = 24;
const SNAP_SCREEN_PX = 6;
/** A line or an arrow thinner than this on screen still catches a click this wide. */
const MIN_HIT = 20;

/** Convex quad test: the point is on the same side of every edge. */
function inQuad(p: Pt, q: Pt[]) {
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

const centreOf = (q: Pt[]): Pt => [(q[0][0] + q[2][0]) / 2, (q[0][1] + q[2][1]) / 2];
const angleOf = (c: Pt, p: Pt) => (Math.atan2(p[1] - c[1], p[0] - c[0]) * 180) / Math.PI;

/** The part of a quad between the crop's edges. */
function cropQuad(q: Pt[], c: Crop): Pt[] {
  const at = (u: number, v: number): Pt => [q[0][0] + u * (q[1][0] - q[0][0]) + v * (q[3][0] - q[0][0]), q[0][1] + u * (q[1][1] - q[0][1]) + v * (q[3][1] - q[0][1])];
  return [at(c.left, c.top), at(1 - c.right, c.top), at(1 - c.right, 1 - c.bottom), at(c.left, 1 - c.bottom)];
}

/** Where `p` lies along the top and left edges of a quad, 0 at the top-left corner and 1 at the far ends. */
export function alongQuad(q: Pt[], p: Pt): Pt {
  const along = (end: Pt) => {
    const [ex, ey] = [end[0] - q[0][0], end[1] - q[0][1]];
    return ((p[0] - q[0][0]) * ex + (p[1] - q[0][1]) * ey) / Math.max(1e-6, ex * ex + ey * ey);
  };
  return [along(q[1]), along(q[3])];
}

/** The corner radius of a video or image, as a share of half its shorter visible side. */
function shapeRadius(project: Project, clipId: string) {
  const content = findClip(project, clipId)?.clip.content;
  return content?.type === "media" ? (content.shape?.radius ?? 0) : 0;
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

/** Where a point given in the mask's own axes, in canvas pixels from its centre, lies over a layer whose whole picture is `frame`. */
function maskPoint(frame: Pt[], m: Mask, [sx, sy]: Pt): Pt {
  const [w, h] = [Math.hypot(frame[1][0] - frame[0][0], frame[1][1] - frame[0][1]), Math.hypot(frame[3][0] - frame[0][0], frame[3][1] - frame[0][1])];
  const r = (m.rotation * Math.PI) / 180;
  const [u, v] = [0.5 + m.x + (sx * Math.cos(r) - sy * Math.sin(r)) / Math.max(w, 1e-6), 0.5 + m.y + (sx * Math.sin(r) + sy * Math.cos(r)) / Math.max(h, 1e-6)];
  return [frame[0][0] + u * (frame[1][0] - frame[0][0]) + v * (frame[3][0] - frame[0][0]), frame[0][1] + u * (frame[1][1] - frame[0][1]) + v * (frame[3][1] - frame[0][1])];
}

/** The mask's half width and height in canvas pixels over `frame`. */
function maskHalf(frame: Pt[], m: Mask): Pt {
  return [(m.width * Math.hypot(frame[1][0] - frame[0][0], frame[1][1] - frame[0][1])) / 2, (m.height * Math.hypot(frame[3][0] - frame[0][0], frame[3][1] - frame[0][1])) / 2];
}

/** The mask's edge over `frame`: a closed outline, or for a linear mask a line reaching past the layer. */
function maskOutline(frame: Pt[], m: Mask): Pt[] {
  const [hw, hh] = maskHalf(frame, m);
  if (m.kind === "linear") {
    const reach = Math.hypot(frame[2][0] - frame[0][0], frame[2][1] - frame[0][1]) * 2;
    return [maskPoint(frame, m, [-reach, 0]), maskPoint(frame, m, [reach, 0])];
  }
  if (m.kind === "rectangle") return [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]].map((p) => maskPoint(frame, m, p as Pt));
  return Array.from({ length: 64 }, (_, i) => maskPoint(frame, m, [hw * Math.cos((i * Math.PI) / 32), hh * Math.sin((i * Math.PI) / 32)]));
}

/** Whether the mask shows the layer at `p`, so a click where it hides the picture reaches the layer below. */
function inMask(p: Pt, frame: Pt[], m: Mask | null | undefined) {
  if (!m) return true;
  const [u, v] = alongQuad(frame, p);
  const [w, h] = [Math.hypot(frame[1][0] - frame[0][0], frame[1][1] - frame[0][1]), Math.hypot(frame[3][0] - frame[0][0], frame[3][1] - frame[0][1])];
  const [dx, dy] = [(u - 0.5 - m.x) * w, (v - 0.5 - m.y) * h];
  const r = (m.rotation * Math.PI) / 180;
  const [x, y] = [dx * Math.cos(r) + dy * Math.sin(r), dy * Math.cos(r) - dx * Math.sin(r)];
  const [hw, hh] = maskHalf(frame, m);
  const inside = m.kind === "linear" ? y <= 0 : m.kind === "rectangle" ? Math.abs(x) <= hw && Math.abs(y) <= hh : (x / Math.max(hw, 1e-6)) ** 2 + (y / Math.max(hh, 1e-6)) ** 2 <= 1;
  return inside !== !!m.invert;
}

function rotateAbout(p: Pt, c: Pt, deg: number): Pt {
  const r = (deg * Math.PI) / 180;
  const [dx, dy] = [p[0] - c[0], p[1] - c[1]];
  return [c[0] + dx * Math.cos(r) - dy * Math.sin(r), c[1] + dx * Math.sin(r) + dy * Math.cos(r)];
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
function snapBy(q: Pt[], vel: Pt[], size: Pt, tol: number, centre: boolean) {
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

/** The frame lines a point moved by the gesture sits on, where a guide shows. */
function guidesOf(q: Pt[], vel: Pt[], size: Pt, centre: boolean): Guides {
  const on = (a: 0 | 1) => frameLines(size, a).filter((line) => features(q, vel, a, centre).some((f) => f.rate !== 0 && Math.abs(f.at - line) < 0.01));
  return { x: on(0), y: on(1) };
}

/** Frame lines in canvas pixels: `x` vertical, `y` horizontal. */
interface Guides {
  x: number[];
  y: number[];
}

interface Gesture {
  mode: Mode;
  /** The edge bars stretch a shape instead of cropping: its size at the start, which they change. */
  shape: ShapeSize | null;
  clipId: string;
  base: Transform;
  /** How the layer's picture is mirrored in its box, which its crop follows. */
  flips: Flips;
  corners: Pt[];
  /** The whole layer before its crop. */
  frame: Pt[];
  start: Pt;
  key: string;
}

/** A shape's kind and a rounded rectangle's corner radius, for clicks. */
interface ShapeHit {
  kind: ShapeKind;
  radius: number;
}

/** A shape's width and height in canvas pixels before its scale. */
interface ShapeSize {
  width: number;
  height: number;
}

/**
 * The layers a selection box works on: the clips of the video at the playhead, or the texts of a cover.
 * Ids are `LayerBounds.clipId`.
 */
export interface LayerSource {
  /** The picture the layers sit on, in its own pixels. */
  canvas: { width: number; height: number };
  /** Where the layers are drawn now, bottom to top. */
  bounds: LayerBounds[];
  /** Where they are for a press: the clips ask the engine again, as the playhead may have moved. */
  current: () => Promise<LayerBounds[]>;
  /** Where they are once the gesture's last change is confirmed, so the box never jumps back. */
  settled: (last: Promise<unknown>) => Promise<LayerBounds[]>;
  onBounds: (bounds: LayerBounds[]) => void;
  selected: string | null;
  /** True when `id` is the one layer selected; a press on another layer selects it alone. */
  isOnlySelected: (id: string) => boolean;
  select: (id: string | null) => void;
  /** The layer's transform as the edit will change it, at the playhead for clips. */
  transform: (id: string) => Transform | null;
  /** A video or image mirrored in its box: its crop and mask stay on the same part of the picture. */
  flips?: (id: string) => Flips;
  change: (id: string, patch: Partial<Transform>, key: string) => Promise<unknown>;
  /** Videos and images crop; text does not. */
  croppable: (id: string) => boolean;
  /** A rectangle or an ellipse, whose edge bars stretch it; its size now. A line or an arrow has none: its corners
   * make it longer, keeping its thickness. */
  shape?: (id: string) => ShapeSize | null;
  /** Gives the shape a new size and moves it by `patch`, so the edge across from the dragged one stays put. */
  stretch?: (id: string, size: Partial<ShapeSize>, patch: Partial<Transform>, key: string) => Promise<unknown>;
  /** Corner radius as a share of half the shorter visible side, so a click beside a circle reaches the layer below. */
  radius: (id: string) => number;
  /** A shape: a click outside an ellipse's curve or a rounded rectangle's corners reaches the layer below, and a line or
   * an arrow thinner than a click on screen still catches one. */
  shapeHit?: (id: string) => ShapeHit | null;
  /** While the AI edits, a click still selects but nothing moves. */
  locked: () => boolean;
  /** The box hides, e.g. while the video plays. */
  hidden: boolean;
}

/**
 * Selection box over the preview frame: click selects the top-most layer under the pointer,
 * dragging moves it, corners scale it, the top handle rotates it (Shift snaps to 15°). On videos and
 * images the bars in the middle of each edge crop that edge; on shapes they stretch it, keeping its outline as wide.
 * Moving, scaling, cropping and stretching snap the box to the edges and middle of the frame.
 * Draws nothing while the engine reports no layer bounds.
 *
 * `bleed` is how far the visible preview area reaches past the frame on each side. The box may
 * extend past the frame; handles that would leave the visible area are pinned to its edge.
 */
export function LayerOverlay({ width, height, bleed }: { width: number; height: number; bleed: { x: number; y: number } }) {
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const revision = useEditor((s) => s.snap!.revision);
  const selection = useEditor((s) => s.selection);
  const playing = useEditor((s) => s.playing);
  // The box hides while playing, so the playhead only matters once paused.
  const timeUs = useEditor((s) => (s.playing ? null : s.timeUs));
  const [bounds, setBounds] = useState<LayerBounds[]>([]);
  // Re-rendered with the clip's content, so only the boolean is watched.
  const media = useEditor((s) => (selection.length === 1 ? findClip(s.snap!.project, selection[0])?.clip.content.type === "media" : false));

  useEffect(() => {
    if (timeUs === null) return;
    let alive = true;
    api
      .layerBounds(timeUs)
      .then((b) => alive && setBounds(b))
      .catch(() => alive && setBounds([]));
    return () => {
      alive = false;
    };
  }, [timeUs, revision]);

  const project = () => useEditor.getState().snap!.project;
  const source: LayerSource = {
    canvas,
    bounds,
    current: () => api.layerBounds(useEditor.getState().timeUs),
    settled: (last) => last.then(() => api.layerBounds(useEditor.getState().timeUs)),
    onBounds: setBounds,
    selected: selection.length === 1 ? selection[0] : null,
    isOnlySelected: (id) => {
      const sel = useEditor.getState().selection;
      return sel.length === 1 && sel[0] === id;
    },
    select: (id) => useEditor.getState().select(id ? [id] : []),
    transform: (id) => {
      const found = findClip(project(), id);
      return found ? transformAtPlayhead(found.clip, useEditor.getState().timeUs) : null;
    },
    flips: (id) => {
      const found = findClip(project(), id);
      return found ? flipsOf(found.clip) : NO_FLIPS;
    },
    // The store builds the edit from the latest confirmed clip, so a keyframe written earlier
    // in this gesture is updated, not duplicated, and other fields are never reverted.
    // On All captions a caption takes every caption of its track with it, as Position does; one with keyframes moves alone.
    change: (id, patch, key) => {
      const found = findClip(project(), id);
      const everyCaption = found && isCaptionTrack(found.track) && found.clip.keyframes.length === 0 && useStyleUi.getState().allCaptions;
      return everyCaption ? placeCaptions(patch, key, found.track.id) : setClipTransform(id, patch, key);
    },
    croppable: (id) => id === selection[0] && media,
    shape: (id) => {
      const c = findClip(project(), id)?.clip.content;
      return c?.type === "shape" && !isLine(c.kind) ? { width: c.style.width, height: c.style.height } : null;
    },
    stretch: (id, size, patch, key) => {
      const timeUs = useEditor.getState().timeUs;
      return editClip(
        id,
        (c, _track, project) => (c.content.type === "shape" ? [{ type: "updateClip", clipId: c.id, shapeStyle: { ...c.content.style, ...size } }, transformEdit(c, project, timeUs, patch)] : null),
        key,
      );
    },
    radius: (id) => shapeRadius(project(), id),
    shapeHit: (id) => {
      const c = findClip(project(), id)?.clip.content;
      return c?.type === "shape" ? { kind: c.kind, radius: c.style.radius ?? 0 } : null;
    },
    locked: () => !!useEditor.getState().aiRun,
    hidden: playing,
  };
  return <LayerBox width={width} height={height} bleed={bleed} source={source} />;
}

/** The layer's mask where its box shows it, after the picture's flip. */
function shownMask(source: LayerSource, id: string) {
  const mask = source.transform(id)?.mask;
  return mask && flipMask(mask, source.flips?.(id) ?? NO_FLIPS);
}

/** The selection box and its gestures over any picture of layers; see `LayerOverlay`. */
export function LayerBox({ width, height, bleed, source }: { width: number; height: number; bleed: { x: number; y: number }; source: LayerSource }) {
  const { canvas, bounds } = source;
  const locked = useAiLocked();
  const ref = useRef<HTMLDivElement>(null);
  const [live, setLive] = useState<{ corners: Pt[]; frame?: Pt[]; guides: Guides } | null>(null);
  // Ends the running gesture's window listeners and frame request; also called on unmount.
  const stop = useRef<(() => void) | null>(null);
  // The gesture outlives renders; it reads the source as it is now.
  const src = useRef(source);
  src.current = source;
  const k = width / canvas.width;

  useEffect(() => () => stop.current?.(), []);

  const toCanvas = (x: number, y: number): Pt => {
    const r = ref.current!.getBoundingClientRect();
    return [(x - r.left) / k, (y - r.top) / k];
  };

  /** Changed transform fields, box and guides for the pointer at `p` during gesture `g`. */
  const solve = (g: Gesture, p: Pt, shift: boolean): { patch: Partial<Transform>; size?: Partial<ShapeSize>; corners: Pt[]; guides: Guides } => {
    // The layer scales and turns about the centre of the whole picture, which a crop moves off the box's centre.
    const pivot = centreOf(g.frame);
    const size: Pt = [canvas.width, canvas.height];
    // A click that shakes a pixel does not snap the layer away.
    const tol = Math.hypot(p[0] - g.start[0], p[1] - g.start[1]) * k < SNAP_SCREEN_PX ? 0 : SNAP_SCREEN_PX / k;
    const t = { ...g.base };
    let corners = g.corners;
    // How far each corner moves per unit of the gesture; a rotation does not snap.
    const each = (v: Pt) => g.corners.map(() => v);
    let vel = each([0, 0]);
    if (g.mode === "move") {
      const shifted = (dx: number, dy: number) => g.corners.map(([x, y]): Pt => [x + dx, y + dy]);
      let dx = p[0] - g.start[0];
      let dy = p[1] - g.start[1];
      dx += snapBy(shifted(dx, dy), each([1, 0]), size, tol, true);
      dy += snapBy(shifted(dx, dy), each([0, 1]), size, tol, true);
      t.x = g.base.x + dx / canvas.width;
      t.y = g.base.y + dy / canvas.height;
      corners = shifted(dx, dy);
      vel = each([1, 1]);
    } else if (g.mode === "scale") {
      const scaled = (ratio: number) => g.corners.map(([x, y]): Pt => [pivot[0] + (x - pivot[0]) * ratio, pivot[1] + (y - pivot[1]) * ratio]);
      vel = g.corners.map(([x, y]): Pt => [x - pivot[0], y - pivot[1]]);
      let ratio = Math.hypot(p[0] - pivot[0], p[1] - pivot[1]) / Math.max(1, Math.hypot(g.start[0] - pivot[0], g.start[1] - pivot[1]));
      ratio += snapBy(scaled(ratio), vel, size, tol, false);
      t.scale = Math.max(0.1, Math.min(10, g.base.scale * ratio));
      corners = scaled(t.scale / g.base.scale);
    } else if (g.mode === "rotate") {
      let rot = g.base.rotation + angleOf(pivot, p) - angleOf(pivot, g.start);
      rot = ((((rot + 180) % 360) + 360) % 360) - 180;
      if (shift) rot = Math.round(rot / 15) * 15;
      t.rotation = Math.round(rot * 10) / 10;
      corners = g.corners.map((q) => rotateAbout(q, pivot, t.rotation - g.base.rotation));
    } else if (g.shape) {
      // The dragged visible edge follows the pointer along the shape's own axis and the visible edge across from it
      // stays put. The whole shape grows by `f`, its crop keeping its shares, so it moves by `shift` of its old size.
      const edge = g.mode as Edge;
      const across = edge === "left" || edge === "right";
      const [[u, v], [u0, v0]] = [alongQuad(g.frame, p), alongQuad(g.frame, g.start)];
      const sign = edge === "right" || edge === "bottom" ? 1 : -1;
      const axis: Pt = across ? [g.frame[1][0] - g.frame[0][0], g.frame[1][1] - g.frame[0][1]] : [g.frame[3][0] - g.frame[0][0], g.frame[3][1] - g.frame[0][1]];
      const crop = g.base.crop ?? NO_CROP;
      const [near, far] = across ? [crop.left, crop.right] : [crop.top, crop.bottom];
      const shown = Math.max(1e-6, 1 - near - far);
      const anchor = sign > 0 ? near : far;
      const shift = (f: number) => sign * (f - 1) * (0.5 - anchor);
      // Corners on the axis's start side and on its end side move by the shift less and plus half the growth.
      const end = across ? [1, 2] : [2, 3];
      const stretched = (f: number) => g.frame.map(([x, y], i): Pt => {
        const by = shift(f) + ((end.includes(i) ? 1 : -1) * (f - 1)) / 2;
        return [x + by * axis[0], y + by * axis[1]];
      });
      const { from, to } = EDGE_CORNERS.find((e) => e.edge === edge)!;
      vel = g.corners.map((_, i): Pt => (i === from || i === to ? [sign * shown * axis[0], sign * shown * axis[1]] : [0, 0]));
      let f = 1 + (sign * (across ? u - u0 : v - v0)) / shown;
      f += snapBy(cropQuad(stretched(f), crop), vel, size, tol, false);
      // From one canvas pixel, whatever the scale, to the longest side the engine keeps, in whole pixels.
      const base = across ? g.shape.width : g.shape.height;
      const most = LIMITS.maxShapeSide * Math.min(canvas.width, canvas.height);
      const length = Math.max(1, Math.min(most, Math.round(base * f)));
      f = length / base;
      t.x = g.base.x + (shift(f) * axis[0]) / canvas.width;
      t.y = g.base.y + (shift(f) * axis[1]) / canvas.height;
      corners = cropQuad(stretched(f), crop);
      return { patch: { x: t.x, y: t.y }, size: across ? { width: length } : { height: length }, corners, guides: guidesOf(corners, vel, size, false) };
    } else {
      // The dragged edge moves as far as the pointer, which may have grabbed a bar pinned to the edge of
      // the preview area; the picture itself stays put.
      const [[u, v], [u0, v0]] = [alongQuad(g.frame, p), alongQuad(g.frame, g.start)];
      const crop = flipCrop(g.base.crop ?? NO_CROP, g.flips);
      const at = { left: crop.left + u - u0, right: crop.right - u + u0, top: crop.top + v - v0, bottom: crop.bottom - v + v0 }[g.mode];
      const { from, to } = EDGE_CORNERS.find((e) => e.edge === g.mode)!;
      const [a, b] = g.mode === "left" || g.mode === "right" ? [g.frame[0], g.frame[1]] : [g.frame[0], g.frame[3]];
      const sign = g.mode === "left" || g.mode === "top" ? 1 : -1;
      vel = g.corners.map((_, i): Pt => (i === from || i === to ? [sign * (b[0] - a[0]), sign * (b[1] - a[1])] : [0, 0]));
      const by = snapBy(cropQuad(g.frame, { ...crop, [g.mode]: at }), vel, size, tol, false);
      // A snapped edge keeps its exact place; otherwise the crop stays a tidy number.
      const shown = withEdge(crop, g.mode, by ? at + by : Math.round(at * 1000) / 1000);
      t.crop = flipCrop(shown, g.flips);
      corners = cropQuad(g.frame, shown);
    }
    const patch = g.mode === "move" ? { x: t.x, y: t.y } : g.mode === "scale" ? { scale: t.scale } : g.mode === "rotate" ? { rotation: t.rotation } : { crop: t.crop };
    return { patch, corners, guides: guidesOf(corners, vel, size, g.mode === "move") };
  };

  const run = (g: Gesture, initial: { x: number; y: number; shift: boolean }) => {
    stop.current?.();
    let latest = initial;
    let raf = 0;
    let lastEdit: Promise<unknown> | null = null;
    const apply = () => {
      raf = 0;
      if (!ref.current) return;
      const { patch, size, corners, guides } = solve(g, toCanvas(latest.x, latest.y), latest.shift);
      // While cropping, a dashed outline shows the whole layer.
      setLive({ corners, frame: g.mode in NO_CROP && !g.shape ? g.frame : undefined, guides });
      lastEdit = size && src.current.stretch ? src.current.stretch(g.clipId, size, patch, g.key) : src.current.change(g.clipId, patch, g.key);
    };
    const halt = () => {
      cancelAnimationFrame(raf);
      raf = 0;
      stop.current = null;
    };
    const settle = () => {
      if (!lastEdit) return setLive(null);
      setLive((l) => l && { ...l, guides: { x: [], y: [] } });
      // Keep the live box until the engine reports where the layer ended up, so it never jumps back.
      src.current
        .settled(lastEdit)
        .then((b) => ref.current && src.current.onBounds(b))
        .catch(() => undefined)
        .finally(() => ref.current && setLive(null));
    };
    const unfollow = followPointer({
      move: (e) => {
        latest = { x: e.clientX, y: e.clientY, shift: e.shiftKey };
        if (!raf) raf = requestAnimationFrame(apply);
      },
      up: () => {
        const pending = raf !== 0;
        halt();
        if (pending) apply();
        settle();
      },
      // The system took the pointer (e.g. a touch turned into a scroll): keep what was applied.
      cancel: () => {
        halt();
        settle();
      },
    });
    stop.current = () => {
      unfollow();
      halt();
    };
  };

  const begin = (mode: Mode, b: LayerBounds, e: { clientX: number; clientY: number }) => {
    const base = src.current.transform(b.clipId);
    if (!base) return null;
    const shape = mode in NO_CROP ? (src.current.shape?.(b.clipId) ?? null) : null;
    const flips = src.current.flips?.(b.clipId) ?? NO_FLIPS;
    return { mode, shape, clipId: b.clipId, corners: b.corners as Pt[], frame: b.frame as Pt[], base, flips, start: toCanvas(e.clientX, e.clientY), key: `preview:${b.clipId}:${Date.now()}` };
  };

  // Moves that arrive while the bounds request is in flight are replayed once it resolves.
  const onPointerDown = async (e: React.PointerEvent) => {
    if (e.button !== 0 || source.hidden) return;
    const down = { clientX: e.clientX, clientY: e.clientY };
    let latest = { x: e.clientX, y: e.clientY, shift: e.shiftKey };
    let released = false;
    const release = () => (released = true);
    stop.current?.();
    const unfollow = followPointer({ move: (ev) => (latest = { x: ev.clientX, y: ev.clientY, shift: ev.shiftKey }), up: release, cancel: release });
    const detach = () => {
      unfollow();
      stop.current = null;
    };
    stop.current = detach;
    let list: LayerBounds[] = [];
    try {
      list = await src.current.current();
    } catch {
      /* no bounds: nothing to select */
    }
    // Unmounted or replaced by another gesture while waiting.
    if (stop.current !== detach) return;
    detach();
    if (!ref.current) return;
    const at = src.current;
    at.onBounds(list);
    if (list.length === 0) return;
    const p = toCanvas(down.clientX, down.clientY);
    const hit = [...list]
      .reverse()
      .find((b) => {
        const shape = at.shapeHit?.(b.clipId);
        const box = shape && isLine(shape.kind) ? widened(b.corners as Pt[], MIN_HIT / k) : (b.corners as Pt[]);
        return (
          inQuad(p, box) &&
          inRounded(p, b.corners as Pt[], at.radius(b.clipId)) &&
          inMask(p, b.frame as Pt[], shownMask(at, b.clipId)) &&
          inShape(p, b.frame as Pt[], shape)
        );
      });
    if (!hit) {
      at.select(null);
      return;
    }
    if (!at.isOnlySelected(hit.clipId)) at.select(hit.clipId);
    // While the AI edits, a click still selects but nothing moves.
    if (released || at.locked()) return;
    const g = begin("move", hit, down);
    if (g) run(g, latest);
  };

  const onHandle = (mode: Mode, b: LayerBounds) => (e: React.PointerEvent) => {
    if (e.button !== 0 || src.current.locked()) return;
    e.stopPropagation();
    const g = begin(mode, b, e);
    if (g) run(g, { x: e.clientX, y: e.clientY, shift: e.shiftKey });
  };

  const selected = source.selected === null ? undefined : bounds.find((b) => b.clipId === source.selected);
  const corners = live?.corners ?? (selected?.corners as Pt[] | undefined);
  const screen = corners?.map(([x, y]) => [x * k, y * k] as Pt);
  const croppable = !!selected && source.croppable(selected.clipId);
  const shape = selected && selected.clipId === source.selected ? (source.shape?.(selected.clipId) ?? null) : null;
  // The mask's edge, dashed, while the box shows the layer where the engine put it.
  const mask = selected && !live ? shownMask(source, selected.clipId) : null;
  const maskEdge = mask && selected ? maskOutline(selected.frame as Pt[], mask).map(([x, y]) => `${x * k},${y * k}`).join(" ") : null;
  const frameClip = selected ? (selected.frame as Pt[]).map(([x, y]) => `${x * k},${y * k}`).join(" ") : "";
  // Visible preview area in overlay coordinates; the preview clips everything outside it.
  const pad = HANDLE / 2 + 1;
  const visible = (p: Pt) => p[0] >= -bleed.x + pad && p[0] <= width + bleed.x - pad && p[1] >= -bleed.y + pad && p[1] <= height + bleed.y - pad;
  const pin = (p: Pt): Pt => [
    Math.max(-bleed.x + pad, Math.min(width + bleed.x - pad, p[0])),
    Math.max(-bleed.y + pad, Math.min(height + bleed.y - pad, p[1])),
  ];
  // Rotation handle sits above the middle of the top edge, along the box's own "up". When that
  // would leave the visible area (a layer filling the canvas), it moves just inside the edge
  // instead, and as a last resort it is pinned to the edge like the corner handles.
  const top = screen && ([(screen[0][0] + screen[1][0]) / 2, (screen[0][1] + screen[1][1]) / 2] as Pt);
  const c = screen && centreOf(screen);
  const up =
    top &&
    c &&
    (() => {
      const len = Math.hypot(top[0] - c[0], top[1] - c[1]) || 1;
      const dir: Pt = [(top[0] - c[0]) / len, (top[1] - c[1]) / len];
      const out: Pt = [top[0] + dir[0] * ROTATE_GAP, top[1] + dir[1] * ROTATE_GAP];
      if (visible(out)) return out;
      // Inside a small box the handle would cover the picture and catch the press meant to move it.
      if (2 * len < 3 * ROTATE_GAP) return pin(out);
      const inside: Pt = [top[0] - dir[0] * ROTATE_GAP, top[1] - dir[1] * ROTATE_GAP];
      return visible(inside) ? inside : pin(inside);
    })();
  const guide = "pointer-events-none absolute bg-warn shadow-[0_0_0_1px_rgba(0,0,0,0.55)]";

  return (
    <div ref={ref} className="absolute inset-0" style={{ cursor: selected && !locked ? "move" : "default" }} onPointerDown={onPointerDown} data-testid="layer-overlay">
      {screen && selected && !source.hidden && top && up && (
        <>
          <svg className="pointer-events-none absolute inset-0 overflow-visible" width={width} height={height}>
            {live?.frame && (
              <polygon points={live.frame.map(([x, y]) => `${x * k},${y * k}`).join(" ")} fill="none" stroke="var(--color-fg)" strokeOpacity={0.6} strokeWidth={1} strokeDasharray="4 4" />
            )}
            {maskEdge && mask && (
              <>
                <clipPath id={`mask-frame-${selected.clipId}`}>
                  <polygon points={frameClip} />
                </clipPath>
                {mask.kind === "linear" ? (
                  <polyline data-mask-edge={mask.kind} points={maskEdge} clipPath={`url(#mask-frame-${selected.clipId})`} fill="none" stroke="var(--color-fg)" strokeOpacity={0.8} strokeWidth={1} strokeDasharray="5 4" />
                ) : (
                  <polygon data-mask-edge={mask.kind} points={maskEdge} fill="none" stroke="var(--color-fg)" strokeOpacity={0.8} strokeWidth={1} strokeDasharray="5 4" />
                )}
              </>
            )}
            <polygon points={screen.map((p) => p.join(",")).join(" ")} fill="none" stroke="var(--color-fg)" strokeOpacity={0.9} strokeWidth={1} />
            <line x1={top[0]} y1={top[1]} x2={up[0]} y2={up[1]} stroke="var(--color-fg)" strokeOpacity={0.72} strokeWidth={1} />
          </svg>
          {/* Over the box's outline, which would hide a guide on the frame's edge. */}
          {live?.guides.x.map((x) => <div key={`x${x}`} data-guide="x" className={`${guide} inset-y-0 w-px`} style={{ left: Math.min(width - 1, Math.max(0, x * k - 0.5)) }} />)}
          {live?.guides.y.map((y) => <div key={`y${y}`} data-guide="y" className={`${guide} inset-x-0 h-px`} style={{ top: Math.min(height - 1, Math.max(0, y * k - 0.5)) }} />)}
          {!locked && screen.map(pin).map(([x, y], i) => (
            <div
              key={i}
              role="presentation"
              data-handle="scale"
              onPointerDown={onHandle("scale", selected)}
              className="absolute rounded-[2px] border border-black/[.67] bg-fg"
              style={{ left: x - HANDLE / 2, top: y - HANDLE / 2, width: HANDLE, height: HANDLE, cursor: i % 2 === 0 ? "nwse-resize" : "nesw-resize" }}
            />
          ))}
          {!locked &&
            (croppable || shape) &&
            EDGE_CORNERS.map(({ edge, from, to }) => {
              // On a short edge the bar would cover the corner handles; the inspector still crops or sizes it.
              if (Math.hypot(screen[to][0] - screen[from][0], screen[to][1] - screen[from][1]) < CROP_BAR + 2 * HANDLE + 8) return null;
              const [x, y] = pin([(screen[from][0] + screen[to][0]) / 2, (screen[from][1] + screen[to][1]) / 2]);
              const angle = angleOf(screen[from], screen[to]);
              return (
                <div
                  key={edge}
                  role="presentation"
                  title={shape ? `Drag to stretch the ${edge} edge` : `Drag to crop the ${edge} edge`}
                  data-handle={`${shape ? "stretch" : "crop"}-${edge}`}
                  onPointerDown={onHandle(edge, selected)}
                  className="absolute rounded-full border border-black/60 bg-fg"
                  style={{
                    left: x - CROP_BAR / 2,
                    top: y - 2.5,
                    width: CROP_BAR,
                    height: 5,
                    transform: `rotate(${angle}deg)`,
                    cursor: edge === "left" || edge === "right" ? "ew-resize" : "ns-resize",
                  }}
                />
              );
            })}
          {!locked && <div
            role="presentation"
            title="Rotate (Shift snaps to 15°)"
            data-handle="rotate"
            onPointerDown={onHandle("rotate", selected)}
            className="absolute rounded-full border border-black/60 bg-fg"
            style={{ left: up[0] - 5.5, top: up[1] - 5.5, width: 11, height: 11, cursor: "grab" }}
          />}
        </>
      )}
    </div>
  );
}
