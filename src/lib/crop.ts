import { ownTransform } from "./keyframes";
import { NO_CROP, NO_SHAPE } from "./presets";
import { transformEdit } from "./project";
import type { Asset, Canvas, Clip, Crop, EditCmd, Project, Shape, Transform } from "./types";

// Cropping a picture and shaping its corners, for the desktop's inspector and preview and the phone's panels.

/** How a picture's corners look: square, rounded by some share, or a circle, which needs a square crop. */
export type Corners = "rectangle" | "rounded" | "circle";

export const EDGES: { key: keyof Crop; label: string }[] = [
  { key: "left", label: "Left" },
  { key: "right", label: "Right" },
  { key: "top", label: "Top" },
  { key: "bottom", label: "Bottom" },
];

/** Every edge keeps at least this much of the picture between it and the opposite one. */
const MIN_VISIBLE = 0.05;
/** The corners of a new picture in picture, so Rounded brings that look back. */
const ROUNDED = 0.15;

export const cornersOf = (radius: number): Corners => (radius <= 0 ? "rectangle" : radius >= 1 ? "circle" : "rounded");

/** The crop cut further on its longer side, around its centre, so what is left is square. */
export function squareCrop(crop: Crop, asset: Asset): Crop {
  const w = asset.width * (1 - crop.left - crop.right);
  const h = asset.height * (1 - crop.top - crop.bottom);
  if (w > h) {
    const cut = (w - h) / 2 / asset.width;
    return { ...crop, left: crop.left + cut, right: crop.right + cut };
  }
  const cut = (h - w) / 2 / asset.height;
  return { ...crop, top: crop.top + cut, bottom: crop.bottom + cut };
}

/**
 * Circle needs a square: the crop cut further on its longer side, and the layer moved so its side nearer the
 * canvas edge stays where it was. A picture in picture in a corner stays in the corner; a centred layer stays centred.
 */
function circleCrop(t: Transform, asset: Asset, canvas: Canvas): Partial<Transform> {
  const crop = t.crop ?? NO_CROP;
  const square = squareCrop(crop, asset);
  const fit = Math.min(canvas.width / asset.width, canvas.height / asset.height);
  const [w, h] = [asset.width * fit * t.scale, asset.height * fit * t.scale];
  const side = (v: number) => (v > 0.01 ? 1 : v < -0.01 ? -1 : 0);
  const dx = side(t.x) > 0 ? (square.right - crop.right) * w : side(t.x) < 0 ? (crop.left - square.left) * w : 0;
  const dy = side(t.y) > 0 ? (square.bottom - crop.bottom) * h : side(t.y) < 0 ? (crop.top - square.top) * h : 0;
  const r = (t.rotation * Math.PI) / 180;
  return { crop: square, x: t.x + (dx * Math.cos(r) - dy * Math.sin(r)) / canvas.width, y: t.y + (dx * Math.sin(r) + dy * Math.cos(r)) / canvas.height };
}

/** The edits that give a picture these corners; a circle crops the longer side at `timeUs` in the same step. */
export function cornerEdits(clip: Clip, project: Project, timeUs: number, corners: Corners): EditCmd[] | null {
  const c = clip.content;
  if (c.type !== "media") return null;
  const radius = corners === "circle" ? 1 : corners === "rounded" ? ROUNDED : 0;
  const cmds: EditCmd[] = [{ type: "updateClip", clipId: clip.id, shape: { ...NO_SHAPE, ...c.shape, radius } }];
  const asset = project.assets.find((a) => a.id === c.assetId);
  if (corners === "circle" && asset) cmds.push(transformEdit(clip, project, timeUs, (t) => circleCrop(t, asset, project.canvas)));
  return cmds;
}

/** Sets one edge, keeping a strip of the picture between it and the opposite edge. */
export function withEdge(crop: Crop, edge: keyof Crop, value: number): Crop {
  const opposite = { left: "right", right: "left", top: "bottom", bottom: "top" } as const;
  return { ...crop, [edge]: Math.max(0, Math.min(1 - MIN_VISIBLE - crop[opposite[edge]], value)) };
}

const cuts = (crop: Crop | null | undefined) => !!crop && Object.values(crop).some((v) => v > 0);

/** Whether a crop cuts anything of the clip, in its own transform when it has no keyframes or in one of them. */
export const isCropped = (clip: Clip) => (clip.keyframes.length > 0 ? clip.keyframes.some((k) => cuts(k.transform.crop)) : cuts(ownTransform(clip).crop));

/** The edits that show the whole picture again, in every keyframe too, with `shape` as its edge when given. */
export function uncropEdits(clip: Clip, shape?: Shape): EditCmd[] {
  const whole = (t: Transform): Transform => ({ ...t, crop: null });
  const cmds: EditCmd[] = [{ type: "updateClip", clipId: clip.id, transform: whole(ownTransform(clip)), ...(shape ? { shape } : {}) }];
  if (clip.keyframes.length > 0) cmds.push({ type: "setKeyframes", clipId: clip.id, keyframes: clip.keyframes.map((k) => ({ ...k, transform: whole(k.transform) })) });
  return cmds;
}
