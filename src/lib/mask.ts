import { maskHalf, type Pt } from "./hit";
import { ownTransform, transformAtPlayhead } from "./keyframes";
import type { Asset, Clip, EditCmd, Mask, MaskKind, Transform } from "./types";

// A clip's mask, for the desktop's inspector and preview and the phone's panel and gestures.

/** A new mask: round, half the picture's shorter side across, in its middle. */
function newMask(kind: MaskKind, asset: Asset): Mask {
  const short = Math.min(asset.width, asset.height);
  return { kind, x: 0, y: 0, width: (0.5 * short) / asset.width, height: (0.5 * short) / asset.height, rotation: 0, feather: 0 };
}

/**
 * Gives the clip's own transform and every keyframe the mask `change` makes of theirs, so the shape and its inversion
 * are the same through the whole clip while its place, size, turn and feather can move.
 */
function everywhere(clip: Clip, change: (mask: Mask | null | undefined) => Mask | null): EditCmd[] {
  const set = (t: Transform): Transform => ({ ...t, mask: change(t.mask) });
  const cmds: EditCmd[] = [{ type: "updateClip", clipId: clip.id, transform: set(ownTransform(clip)) }];
  if (clip.keyframes.length > 0) cmds.push({ type: "setKeyframes", clipId: clip.id, keyframes: clip.keyframes.map((k) => ({ ...k, transform: set(k.transform) })) });
  return cmds;
}

/** The edits that give the clip a mask of this shape, keeping the place and size of the one it has, or take it off. */
export function maskEdits(clip: Clip, kind: MaskKind | "none", asset: Asset, timeUs: number): EditCmd[] {
  if (kind === "none") return everywhere(clip, () => null);
  const shown = transformAtPlayhead(clip, timeUs).mask;
  return everywhere(clip, (m) => ({ ...(m ?? shown ?? newMask(kind, asset)), kind }));
}

export const invertEdits = (clip: Clip, invert: boolean): EditCmd[] => everywhere(clip, (m) => (m ? { ...m, invert } : null));

/** The picture's sides in shares of the shorter one, in which a mask's width and height read. */
export function maskSides(asset: Asset) {
  const short = Math.min(asset.width, asset.height) || 1;
  return { width: asset.width / short, height: asset.height / short };
}

/** The point `[sx, sy]` from the mask's centre along its turned axes, in canvas pixels over `frame`. */
function maskPoint(frame: Pt[], m: Mask, [sx, sy]: Pt): Pt {
  const [w, h] = [Math.hypot(frame[1][0] - frame[0][0], frame[1][1] - frame[0][1]), Math.hypot(frame[3][0] - frame[0][0], frame[3][1] - frame[0][1])];
  const r = (m.rotation * Math.PI) / 180;
  const [u, v] = [0.5 + m.x + (sx * Math.cos(r) - sy * Math.sin(r)) / Math.max(w, 1e-6), 0.5 + m.y + (sx * Math.sin(r) + sy * Math.cos(r)) / Math.max(h, 1e-6)];
  return [frame[0][0] + u * (frame[1][0] - frame[0][0]) + v * (frame[3][0] - frame[0][0]), frame[0][1] + u * (frame[1][1] - frame[0][1]) + v * (frame[3][1] - frame[0][1])];
}

/** The mask's edge over `frame`: a closed outline, or for a linear mask a line reaching past the layer. */
export function maskOutline(frame: Pt[], m: Mask): Pt[] {
  const [hw, hh] = maskHalf(frame, m);
  if (m.kind === "linear") {
    const reach = Math.hypot(frame[2][0] - frame[0][0], frame[2][1] - frame[0][1]) * 2;
    return [maskPoint(frame, m, [-reach, 0]), maskPoint(frame, m, [reach, 0])];
  }
  if (m.kind === "rectangle") return [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]].map((p) => maskPoint(frame, m, p as Pt));
  return Array.from({ length: 64 }, (_, i) => maskPoint(frame, m, [hw * Math.cos((i * Math.PI) / 32), hh * Math.sin((i * Math.PI) / 32)]));
}
