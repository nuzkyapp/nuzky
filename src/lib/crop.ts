import { flipCrop, flipTransform, flipsOf, type Flips } from "./flip";
import type { Pt } from "./hit";
import { ownTransform, transformAtPlayhead, transformEdits } from "./keyframes";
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
 * canvas edge, as the layer is at `at`, stays where it was. A picture in picture in a corner stays in the corner; a
 * centred layer stays centred.
 */
function circleCrop(t: Transform, at: Transform, asset: Asset, canvas: Canvas): Transform {
  const crop = t.crop ?? NO_CROP;
  const square = squareCrop(crop, asset);
  const fit = Math.min(canvas.width / asset.width, canvas.height / asset.height);
  const [w, h] = [asset.width * fit * t.scale, asset.height * fit * t.scale];
  const side = (v: number) => (v > 0.01 ? 1 : v < -0.01 ? -1 : 0);
  const dx = side(at.x) > 0 ? (square.right - crop.right) * w : side(at.x) < 0 ? (crop.left - square.left) * w : 0;
  const dy = side(at.y) > 0 ? (square.bottom - crop.bottom) * h : side(at.y) < 0 ? (crop.top - square.top) * h : 0;
  const r = (t.rotation * Math.PI) / 180;
  return { ...t, crop: square, x: t.x + (dx * Math.cos(r) - dy * Math.sin(r)) / canvas.width, y: t.y + (dx * Math.sin(r) + dy * Math.cos(r)) / canvas.height };
}

/** The edits that give a picture these corners; a circle crops the longer side in the same step, in every keyframe, and
 * goes to the side of the canvas the picture is nearer to at `timeUs`. */
export function cornerEdits(clip: Clip, project: Project, timeUs: number, corners: Corners): EditCmd[] | null {
  const c = clip.content;
  if (c.type !== "media") return null;
  const radius = corners === "circle" ? 1 : corners === "rounded" ? ROUNDED : 0;
  const shape = { ...NO_SHAPE, ...c.shape, radius };
  const asset = project.assets.find((a) => a.id === c.assetId);
  if (corners !== "circle" || !asset) return [{ type: "updateClip", clipId: clip.id, shape }];
  const [at, flips] = [transformAtPlayhead(clip, timeUs), flipsOf(clip)];
  return transformEdits(clip, (t) => flipTransform(circleCrop(flipTransform(t, flips), at, asset, project.canvas), flips), shape);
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
export const uncropEdits = (clip: Clip, shape?: Shape) => transformEdits(clip, (t) => ({ ...t, crop: null }), shape);

/** The shape a crop chosen in the preview keeps: any, the whole picture's, or width to height. */
export type CropRatio = "free" | "original" | "9:16" | "16:9" | "1:1" | "4:5";

export const CROP_RATIOS: { id: CropRatio; label: string; title: string }[] = [
  { id: "free", label: "Free", title: "Any shape; hold Shift while dragging to keep the one it has" },
  { id: "original", label: "Original", title: "The shape of the whole picture" },
  { id: "9:16", label: "9:16", title: "Vertical, as Reels and TikTok" },
  { id: "16:9", label: "16:9", title: "Wide, as YouTube" },
  { id: "1:1", label: "1:1", title: "Square" },
  { id: "4:5", label: "4:5", title: "Vertical, as an Instagram post" },
];

/** Quarter turns clockwise nearest to a rotation in degrees, 0 to 3. */
export const turnsOf = (rotation: number) => ((Math.round(rotation / 90) % 4) + 4) % 4;

/** The picture's width and height once turned by quarter turns. */
export const turnedSize = (asset: Pick<Asset, "width" | "height">, turns: number): Pt => (turns % 2 === 1 ? [asset.height, asset.width] : [asset.width, asset.height]);

/** The crop of a picture turned clockwise by quarter turns, on the sides where they show then. */
function turnCrop(crop: Crop, turns: number): Crop {
  let c = crop;
  for (let i = 0; i < turns; i++) c = { left: c.bottom, top: c.left, right: c.top, bottom: c.right };
  return c;
}

/** The crop on the sides where the flipped and turned picture shows it. */
export const seenCrop = (crop: Crop, flips: Flips, turns: number) => turnCrop(flipCrop(crop, flips), turns);

/** The crop of the picture as recorded from the one seen; undoes `seenCrop`. */
export const recordedCrop = (seen: Crop, flips: Flips, turns: number) => flipCrop(turnCrop(seen, (4 - turns) % 4), flips);

/** A crop's width over its height, both as shares of the turned picture, that gives it the ratio; null for any. */
export function shareRatio(ratio: CropRatio, asset: Asset, turns: number): number | null {
  if (ratio === "free") return null;
  if (ratio === "original") return 1;
  const [w, h] = turnedSize(asset, turns);
  const [across, down] = ratio.split(":").map(Number);
  return ((across / down) * h) / w;
}

/** The ratio the crop has within half a percent; Free for any other and for the whole picture. */
export function ratioOf(seen: Crop, asset: Asset, turns: number): CropRatio {
  if (!cuts(seen)) return "free";
  const share = (1 - seen.left - seen.right) / (1 - seen.top - seen.bottom);
  return CROP_RATIOS.find(({ id }) => Math.abs(share / (shareRatio(id, asset, turns) ?? Infinity) - 1) < 0.005)?.id ?? "free";
}

const clamp = (v: number, low: number, high: number) => Math.max(low, Math.min(high, v));
/** Without the noise of adding shares up, which would leave a hair cut off a side at the picture's edge. */
const tidy = (v: number) => Math.max(0, Math.round(v * 1e7) / 1e7);
const boxed = (left: number, top: number, w: number, h: number): Crop => ({ left: tidy(left), top: tidy(top), right: tidy(1 - left - w), bottom: tidy(1 - top - h) });
const middleOf = (c: Crop): Pt => [(1 + c.left - c.right) / 2, (1 + c.top - c.bottom) / 2];
/** A crop of this size about `middle`, moved inside the picture. */
const around = ([x, y]: Pt, w: number, h: number) => boxed(clamp(x - w / 2, 0, 1 - w), clamp(y - h / 2, 0, 1 - h), w, h);

/** The largest crop whose width is `share` of its height, as near the middle of `crop` as it fits. */
export function ratioCrop(crop: Crop, share: number): Crop {
  const w = Math.min(1, share);
  return around(middleOf(crop), w, w / share);
}

/** The crop made `factor` as large about its middle, keeping its shape. */
export function resizeCrop(crop: Crop, factor: number): Crop {
  const [w, h] = [1 - crop.left - crop.right, 1 - crop.top - crop.bottom];
  const most = Math.min(1 / w, 1 / h);
  const f = clamp(factor, Math.min(1, Math.max(MIN_VISIBLE / w, MIN_VISIBLE / h)), most);
  return around(middleOf(crop), w * f, h * f);
}

/** What of a crop is dragged: -1 its left or top side, 1 its right or bottom one, 0 neither; [0, 0] moves it whole. */
export type CropGrip = [-1 | 0 | 1, -1 | 0 | 1];

/**
 * The crop with `grip` dragged by `by`, in shares of the picture. The sides across from the grip stay put, and with
 * `share`, its width over its height, it keeps that shape. A moved crop settles in the middle within `snap`.
 */
export function dragCrop(crop: Crop, [x, y]: CropGrip, [dx, dy]: Pt, snap: Pt, share: number | null): Crop {
  const [w0, h0] = [1 - crop.left - crop.right, 1 - crop.top - crop.bottom];
  const [cx, cy] = middleOf(crop);
  if (x === 0 && y === 0) {
    const to: Pt = [cx + dx, cy + dy];
    return around([Math.abs(to[0] - 0.5) < snap[0] ? 0.5 : to[0], Math.abs(to[1] - 0.5) < snap[1] ? 0.5 : to[1]], w0, h0);
  }
  const roomX = x > 0 ? 1 - crop.left : x < 0 ? 1 - crop.right : 1;
  const roomY = y > 0 ? 1 - crop.top : y < 0 ? 1 - crop.bottom : 1;
  let [w, h] = [w0 + x * dx, h0 + y * dy];
  if (share === null) [w, h] = [clamp(w, Math.min(MIN_VISIBLE, roomX), roomX), clamp(h, Math.min(MIN_VISIBLE, roomY), roomY)];
  else {
    const most = Math.min(roomX, roomY * share);
    w = clamp(x && y ? (w + h * share) / 2 : x ? w : h * share, Math.min(most, Math.max(MIN_VISIBLE, MIN_VISIBLE * share)), most);
    h = w / share;
  }
  const left = x > 0 ? crop.left : x < 0 ? 1 - crop.right - w : clamp(cx - w / 2, 0, 1 - w);
  const top = y > 0 ? crop.top : y < 0 ? 1 - crop.bottom - h : clamp(cy - h / 2, 0, 1 - h);
  return boxed(left, top, w, h);
}

const sameCrop = (a: Crop | null | undefined, b: Crop | null | undefined) => EDGES.every(({ key }) => Math.abs((a ?? NO_CROP)[key] - (b ?? NO_CROP)[key]) < 1e-6);

/** Whether the clip shows this crop at `timeUs` already. */
export const cropAt = (clip: Clip, timeUs: number, crop: Crop) => sameCrop(transformAtPlayhead(clip, timeUs).crop, crop);

/**
 * The edits that give a picture this crop: in every keyframe while they all have the same one, so a zoom or a move
 * goes on inside it, and only at `timeUs` when the crop itself changes between them.
 */
export function cropEdits(clip: Clip, project: Project, timeUs: number, chosen: Crop): EditCmd[] {
  const crop = cuts(chosen) ? chosen : null;
  const moves = clip.keyframes.some((k) => !sameCrop(k.transform.crop, clip.keyframes[0].transform.crop));
  return moves ? [transformEdit(clip, project, timeUs, { crop })] : transformEdits(clip, (t) => ({ ...t, crop }));
}
