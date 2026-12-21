import { ownTransform } from "./keyframes";
import { SPLIT_LAYOUTS, pipBox } from "./presets";
import { MAIN_TRACK, findClip } from "./project";
import type { Canvas, Clip, Project } from "./types";

// Which split screen layout clips are in and in what order they fill it, for the desktop's inspector and the phone's
// Layout panel. The engine's `splitScreen` places them.

/** A split screen layout with its cells. */
export type Split = (typeof SPLIT_LAYOUTS)[number];
export type Cell = Split["cells"][number];
const near = (a: number, b: number) => Math.abs(a - b) < 1e-3;
export const isPip = (split: Split) => split.layout === "pictureInPicture";

/** The corner window of a picture in picture of a w × h picture, in 0..1 of the frame. */
export function corner(canvas: Canvas, w: number, h: number): Cell {
  const box = pipBox(canvas, w, h);
  return [box.left / canvas.width, box.top / canvas.height, (box.left + box.width) / canvas.width, (box.top + box.height) / canvas.height];
}

/** The part of `split` the clip's centre is in the middle of, or -1. Picture in picture's part 1 is the clip's own corner window. */
function cellOf(split: Split, clip: Clip, project: Project) {
  const t = ownTransform(clip);
  const c = clip.content;
  const asset = c.type === "media" ? project.assets.find((a) => a.id === c.assetId) : undefined;
  return split.cells.findIndex((cell, i) => {
    const [l, top, r, b] = isPip(split) && i === 0 ? (asset ? corner(project.canvas, asset.width, asset.height) : [NaN, NaN, NaN, NaN]) : cell;
    return near(t.x, (l + r) / 2 - 0.5) && near(t.y, (top + b) / 2 - 0.5);
  });
}

/** The layouts for this many clips. */
export const splitsFor = (count: number): Split[] => SPLIT_LAYOUTS.filter((s) => s.cells.length === count);

const trackOf = (project: Project, clip: Clip) => project.tracks.findIndex((t) => t.id === findClip(project, clip.id)?.track.id);

/** The clips in the order they fill a layout: the one on the highest track first, as the timeline lists them top down. */
export const topDown = (project: Project, clips: Clip[]) => [...clips].sort((a, b) => trackOf(project, b) - trackOf(project, a) || a.startUs - b.startUs);

/**
 * The clips in the order of the cells they sit in, one clip a cell, or null when they are not in the layout. A picture in
 * picture's window under the other clip is hidden, so that is no layout.
 */
export function placedIn(project: Project, split: Split, clips: Clip[]): Clip[] | null {
  const byCell: (Clip | null)[] = split.cells.map(() => null);
  for (const clip of clips) {
    const cell = cellOf(split, clip, project);
    if (cell < 0 || byCell[cell]) return null;
    byCell[cell] = clip;
  }
  const placed = byCell as Clip[];
  return isPip(split) && trackOf(project, placed[0]) < trackOf(project, placed[1]) ? null : placed;
}

/** Each clip moved to the next part. */
export const rotated = <T>(all: T[]): T[] => [all[all.length - 1], ...all.slice(0, -1)];

/** Whether the clips all show at some moment; clips one after another leave the other parts of a layout empty. */
export const playTogether = (clips: Clip[]) => Math.max(...clips.map((c) => c.startUs)) < Math.min(...clips.map((c) => c.startUs + c.durationUs));

export const UNDER_ALL = "a main-track clip shows under every other track, so it can't go in the corner window";

/** Whether the layout would put a main-track clip in the corner window, where it cannot show. */
export const cornerUnder = (project: Project, split: Split, clips: Clip[]) => isPip(split) && findClip(project, clips[0].id)?.track.id === MAIN_TRACK;
