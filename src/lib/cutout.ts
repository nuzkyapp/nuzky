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

/**
 * The points of a stroke `brush` wide, its width and height as shares of the picture: of a wide one also points at its
 * sides, so what it covers counts and not only its middle. A tap with one is its middle and four points around it.
 */
export function brushPoints(line: Pt[], brush: Pt): Pt[] {
  const points = strokePoints(line);
  const [rx, ry] = [brush[0] * 0.3, brush[1] * 0.3];
  if (Math.max(rx, ry) < APART) return points;
  const around = (p: Pt, i: number): Pt[] => {
    const [a, b] = [points[Math.max(0, i - 1)], points[Math.min(points.length - 1, i + 1)]];
    const [dx, dy] = [(b[0] - a[0]) / rx, (b[1] - a[1]) / ry];
    const length = Math.hypot(dx, dy);
    if (length === 0) return [[p[0] - rx, p[1]], [p[0] + rx, p[1]], [p[0], p[1] - ry], [p[0], p[1] + ry]];
    const [nx, ny] = [(-dy / length) * rx, (dx / length) * ry];
    return [[p[0] + nx, p[1] + ny], [p[0] - nx, p[1] - ny]];
  };
  return [...points, ...points.flatMap(around).filter(inside)];
}

/** The mark with a stroke added to the object or taken from it; the other kind's points within `near` of it give way. */
export function withStroke(mark: CutoutMark, points: Pt[], taking: boolean, near = NEAR): CutoutMark {
  const clear = (all: Pt[]) => all.filter((p) => points.every((q) => distance(p, q) > near));
  const [add, remove] = [mark.add as Pt[], (mark.remove ?? []) as Pt[]];
  const more = (all: Pt[]) => [...all, ...points].slice(-LIMIT);
  return taking ? { atUs: mark.atUs, add: clear(add), remove: more(remove) } : { atUs: mark.atUs, add: more(add), remove: clear(remove) };
}

/** The clip's marks with those the brush `changed`, by their time in the file, in order; empty ones are left out. */
export function mergedMarks(clip: Clip, changed: Record<number, CutoutMark>): CutoutMark[] {
  const now = cutoutOf(clip);
  const kept = now ? now.marks.filter((m) => !(m.atUs in changed)) : [];
  return [...kept, ...Object.values(changed)].filter((m) => m.add.length + (m.remove?.length ?? 0) > 0).sort((a, b) => a.atUs - b.atUs);
}

/** Why Done does nothing yet, or null when it saves. */
export function whyNotDone({ changed }: { changed: Record<number, CutoutMark> }, clip: Clip | undefined): string | null {
  if (Object.keys(changed).length === 0) return "Paint over the object first";
  const marks = clip ? mergedMarks(clip, changed) : [];
  return marks.some((m) => m.add.length > 0) ? null : "Select the object in one frame at least";
}

/** The clip's cutout once the brush is done: with its marks, keeping or taking out the object as before. */
export const markedCutout = (clip: Clip, changed: Record<number, CutoutMark>): Marked => ({ type: "object", marks: mergedMarks(clip, changed), ...(cutoutOf(clip)?.remove && { remove: true }) });
