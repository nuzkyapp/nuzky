/** An object cut out of a clip and the brush that marks it. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import type { Clip, Cutout, CutoutMark } from "./types";

export type Pt = [number, number];
type Marked = Extract<Cutout, { type: "object" }>;

export const cutoutOf = (clip: Clip): Marked | null => (clip.content.type === "media" && clip.content.cutout?.type === "object" ? clip.content.cutout : null);

export const reversed = (now: Marked, remove: boolean): Marked => ({ type: "object", marks: now.marks, ...(remove && { remove }) });

/** Most points one stroke becomes, and the least distance between them, as a share of the picture. */
const MOST = 8;
const APART = 0.03;
/** Points closer than this to the other kind of stroke are what it takes back. */
const NEAR = 0.03;
/** Most points of either kind in one frame (`model::MAX_CUTOUT_POINTS`). */
const LIMIT = 128;

const inside = ([x, y]: Pt) => x >= 0 && x <= 1 && y >= 0 && y <= 1;
const distance = (a: Pt, b: Pt) => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** The points a stroke stands for: spread evenly along the part of it inside the picture, one for a click. */
export function strokePoints(line: Pt[]): Pt[] {
  const shown = line.filter(inside);
  if (shown.length === 0) return [];
  const length = shown.slice(1).reduce((sum, p, i) => sum + distance(shown[i], p), 0);
  const count = Math.min(MOST, 1 + Math.floor(length / APART));
  if (count === 1) return [shown[Math.floor(shown.length / 2)]];
  const points: Pt[] = [];
  let gone = 0;
  for (let i = 0; i < shown.length; i++) {
    if (i > 0) gone += distance(shown[i - 1], shown[i]);
    if (gone >= (points.length * length) / (count - 1) - 1e-9 && points.length < count) points.push(shown[i]);
  }
  return points;
}

/** The mark with a stroke added to the object or taken from it; the other kind's points it goes over give way. */
export function withStroke(mark: CutoutMark, points: Pt[], taking: boolean): CutoutMark {
  const clear = (all: Pt[]) => all.filter((p) => points.every((q) => distance(p, q) > NEAR));
  const [add, remove] = [mark.add as Pt[], (mark.remove ?? []) as Pt[]];
  const more = (all: Pt[]) => [...all, ...points].slice(-LIMIT);
  return taking ? { atUs: mark.atUs, add: clear(add), remove: more(remove) } : { atUs: mark.atUs, add: more(add), remove: clear(remove) };
}
