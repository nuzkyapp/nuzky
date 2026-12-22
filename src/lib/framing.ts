import { alongQuad, type Pt } from "./hit";
import { NO_CROP } from "./presets";
import type { Asset, Canvas, LayerBounds, Project, Transform } from "./types";

// How a picture fills the frame and is kept on something in it: Fit and Fill, Reframe and Follow, for the desktop and
// the phone.

/** The scale at which the picture covers the whole canvas instead of fitting inside it. */
export function fillScale(asset: Asset | undefined, canvas: { width: number; height: number }) {
  if (!asset || asset.width <= 0 || asset.height <= 0) return 1;
  const [x, y] = [canvas.width / asset.width, canvas.height / asset.height];
  return Math.round((Math.max(x, y) / Math.min(x, y)) * 1000) / 1000;
}

/** Whether the picture fits or fills the frame, centred; null for any other framing. */
export function framingOf(t: Pick<Transform, "x" | "y" | "scale">, fill: number): "fit" | "fill" | null {
  if (Math.abs(t.x) >= 1e-4 || Math.abs(t.y) >= 1e-4) return null;
  return Math.abs(t.scale - 1) < 1e-4 ? "fit" : Math.abs(t.scale - fill) < 1e-4 ? "fill" : null;
}

/** The video and image clips among `ids` that a layout places: layer copies keep the framing they were given. */
export function picturedClips(project: Project, ids: string[]): string[] {
  return project.tracks
    .filter((t) => t.kind === "video")
    .flatMap((t) => t.clips)
    .filter((c) => c.content.type === "media" && !c.layer && ids.includes(c.id))
    .map((c) => c.id);
}

/** What a reframe did: how many clips it placed and in how many it saw no face, which it centred. */
export function reframedText({ followed, centred }: { followed: number; centred: number }) {
  const clips = followed + centred;
  if (clips === 1) return centred ? "Reframed 1 clip, which has no face" : "Reframed 1 clip";
  return `Reframed ${clips} clips${centred > 0 ? `, ${centred} of them without a face` : ""}`;
}

/** Why Follow can't move a picture that just fills the frame. */
export const NO_ROOM = "The picture just fills the frame, so it can't move. Change the Ratio or zoom in on the clip first.";

/**
 * Whether the picture, filling the frame at its zoom beyond filling it, can move to keep something in the frame, as
 * the engine places it (`Placement::has_room`).
 */
export function roomToFollow(asset: Asset, canvas: Canvas, t: Transform): boolean {
  const c = t.crop ?? NO_CROP;
  const shown = [1 - c.left - c.right, 1 - c.top - c.bottom];
  const fit = Math.min(canvas.width / Math.max(1, asset.width), canvas.height / Math.max(1, asset.height));
  const [w, h] = [asset.width * fit, asset.height * fit];
  const filling = Math.max(canvas.width / Math.max(w * shown[0], 1e-3), canvas.height / Math.max(h * shown[1], 1e-3));
  const scale = filling * Math.max(1, t.scale / filling);
  return w * scale * shown[0] - canvas.width > 1 || h * scale * shown[1] - canvas.height > 1;
}

/** The top-most video clip at `timeUs` that a layout places, which Follow can move; layer copies keep their framing. */
export function clipToFollow(project: Project, timeUs: number): string | null {
  const video = new Set(project.assets.filter((a) => a.kind === "video").map((a) => a.id));
  const clip = project.tracks
    .filter((t) => t.kind === "video" && !t.hidden)
    .flatMap((t) => t.clips)
    .filter((c) => c.content.type === "media" && video.has(c.content.assetId) && !c.layer)
    .findLast((c) => c.startUs <= timeUs && timeUs < c.startUs + c.durationUs);
  return clip?.id ?? null;
}

/** What a follow did, or that it changed nothing. */
export function followedText({ lostUs, revision }: { lostUs: number; revision: number | null }) {
  if (revision === null) return "Nothing to change: the picture already keeps it in the frame.";
  return lostUs >= 500_000 ? `Followed it · lost it for ${(lostUs / 1e6).toFixed(1)} s, held still there` : "Followed it through the clip";
}

/** Left, top, width and height. */
export type Box = [number, number, number, number];

/** The box in fractions of the clip's whole picture, whose quad on the canvas is `frame`, as the engine reads it. */
export function regionOf([x, y, w, h]: Box, frame: Pt[]): Box {
  const uv = ([[x, y], [x + w, y], [x + w, y + h], [x, y + h]] as Pt[]).map((p) => alongQuad(frame, p));
  const [u0, v0] = [Math.max(0, Math.min(...uv.map((p) => p[0]))), Math.max(0, Math.min(...uv.map((p) => p[1])))];
  const [u1, v1] = [Math.min(1, Math.max(...uv.map((p) => p[0]))), Math.min(1, Math.max(...uv.map((p) => p[1])))];
  return [u0, v0, u1 - u0, v1 - v0];
}

/** The box kept inside `area`, each side at least `min` (or the area's). */
export function insideArea([x, y, w, h]: Box, [ax, ay, aw, ah]: Box, min: number): Box {
  w = Math.min(Math.max(w, min), aw);
  h = Math.min(Math.max(h, min), ah);
  return [Math.min(Math.max(x, ax), ax + aw - w), Math.min(Math.max(y, ay), ay + ah - h), w, h];
}

/** The box between two points. */
export const spanning = (a: Pt, b: Pt): Box => [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1])];

/** The part of the canvas a layer shows, where a box to follow can go. */
export function shownArea({ corners }: LayerBounds, canvas: { width: number; height: number }): Box {
  const [xs, ys] = [corners.map((c) => c[0]), corners.map((c) => c[1])];
  const [left, top] = [Math.max(0, Math.min(...xs)), Math.max(0, Math.min(...ys))];
  const [right, bottom] = [Math.min(canvas.width, Math.max(...xs)), Math.min(canvas.height, Math.max(...ys))];
  return [left, top, Math.max(0, right - left), Math.max(0, bottom - top)];
}

/** The box to start with: a third of the shown picture's shorter side, in its middle. */
export function firstBox([x, y, w, h]: Box): Box {
  const side = Math.min(w, h) / 3;
  return [x + (w - side) / 2, y + (h - side) / 2, side, side];
}
