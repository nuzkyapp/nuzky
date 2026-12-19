import { create } from "zustand";
import { flipCrop, flipsOf, type Flips } from "./flip";
import { ownTransform } from "./keyframes";
import { NO_SHAPE } from "./presets";
import { findClip, transformAtPlayhead, useEditor } from "./store";
import type { Asset, Canvas, Clip, EditCmd, Project, Shape, Transform } from "./types";

/** Left, top, right and bottom edge as shares of the frame. */
export type Rect = [number, number, number, number];

/**
 * Where one clip of a saved layout shows and how its edge looks. The border is a share of the frame's shorter side,
 * so the layout looks the same at any resolution.
 */
export type LayoutPart = { rect: Rect; shape: Shape };

/** A layout of the user's own: its parts in the order clips fill them, the clip on the highest track first. */
export type SavedLayout = { name: string; parts: LayoutPart[] };

const KEY = "nuzky.layouts";

const isRect = (v: unknown): v is Rect => Array.isArray(v) && v.length === 4 && v.every((n) => typeof n === "number" && Number.isFinite(n));

const isPart = (v: unknown): v is LayoutPart => {
  const p = v as LayoutPart | null;
  return !!p && isRect(p.rect) && !!p.shape && typeof p.shape.radius === "number" && typeof p.shape.borderWidth === "number" && typeof p.shape.borderColor === "string" && typeof p.shape.shadow === "number";
};

function load(): SavedLayout[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((l): l is SavedLayout => typeof l?.name === "string" && Array.isArray(l.parts) && l.parts.length >= 2 && l.parts.length <= 4 && l.parts.every(isPart)) : [];
  } catch {
    return [];
  }
}

/** The user's own layouts, kept on this computer for every project. */
export const useSavedLayouts = create<{ layouts: SavedLayout[] }>(() => ({ layouts: load() }));

useSavedLayouts.subscribe((s, prev) => {
  if (s.layouts !== prev.layouts) localStorage.setItem(KEY, JSON.stringify(s.layouts));
});

/** A layout's name as two names that are the same compare: "My_Layout" and "my layout". */
const normalized = (name: string) => name.trim().replace(/[_-]/g, " ").toLowerCase();

/** Why `name` cannot name a layout other than `except`, or null. */
function refusal(name: string, except: string | null): string | null {
  if (name.length < 1 || name.length > 40) return "A layout name needs 1 to 40 characters.";
  const taken = useSavedLayouts.getState().layouts.some((l) => l.name !== except && normalized(l.name) === normalized(name));
  return taken ? `A layout named “${name}” already exists.` : null;
}

/** Saves `layout` at `at` in the list, by default last; returns why it was refused, or null. */
export function saveLayout(layout: SavedLayout, at?: number): string | null {
  const name = layout.name.trim();
  const refused = refusal(name, null);
  if (refused) return refused;
  const layouts = [...useSavedLayouts.getState().layouts];
  layouts.splice(at ?? layouts.length, 0, { ...layout, name });
  useSavedLayouts.setState({ layouts });
  return null;
}

export function renameLayout(from: string, to: string): string | null {
  const name = to.trim();
  const refused = refusal(name, from);
  if (refused) return refused;
  useSavedLayouts.setState((s) => ({ layouts: s.layouts.map((l) => (l.name === from ? { ...l, name } : l)) }));
  return null;
}

export function deleteLayout(name: string) {
  useSavedLayouts.setState((s) => ({ layouts: s.layouts.filter((l) => l.name !== name) }));
}

/** The picture's size in canvas pixels at scale 1, which fits it inside the canvas, as the engine's `fitted`. */
function fitted(canvas: Canvas, asset: Asset): [number, number] {
  const [w, h] = [Math.max(1, asset.width), Math.max(1, asset.height)];
  const fit = Math.min(canvas.width / w, canvas.height / h);
  return [w * fit, h * fit];
}

/** Where a picture placed by `t` and mirrored by `flips` shows on the frame, cut to it; rotation left out, as a layout has none. */
function shownRect(canvas: Canvas, asset: Asset, t: Transform, flips: Flips): Rect {
  const [w, h] = fitted(canvas, asset).map((v) => v * t.scale);
  const [cx, cy] = [(0.5 + t.x) * canvas.width, (0.5 + t.y) * canvas.height];
  const c = flipCrop(t.crop ?? { left: 0, top: 0, right: 0, bottom: 0 }, flips);
  const within = (v: number) => Math.min(1, Math.max(0, v));
  return [
    within((cx - w / 2 + c.left * w) / canvas.width),
    within((cy - h / 2 + c.top * h) / canvas.height),
    within((cx + w / 2 - c.right * w) / canvas.width),
    within((cy + h / 2 - c.bottom * h) / canvas.height),
  ];
}

/**
 * How a picture of `asset`'s shape fills `rect`: scaled until it covers it, its centre on the rect's, the rest cut
 * off evenly, as the engine's `cell_transform` fills a split screen's cell.
 */
function covering(canvas: Canvas, asset: Asset, [left, top, right, bottom]: Rect, opacity: number): Transform {
  const [w, h] = fitted(canvas, asset);
  const [cellW, cellH] = [(right - left) * canvas.width, (bottom - top) * canvas.height];
  const scale = Math.max(cellW / w, cellH / h);
  const cut = (shown: number, kept: number) => Math.max(0, (1 - kept / shown) / 2);
  const [x, y] = [cut(w * scale, cellW), cut(h * scale, cellH)];
  return {
    x: (left + right) / 2 - 0.5,
    y: (top + bottom) / 2 - 0.5,
    scale,
    rotation: 0,
    opacity,
    crop: x > 1e-6 || y > 1e-6 ? { left: x, top: y, right: x, bottom: y } : null,
    mask: null,
  };
}

const shorter = (canvas: Canvas) => Math.min(canvas.width, canvas.height);

function assetOf(project: Project, clip: Clip) {
  const c = clip.content;
  return c.type === "media" ? project.assets.find((a) => a.id === c.assetId) : undefined;
}

const shapeOf = (clip: Clip) => (clip.content.type === "media" ? (clip.content.shape ?? NO_SHAPE) : NO_SHAPE);

/** The parts `clips` make, in their order, as they show at `timeUs`; null when one of them is not in the frame. */
export function partsOf(project: Project, clips: Clip[], timeUs: number): LayoutPart[] | null {
  const parts = clips.map((clip): LayoutPart | null => {
    const asset = assetOf(project, clip);
    if (!asset) return null;
    const rect = shownRect(project.canvas, asset, transformAtPlayhead(clip, Math.min(Math.max(timeUs, clip.startUs), clip.startUs + clip.durationUs - 1)), flipsOf(clip));
    if (rect[2] - rect[0] < 1e-3 || rect[3] - rect[1] < 1e-3) return null;
    const shape = shapeOf(clip);
    return { rect, shape: { ...shape, borderWidth: shape.borderWidth / shorter(project.canvas) } };
  });
  return parts.every((p) => p) ? (parts as LayoutPart[]) : null;
}

/** The edits that put `clips` in `parts`, in order: each covers its part without rotation, mask or keyframes and takes its edge. */
function placeCmds(project: Project, clips: Clip[], parts: LayoutPart[]): EditCmd[] {
  return clips.flatMap((clip, i): EditCmd[] => {
    const asset = assetOf(project, clip);
    const part = parts[i];
    if (!asset || !part) return [];
    const opacity = transformAtPlayhead(clip, clip.startUs).opacity;
    const shape = { ...part.shape, borderWidth: Math.round(part.shape.borderWidth * shorter(project.canvas) * 100) / 100 };
    const cmds: EditCmd[] = [{ type: "updateClip", clipId: clip.id, transform: covering(project.canvas, asset, part.rect, opacity), shape }];
    if (clip.keyframes.length > 0) cmds.push({ type: "setKeyframes", clipId: clip.id, keyframes: [] });
    return cmds;
  });
}

/** Puts the clips `ids`, as the project has them when the edit runs, in `parts`, as one undo step. */
export function placeIn(ids: string[], parts: LayoutPart[]) {
  void useEditor.getState().edit((project) => {
    const clips = ids.map((id) => findClip(project, id)?.clip);
    return clips.every((c): c is Clip => !!c) ? placeCmds(project, clips, parts) : null;
  });
}

const near = (a: number, b: number) => Math.abs(a - b) < 2e-3;

/** Whether `clip` covers `part` with its edge. */
function fits(project: Project, clip: Clip, part: LayoutPart): boolean {
  const asset = assetOf(project, clip);
  const t = ownTransform(clip);
  if (!asset || clip.keyframes.length > 0 || !near(t.rotation % 360, 0)) return false;
  const rect = shownRect(project.canvas, asset, t, flipsOf(clip));
  const shape = shapeOf(clip);
  return (
    rect.every((v, k) => near(v, part.rect[k])) &&
    near(shape.radius, part.shape.radius) &&
    near(shape.shadow, part.shape.shadow) &&
    Math.abs(shape.borderWidth - part.shape.borderWidth * shorter(project.canvas)) < 0.5 &&
    (shape.borderWidth === 0 || shape.borderColor.toLowerCase() === part.shape.borderColor.toLowerCase())
  );
}

/**
 * The clips in the order of the parts they sit in, or null when they are not in the layout. Where parts overlap, the
 * track order decides which shows, so `clips` must be in it in their own order, the clip on the highest track first.
 */
export function byPart(project: Project, clips: Clip[], parts: LayoutPart[]): Clip[] | null {
  if (clips.length !== parts.length) return null;
  if (overlapping(parts)) return clips.every((clip, i) => fits(project, clip, parts[i])) ? clips : null;
  const found = parts.map((part) => clips.find((clip) => fits(project, clip, part)));
  return found.every((c): c is Clip => !!c) && new Set(found).size === clips.length ? found : null;
}

/** Whether two parts cover some of the same picture, so the track order decides which one shows. */
export function overlapping(parts: LayoutPart[]): boolean {
  return parts.some(({ rect: a }, i) => parts.slice(i + 1).some(({ rect: b }) => a[0] < b[2] - 1e-3 && b[0] < a[2] - 1e-3 && a[1] < b[3] - 1e-3 && b[1] < a[3] - 1e-3));
}
