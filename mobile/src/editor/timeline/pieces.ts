import type { Clip } from '../../types';

/** Clips narrower than this, back to back, are drawn as one band. */
const BAND_PX = 3;
/** The room between two clips. */
const GAP = 2;
/** How wide a finger's target a short clip gets, reaching into the empty room beside it. */
const MIN_HIT = 44;

/** A clip as a lane draws it: `from` to `to` is the part of it near the screen, `before` and `after` what a finger may miss it by. */
export type Shown = { clip: Clip; left: number; width: number; from: number; to: number; before: number; after: number };
/** Clips too short to tell apart at this zoom. */
export type Band = { clips: Clip[]; left: number; width: number };

/** How wide a clip is drawn when its time takes `px` points. */
export const drawnWidth = (px: number) => (px >= 8 ? px - GAP : Math.max(1, px * 0.75));

/**
 * What a lane draws of `clips`, sorted by time, between `start` and `end` of the lanes: only the clips there, and at a
 * zoom where many are thinner than a few points, bands of them, so an hour of captions takes no more views than fit side
 * by side. `x` gives where a time is; the clips `apart` are always drawn on their own.
 */
export function lanePieces(clips: Clip[], x: (us: number) => number, [start, end]: [number, number], apart: readonly string[]) {
  const shown: Shown[] = [];
  const bands: Band[] = [];
  for (let i = 0; i < clips.length; i++) {
    const clip = clips[i];
    const left = x(clip.startUs);
    const right = x(clip.startUs + clip.durationUs);
    const alone = apart.includes(clip.id);
    if (!alone && right < start) continue;
    if (!alone && left > end) {
      if (apart.length === 0) break;
      continue;
    }
    if (!alone && right - left < BAND_PX) {
      const band = bands[bands.length - 1];
      if (band && left - (band.left + band.width) < GAP) {
        band.clips.push(clip);
        band.width = Math.max(1, right - band.left);
      } else bands.push({ clips: [clip], left, width: Math.max(1, right - left) });
      continue;
    }
    const width = drawnWidth(right - left);
    const from = Math.min(width, Math.max(0, start - left));
    const to = Math.min(width, end - left);
    const slop = Math.max(0, (MIN_HIT - width) / 2);
    const before = i > 0 ? left - x(clips[i - 1].startUs + clips[i - 1].durationUs) : Infinity;
    const after = i + 1 < clips.length ? x(clips[i + 1].startUs) - left - width : Infinity;
    shown.push({
      clip,
      left,
      width,
      from: to > from ? from : 0,
      to: to > from ? to : Math.min(1, width),
      before: Math.min(slop, Math.max(0, before)),
      after: Math.min(slop, Math.max(0, after)),
    });
  }
  return { shown, bands };
}

/** The clip of a band under the finger, `x` of the lanes. */
export function clipAt(band: Band, at: number, x: (us: number) => number): Clip {
  const away = (c: Clip) => Math.abs((x(c.startUs) + x(c.startUs + c.durationUs)) / 2 - at);
  return band.clips.reduce((best, c) => (away(c) < away(best) ? c : best));
}
