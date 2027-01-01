import type { Pt } from "./hit";
import { masksOf, withMasks } from "./keyframes";
import type { Clip, Crop, EditCmd, Mask, Track, Transform } from "./types";

/** A clip's picture mirrored left to right, then top to bottom, inside its box, as the engine's `Clip::flips`. */
export type Flips = [boolean, boolean];

export const NO_FLIPS: Flips = [false, false];

export type FlipAxis = "horizontal" | "vertical";

export function flipsOf(clip: Clip): Flips {
  const c = clip.content;
  return c.type === "media" ? [!!c.flipHorizontal, !!c.flipVertical] : NO_FLIPS;
}

/** A video or image: media on a video track, which only takes pictures. */
export const flippable = ({ clip, track }: { clip: Clip; track: Track }) => track.kind === "video" && clip.content.type === "media";

/** The edits that mirror the videos and images `clips`; when every one of them already is, they flip them back. */
export function flipEdits(clips: Clip[], axis: FlipAxis): EditCmd[] {
  const on = !clips.every((clip) => flipsOf(clip)[axis === "horizontal" ? 0 : 1]);
  return clips.map((clip): EditCmd => (axis === "horizontal" ? { type: "updateClip", clipId: clip.id, flipHorizontal: on } : { type: "updateClip", clipId: clip.id, flipVertical: on }));
}

/**
 * The crop where the clip's box shows it, as the engine's `Crop::flipped`: it stays on the same part of the picture, so
 * a left-right flip shows the cut left edge on the right. Applied twice it gives the crop back.
 */
export function flipCrop(crop: Crop, [horizontal, vertical]: Flips): Crop {
  return {
    left: horizontal ? crop.right : crop.left,
    right: horizontal ? crop.left : crop.right,
    top: vertical ? crop.bottom : crop.top,
    bottom: vertical ? crop.top : crop.bottom,
  };
}

/**
 * The corners of a clip's box in the order the picture as recorded has them, from its top left clockwise, so a point
 * along them is the point of the recorded picture that shows there.
 */
export function recordedFrame([a, b, c, d]: Pt[], [horizontal, vertical]: Flips): Pt[] {
  const [left, right, lowRight, lowLeft] = horizontal ? [b, a, d, c] : [a, b, c, d];
  return vertical ? [lowLeft, lowRight, right, left] : [left, right, lowRight, lowLeft];
}

const turn = (degrees: number) => ((((degrees + 180) % 360) + 360) % 360) - 180;

/** The shapes that look another way half round; the others keep their small angle. */
const TURNS = new Set<Mask["kind"]>(["linear", "heart", "star", "path"]);

/**
 * The mask where the clip's box shows it, as the engine's `Mask::flipped`: on the same part of the picture and turned
 * the other way. Applied twice it gives the mask back.
 */
export function flipMask(mask: Mask, [horizontal, vertical]: Flips): Mask {
  if (!horizontal && !vertical) return mask;
  const mirrored = horizontal !== vertical;
  const rotation = mirrored ? 0 - mask.rotation : mask.rotation;
  return {
    ...mask,
    x: horizontal ? 0 - mask.x : mask.x,
    y: vertical ? 0 - mask.y : mask.y,
    rotation: vertical && TURNS.has(mask.kind) ? turn(rotation + 180) : rotation,
    ...(mirrored && mask.points ? { points: mask.points.map(([x, y]): [number, number] => [1 - x, y]) } : {}),
  };
}

/** The transform with its crop and masks where the clip's box shows them. Applied twice it gives the transform back. */
export function flipTransform(t: Transform, flips: Flips): Transform {
  if (!flips[0] && !flips[1]) return t;
  return { ...t, crop: t.crop && flipCrop(t.crop, flips), ...withMasks(masksOf(t).map((mask) => flipMask(mask, flips))) };
}
