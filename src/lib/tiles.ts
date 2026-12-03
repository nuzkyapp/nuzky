import { useEffect, useRef, useState, type RefObject } from "react";
import { create } from "zustand";
import { api } from "./api";
import { useLuts } from "./color";
import { currentEpoch, useEditor } from "./store";
import type { Project, TileFrame, TileRequest, TileScene } from "./types";

/**
 * Pictures of tiles drawn by the renderer the export uses (src-tauri/src/tiles.rs), by a key that names everything
 * they show: the project's epoch and revision, the look and the moment. `null` for one that could not be drawn.
 */
const usePictures = create<{ stills: Record<string, TileFrame | null>; motions: Record<string, TileFrame | null> }>(() => ({ stills: {}, motions: {} }));

/** The canvas's width over its height, the shape of every tile's picture. */
export const useCanvasRatio = () => useEditor((s) => (s.snap ? s.snap.project.canvas.width / s.snap.project.canvas.height : 9 / 16));

/** Tiles stay still for those who asked their system for less motion. */
export const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");

/** The stills tiles on screen want, with how many tiles want each and the project they were asked in. */
const wanted = new Map<string, { request: TileRequest; count: number; epoch: string | undefined }>();
let timer = 0;
let drawing = false;

/** Asks for every still wanted and not drawn yet in one request, one request at a time, so edits made meanwhile wait and only their latest state is drawn. */
function schedule() {
  if (drawing || timer) return;
  timer = window.setTimeout(() => void draw(), 30);
}

async function draw() {
  timer = 0;
  const { stills } = usePictures.getState();
  const epoch = currentEpoch();
  // A tile of the project open before draws nothing: it is about to ask again for this one.
  const keys = [...wanted].filter(([k, w]) => !(k in stills) && w.epoch === epoch).map(([k]) => k);
  if (keys.length === 0) return;
  drawing = true;
  let frames: (TileFrame | null)[];
  try {
    frames = await api.tileFrames(
      keys.map((k) => wanted.get(k)!.request),
      epoch,
    );
  } catch (e) {
    console.error("tile_frames", e);
    frames = keys.map(() => null);
  }
  usePictures.setState((s) => ({ stills: forget({ ...s.stills, ...Object.fromEntries(keys.map((k, i) => [k, frames[i] ?? null])) }) }));
  drawing = false;
  schedule();
}

/** Keeps the pictures tiles show and the latest others, so reopening a list shows its tiles at once. */
function forget<T>(pictures: Record<string, T>, keep = 300): Record<string, T> {
  const keys = Object.keys(pictures);
  if (keys.length <= keep) return pictures;
  const others = keys.filter((k) => !wanted.has(k));
  const drop = new Set(others.slice(0, keys.length - keep));
  return Object.fromEntries(Object.entries(pictures).filter(([k]) => !drop.has(k)));
}

/** What a tile shows: `key` names all of it, `scene` builds it, only when it is not drawn yet. */
export type TileSource = { key: string; scene: () => TileScene };

/** A tile's request at its size. */
type TileShot = { key: string; request: () => TileRequest };

/**
 * The still picture of `shot`, drawn in the background: undefined until the first arrives, null when it cannot be
 * drawn. While a new one is drawn, as after an edit, the tile keeps the one it had, so tiles never flash empty.
 */
function useTileStill(shot: TileShot | null, epoch: string | undefined): TileFrame | null | undefined {
  const key = shot?.key ?? null;
  const frame = usePictures((s) => (key ? s.stills[key] : undefined));
  const request = useRef(shot?.request);
  request.current = shot?.request;
  useEffect(() => {
    if (!key || !request.current) return;
    const entry = wanted.get(key);
    if (entry) entry.count++;
    else wanted.set(key, { request: request.current(), count: 1, epoch: currentEpoch() });
    schedule();
    return () => {
      const left = wanted.get(key);
      if (left && --left.count === 0) wanted.delete(key);
    };
  }, [key]);
  // The frame kept while a new one is drawn is never another project's.
  const last = useRef<{ frame: TileFrame | null; epoch: string | undefined } | null>(null);
  if (frame !== undefined) last.current = { frame, epoch };
  const kept = last.current;
  return frame === undefined ? (kept && kept.epoch === epoch ? kept.frame : undefined) : frame;
}

let playing: { key: string; request: TileRequest } | null = null;
let next: { key: string; request: TileRequest } | null = null;

/** Draws the pictures one tile plays, one tile at a time; a tile pointed at meanwhile is drawn next, the ones passed over are not. */
async function drawMotion(key: string, request: TileRequest) {
  if (playing) {
    next = { key, request };
    return;
  }
  playing = { key, request };
  let frame: TileFrame | null = null;
  try {
    frame = await api.tileMotion(request, currentEpoch());
    // Decoded before it shows, so the first step of the loop does not wait for a long picture.
    if (frame) {
      const image = new Image();
      image.src = frame.url;
      await image.decode();
    }
  } catch (e) {
    console.error("tile_motion", e);
  }
  usePictures.setState((s) => ({ motions: forget({ ...s.motions, [key]: frame }, 40) }));
  playing = null;
  const then = next;
  next = null;
  if (then && !(then.key in usePictures.getState().motions)) void drawMotion(then.key, then.request);
}

/** How long a tile is pointed at before its motion is drawn, so sweeping over tiles draws none of them. */
const MOTION_DELAY_MS = 150;

/** The pictures `shot` plays while `active`, drawn the first time it is; null until then and while not active. */
function useTileMotion(shot: TileShot | null, active: boolean): TileFrame | null {
  const key = shot?.key ?? null;
  const frame = usePictures((s) => (key && active ? s.motions[key] : undefined));
  const request = useRef(shot?.request);
  request.current = shot?.request;
  useEffect(() => {
    if (!active || !key || !request.current || key in usePictures.getState().motions) return;
    const build = request.current;
    const timer = window.setTimeout(() => void drawMotion(key, build()), MOTION_DELAY_MS);
    return () => {
      window.clearTimeout(timer);
      if (next?.key === key) next = null;
    };
  }, [active, key]);
  return frame ?? null;
}

/** The width in device pixels a tile's picture is drawn at, in steps of 16, so a small resize does not draw it again. */
function useTileWidth(ref: RefObject<HTMLElement | null>): number | null {
  const [width, setWidth] = useState<number | null>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let frame = 0;
    const measure = () => {
      const px = el.getBoundingClientRect().width * window.devicePixelRatio;
      if (px > 0) setWidth(Math.max(64, Math.ceil(px / 16) * 16));
    };
    measure();
    // On the next frame: a width that changes the layout again, as a scrollbar coming, would loop the observer.
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(measure);
    });
    observer.observe(el);
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [ref]);
  return width;
}

/**
 * A tile's picture of `source` at the tile's width: undefined until the first is drawn, null when it cannot be, and
 * the pictures it plays while `playing` once they are drawn.
 */
export function useTilePicture(ref: RefObject<HTMLElement | null>, source: TileSource | null, playing: boolean) {
  const width = useTileWidth(ref);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  // Work done in the background, such as a person found by the background's job or a cover's, can change a frame
  // without an edit: each job that ends asks again, and a frame nothing changed for comes back kept at once.
  const ended = useEditor((s) => Object.values(s.jobs).filter((j) => j.status !== "running").length);
  // A LUT imported or moved to the Trash changes every frame with it, as the preview's.
  const luts = useLuts((s) => (s.list ? s.list.map((l) => l.id).join(",") : "unread"));
  const shot = source && width ? { key: `${source.key}|${width}|${ended}|${luts}`, request: () => ({ scene: whole(source.scene()), width }) } : null;
  return { still: useTileStill(shot, epoch), motion: useTileMotion(shot, playing) };
}

/** The time of the export's frame `n` at `fps`, as `export::frame_time_us`. */
const frameTime = (n: number, fps: number) => Math.floor((2 * n * 1e6 + fps) / (2 * fps));

/** The index of the export's first frame at or after `t`, as `frame_from` in src-tauri/src/tiles.rs. */
function frameFrom(t: number, fps: number) {
  const n = Math.floor((Math.max(0, t) * fps) / 1e6);
  return frameTime(n, fps) >= t ? n : n + 1;
}

/**
 * The export's frame nearest `t` among those that show `start..end`, the first at or after `t` when one does, so a
 * caption a frame long is still the one shown; as `frame_in` in src-tauri/src/tiles.rs.
 */
export function frameIn(t: number, start: number, end: number, fps: number) {
  const [first, after] = [frameFrom(start, fps), frameFrom(end, fps)];
  const n = frameFrom(t, fps);
  return frameTime(first >= after ? n : Math.min(Math.max(n, first), after - 1), fps);
}

/** Times in whole microseconds, as the engine takes them; half a transition can fall between two. */
function whole(scene: TileScene): TileScene {
  switch (scene.type) {
    case "edits":
    case "sample":
      return { ...scene, atUs: Math.round(scene.atUs), fromUs: Math.round(scene.fromUs), untilUs: Math.round(scene.untilUs) };
    case "captions":
      return { ...scene, atUs: Math.round(scene.atUs) };
    case "cover":
      return scene;
  }
}

/** The playhead while paused; playing keeps the moment it started from, so tiles are not drawn again every frame. */
export function usePausedPlayhead(): number {
  const at = useEditor((s) => (s.playing ? null : s.timeUs));
  const last = useRef(0);
  if (at !== null) last.current = at;
  return last.current;
}

/** The sample video's clip in a "sample" scene, and in an "edits" scene the clip the command before added, as `SAMPLE_CLIP` and `ADDED_CLIP` in src-tauri/src/tiles.rs. */
export const SAMPLE_CLIP = "sample";
export const ADDED_CLIP = "added";

/** The project shows a video or picture somewhere, as `has_picture` in src-tauri/src/tiles.rs. */
export function hasPicture(project: Project) {
  return project.tracks.some(
    (t) =>
      !t.hidden &&
      t.clips.some((c) => {
        const asset = c.content.type === "media" ? project.assets.find((a) => a.id === (c.content as { assetId: string }).assetId) : undefined;
        return !!asset && asset.kind !== "audio";
      }),
  );
}
