import type { Clip, Crop, Mask } from "./types";

/** A clip's picture mirrored left to right, then top to bottom, inside its box, as the engine's `Clip::flips`. */
export type Flips = [boolean, boolean];

export const NO_FLIPS: Flips = [false, false];

export type FlipAxis = "horizontal" | "vertical";

export function flipsOf(clip: Clip): Flips {
  const c = clip.content;
  return c.type === "media" ? [!!c.flipHorizontal, !!c.flipVertical] : NO_FLIPS;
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

const turn = (degrees: number) => ((((degrees + 180) % 360) + 360) % 360) - 180;

/**
 * The mask where the clip's box shows it, as the engine's `Mask::flipped`: on the same part of the picture, turned the
 * other way, and a linear mask keeps the side it shows. Applied twice it gives the mask back.
 */
export function flipMask(mask: Mask, [horizontal, vertical]: Flips): Mask {
  if (!horizontal && !vertical) return mask;
  const linear = mask.kind === "linear";
  const rotation = horizontal && vertical ? (linear ? turn(mask.rotation + 180) : mask.rotation) : vertical && linear ? turn(180 - mask.rotation) : 0 - mask.rotation;
  return { ...mask, x: horizontal ? 0 - mask.x : mask.x, y: vertical ? 0 - mask.y : mask.y, rotation };
}
