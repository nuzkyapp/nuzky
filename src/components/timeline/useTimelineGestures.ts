import { useCallback, useEffect, useRef, useState, type PointerEvent, type RefObject } from "react";
import { api } from "../../lib/api";
import { followPointer } from "../../lib/drag";
import { closeSource } from "../../lib/source";
import { isRetimed, retime } from "../../lib/retime";
import { FADE_STEP_US, MAIN_TRACK, clipEdges, findClip, isCaptionTrack, mainClips, maxFadeUs, projectDuration, endPreview, showEdit, useEditor, type EditInput } from "../../lib/store";
import { US, lastFrame, nearestFrame, stepFrame } from "../../lib/time";
import type { Clip, EditCmd, Project, Snapshot, Track } from "../../lib/types";
import { clipAsset, trimZone } from "./ClipView";

export const SNAP_PX = 8;
// How near the line between two tracks the pointer drops a clip on a new track there.
const GAP_PX = 6;
// Cmd on a Mac, where Ctrl-click is a right click.
const MAC = navigator.userAgent.includes("Mac");

type Mode = "move" | "trimL" | "trimR" | "fadeIn" | "fadeOut";

export const isFade = (mode: Mode) => mode === "fadeIn" || mode === "fadeOut";

export interface Drag {
  clip: Clip;
  trackId: string;
  mode: Mode;
  atCut: boolean;
  startX: number;
  startY: number;
  /** The lanes' scroll when the press began, so the timeline scrolling under a drag moves it with the pointer. */
  startScroll: number;
  moved: boolean;
  toggle: boolean;
  dxUs: number;
  /** undefined: same track, null: a new track, string: another track, `below`: a new track right below that one. */
  target: string | null | { below: string } | undefined;
  /** Over the empty lane above the main track, which takes a video clip onto a new track right above it. */
  onLane?: boolean;
  snapUs: number | null;
  candidates: number[];
  maxDurUs: number | null;
  /** How far left of its start the left edge may go, for a clip played backwards or on a ramp. */
  minLeftUs: number | null;
  /** Where the clip before it on its track ends and the one after it starts, which a trim stops at. */
  floorUs: number;
  ceilUs: number;
  sourceInUs: number | null;
  speed: number;
  /** A fade drag: the sound fade at that end when it started, and the longest it may get. */
  fadeUs: number;
  maxFadeUs: number;
  /** Set when a selected clip moves the selection: the selected clips on the other tracks off the main track, which
   * it takes along by the same time on their tracks. Grabbed off the main track, selected main-track clips stay, as
   * they sit back to back. */
  group: Clip[] | null;
  /** Set when a selected clip moves the selection: the selected clips of its track in their order, the grabbed one
   * among them. They go onto `target` together keeping the time between them; without one, main-track clips go in
   * together where the first of them lands and other clips move along their track like `group`. */
  block: Clip[] | null;
}

/** Where the engine puts a clip moved or added to the magnetic main track: before the first other clip whose middle is later. */
export function mainInsertIndex(others: Clip[], startUs: number) {
  const i = others.findIndex((c) => c.startUs + c.durationUs / 2 > startUs);
  return i < 0 ? others.length : i;
}

/**
 * Where main-track clips moved to `startUs` go in: before `others[at]`, the clips that stay, from `slotUs` on, and
 * not before `fromUs`.
 */
export function mainSlot(main: Clip[], moving: ReadonlySet<string>, startUs: number, fromUs = 0) {
  const others = main.filter((c) => !moving.has(c.id));
  let at = mainInsertIndex(others, startUs);
  let slotUs = others.slice(0, at).reduce((t, c) => t + c.durationUs, 0);
  for (; slotUs < fromUs && at < others.length; at++) slotUs += others[at].durationUs;
  return { others, at, slotUs };
}

/** Whether a drag of several clips puts the selected main-track clips back in together where the first of them lands. */
export const packs = (d: Drag): d is Drag & { block: Clip[] } => !!d.block && d.target === undefined && d.trackId === MAIN_TRACK;

/** How early the selected main-track clips may go in so the selected clips that follow them stop at the start no sooner. */
export const blockFloor = (d: Drag & { block: Clip[] }) => (d.group?.length ? d.block[0].startUs - Math.min(...d.group.map((c) => c.startUs)) : 0);

export const blockLength = (block: Clip[]) => block.reduce((t, c) => t + c.durationUs, 0);

/** From the start of the first of the clips to the end of the last, as they keep the time between them. */
export const blockSpan = (block: Clip[]) => block[block.length - 1].startUs + block[block.length - 1].durationUs - block[0].startUs;

/** Where the selected main-track clips would start put back to back around the grabbed one, which stays in place. */
export const blockLead = (block: Clip[], grabbed: Clip) => grabbed.startUs - blockLength(block.slice(0, Math.max(0, block.findIndex((c) => c.id === grabbed.id))));

/** Where a drag of several main-track clips has the first of them, back to back with the others. */
export const blockStart = (d: Drag & { block: Clip[] }) => Math.max(0, blockLead(d.block, d.clip) + d.dxUs);

/**
 * The edits that put the main-track clips `ids` together, in their order, right before the main-track clip
 * `before` (at the end without one), and move the clips `along` off the main track by the time the first of them
 * moves. The engine puts each moved clip before the first other clip whose middle is later and packs the track
 * after every move, so each clip goes in at the start `before` has by then. Every move also shortens transitions to
 * the clips before them for the moment, so the transitions are set again once the clips are in place; the first clip
 * cannot take one, so clips at the start that are already in place do not move. Null when nothing would change.
 */
export function moveBlock(project: Project, ids: string[], before: string | null, along: string[]): EditCmd[] | null {
  let order = mainClips(project);
  const block = order.filter((c) => ids.includes(c.id));
  const rest = order.filter((c) => !ids.includes(c.id));
  const at = before === null ? rest.length : rest.findIndex((c) => c.id === before);
  if (block.length === 0 || at < 0) return null;
  const placed = [...rest.slice(0, at), ...block, ...rest.slice(at)];
  const kept = placed.findIndex((c, i) => c.id !== order[i].id);
  if (kept < 0) return null;
  const shiftUs = rest.slice(0, at).reduce((t, c) => t + c.durationUs, 0) - block[0].startUs;
  const cmds: EditCmd[] = [];
  for (const clip of block.filter((c) => !placed.slice(0, kept).includes(c))) {
    const startUs = before === null ? Math.max(...order.map((c) => c.startUs + c.durationUs)) : order.find((c) => c.id === before)!.startUs;
    cmds.push({ type: "moveClip", clipId: clip.id, trackId: MAIN_TRACK, startUs });
    const next = order.filter((c) => c.id !== clip.id);
    next.splice(before === null ? next.length : next.findIndex((c) => c.id === before), 0, clip);
    let t = 0;
    order = next.map((c) => ({ ...c, startUs: (t += c.durationUs) - c.durationUs }));
  }
  for (const c of order.slice(1)) if (c.transitionIn) cmds.push({ type: "setTransition", clipId: c.id, transition: c.transitionIn });
  const others = along.filter((id) => (findClip(project, id)?.track.id ?? MAIN_TRACK) !== MAIN_TRACK);
  if (others.length > 0 && shiftUs !== 0) cmds.push({ type: "moveClips", clipIds: others, offsetUs: shiftUs });
  return cmds;
}

function newTrackFor(project: Project, from: Track) {
  if (from.kind === "video") return { trackId: from.id, newTrack: "above" as const };
  const kin = project.tracks.filter((t) => (t.kind === "audio") === (from.kind === "audio"));
  return { trackId: kin[kin.length - 1].id, newTrack: from.kind === "audio" ? ("below" as const) : ("above" as const) };
}

/**
 * The edits that take the clips `ids` of the track `from` onto `target` by `offsetUs`, keeping the time between
 * them, and move the clips `along` on other tracks by the same time.
 */
export function liftBlock(project: Project, from: Track, ids: string[], along: string[], offsetUs: number, target: Exclude<Drag["target"], undefined>): EditCmd[] {
  const onto = target === null ? newTrackFor(project, from) : typeof target === "object" ? { trackId: target.below, newTrack: "below" as const } : { trackId: target };
  const cmds: EditCmd[] = along.length > 0 && offsetUs !== 0 ? [{ type: "moveClips", clipIds: along, offsetUs }] : [];
  return [...cmds, { type: "moveClips", clipIds: ids, offsetUs, ...onto }];
}

/**
 * Clip timing while a drag is in progress. Every value is whole microseconds (the engine takes
 * integers), rounded towards the inside of the source the same way the engine clamps a trim.
 */
export function dragResult(d: Drag, minUs: number): { startUs: number; durationUs: number; sourceInUs?: number } {
  const { clip } = d;
  if (d.mode === "move") return { startUs: Math.max(0, clip.startUs + d.dxUs), durationUs: clip.durationUs };
  if (d.mode === "trimL") {
    // The left edge stops where the source starts, at this clip's speed.
    const lower = d.minLeftUs ?? (d.sourceInUs !== null ? Math.ceil(-d.sourceInUs / d.speed) : -clip.startUs);
    const delta = Math.min(Math.max(d.dxUs, lower, d.floorUs - clip.startUs), clip.durationUs - minUs);
    const speed = Math.fround(d.speed);
    const rounded = Math.round(delta * speed);
    const shift = d.floorUs > 0 && clip.startUs + roundAway(rounded / speed) < d.floorUs ? Math.ceil(delta * speed) : rounded;
    const sourceInUs = d.sourceInUs !== null ? Math.max(0, d.sourceInUs + shift) : undefined;
    return { startUs: clip.startUs + delta, durationUs: clip.durationUs - delta, sourceInUs };
  }
  const dur = Math.max(minUs, Math.min(clip.durationUs + d.dxUs, d.maxDurUs ?? Infinity, d.ceilUs - clip.startUs));
  return { startUs: clip.startUs, durationUs: dur };
}

/**
 * The engine selects the clips it moved onto a track or back into the main track; unless the selection changed
 * since, the clips that came along stay selected too.
 */
export function keepSelection(done: Promise<Snapshot | null>) {
  const kept = useEditor.getState().selection;
  void done.then((snap) => {
    const { selection, select } = useEditor.getState();
    if (snap && selection.join() === snap.select.join()) select(kept.filter((id) => findClip(snap.project, id)));
  });
}

const trimCmd = (d: Drag, r: ReturnType<typeof dragResult>): EditCmd => ({ type: "trimClip", clipId: d.clip.id, startUs: r.startUs, durationUs: r.durationUs, sourceInUs: r.sourceInUs ?? null });

/** Rounds half away from zero, as Rust's `f64::round` in the engine, which keeps a clip's speed as an `f32`. */
const roundAway = (v: number) => Math.sign(v) * Math.round(Math.abs(v));

/**
 * Where the preview shows a trim's edge: the clip's first frame, where the main track packs it or where the engine
 * puts the start from the new source start, or its last frame.
 */
function trimEdge(d: Drag, r: ReturnType<typeof dragResult>, fps: number): number {
  if (d.mode === "trimR") return Math.max(r.startUs, stepFrame(r.startUs + r.durationUs, -1, fps));
  if (d.trackId === MAIN_TRACK) return d.clip.startUs;
  if (d.sourceInUs === null || r.sourceInUs === undefined) return r.startUs;
  return Math.max(0, d.clip.startUs + roundAway((r.sourceInUs - d.sourceInUs) / Math.fround(d.speed)));
}

/** The fade a fade drag sets: the fade-in handle lengthens it to the right, the fade-out handle to the left. */
export function dragFade(d: Drag): number {
  const us = d.fadeUs + (d.mode === "fadeIn" ? d.dxUs : -d.dxUs);
  return Math.max(0, Math.min(d.maxFadeUs, Math.round(us / FADE_STEP_US) * FADE_STEP_US));
}

/** The box a drag over empty lane space draws, in the timeline scroller's content pixels. */
export type Box = { left: number; top: number; width: number; height: number };

/**
 * The video or text track whose lower edge the pointer is at, so a clip dropped there goes on a new track
 * right below it, over the track under the edge. Not beside a track the dragged clips have to themselves, where
 * they would stay on the same layer.
 */
function trackAboveGap(project: Project, rects: (readonly [string, DOMRect])[], y: number, d: Drag): string | undefined {
  const visual = rects.filter(([id]) => project.tracks.find((t) => t.id === id)?.kind !== "audio").sort((a, b) => a[1].top - b[1].top);
  const moving = new Set((d.trackId === MAIN_TRACK || !d.block ? [d.clip] : d.block).map((c) => c.id));
  const alone = !!project.tracks.find((t) => t.id === d.trackId)?.clips.every((c) => moving.has(c.id));
  for (let i = 0; i + 1 < visual.length; i++) {
    const [[upper, u], [lower, l]] = [visual[i], visual[i + 1]];
    if (y < u.bottom - GAP_PX || y > l.top + GAP_PX) continue;
    return alone && (upper === d.trackId || lower === d.trackId) ? undefined : upper;
  }
}

/** Scrolls the lanes on while the pointer is within 24 px of their edges, faster nearer the edge; true when they moved. */
function edgeScroll(el: HTMLElement, x: number, y: number, lanesAt: { left: number; top: number }, vertical: boolean, maxLeft = Infinity) {
  const r = el.getBoundingClientRect();
  const speed = (d: number) => (d < 24 ? Math.ceil((24 - Math.max(0, d)) / 2) : 0);
  const [left, top] = [el.scrollLeft, el.scrollTop];
  const dx = speed(r.left + el.clientWidth - x) - speed(x - r.left - lanesAt.left);
  el.scrollLeft = dx > 0 ? Math.max(left, Math.min(left + dx, maxLeft)) : left + dx;
  if (vertical) el.scrollTop += speed(r.top + el.clientHeight - y) - speed(y - r.top - lanesAt.top);
  return el.scrollLeft !== left || el.scrollTop !== top;
}

export function snap(value: number, candidates: number[], thr: number): number | null {
  let best: number | null = null;
  for (const c of candidates) if (Math.abs(c - value) <= thr && (best === null || Math.abs(c - value) < Math.abs(best - value))) best = c;
  return best;
}

/**
 * Moving and trimming clips, dragging their sound fades, scrubbing the ruler, and clicking or box
 * selecting in empty lane space; all follow the pointer on the window. A drag binds its listeners once when it starts and reads
 * the latest zoom and snapping from a ref, so pointer moves only update the drag state.
 */
export function useTimelineGestures({
  project,
  zoom,
  snapping,
  minUs,
  rows,
  lane,
  scroller,
  lanesAt,
  timeAt,
}: {
  project: Project | undefined;
  zoom: number;
  snapping: boolean;
  minUs: number;
  rows: RefObject<Map<string, HTMLDivElement>>;
  lane: RefObject<HTMLDivElement | null>;
  scroller: RefObject<HTMLDivElement | null>;
  /** Where the lanes start in the scroller, past the track headers and the ruler. */
  lanesAt: { left: number; top: number };
  timeAt: (clientX: number) => number;
}) {
  const [drag, setDrag] = useState<Drag | null>(null);
  const live = useRef({ project, zoom, snapping, minUs, timeAt });
  live.current = { project, zoom, snapping, minUs, timeAt };
  const stopDrag = useRef<(() => void) | null>(null);
  useEffect(() => () => stopDrag.current?.(), []);

  /** The drag after the pointer moved to `e`, or null while it has not moved far enough to count. */
  const step = useCallback(
    (d: Drag, e: globalThis.PointerEvent, kind: Track["kind"]): Drag | null => {
      const { project, zoom, snapping } = live.current;
      const moved = d.moved || Math.hypot(e.clientX - d.startX, e.clientY - d.startY) > 3;
      if (!moved || !project) return null;
      let dxUs = ((e.clientX - d.startX + (scroller.current?.scrollLeft ?? 0) - d.startScroll) / zoom) * US;
      if (isFade(d.mode)) return { ...d, moved: true, dxUs: Math.round(dxUs) };
      let target: Drag["target"] = undefined;
      let onLane = false;
      if (d.mode === "move") {
        const rects = [...rows.current.entries()].map(([id, el]) => [id, el.getBoundingClientRect()] as const);
        const hit = rects.find(([, r]) => e.clientY >= r.top && e.clientY <= r.bottom);
        const above = kind !== "audio" ? trackAboveGap(project, rects, e.clientY, d) : undefined;
        const laneRect = kind === "video" ? lane.current?.getBoundingClientRect() : undefined;
        onLane = !!laneRect && e.clientY >= laneRect.top && e.clientY <= laneRect.bottom;
        if (onLane) {
          // Under any text tracks above the lane, as Overlay puts media.
          const upper = rects.filter(([, r]) => r.bottom <= laneRect!.top).sort((a, b) => b[1].bottom - a[1].bottom)[0];
          target = upper ? { below: upper[0] } : null;
        } else if (above) {
          target = { below: above };
        } else if (hit) {
          const t = project.tracks.find((tr) => tr.id === hit[0]);
          if (t && t.kind === kind && t.id !== d.trackId && !t.locked && !(d.block && t.id === MAIN_TRACK)) target = t.id;
        } else if (rects.length > 0) {
          const top = Math.min(...rects.map(([, r]) => r.top));
          const bottom = Math.max(...rects.map(([, r]) => r.bottom));
          if ((kind !== "audio" && e.clientY < top) || (kind === "audio" && e.clientY > bottom)) target = null;
        }
      }
      const lifted = !!d.block && target !== undefined;
      let snapUs: number | null = null;
      const thr = (SNAP_PX / zoom) * US;
      if (snapping) {
        if (d.mode === "move") {
          const [from, length] = !d.block || (!lifted && d.trackId !== MAIN_TRACK) ? [d.clip.startUs, d.clip.durationUs] : lifted ? [d.block[0].startUs, blockSpan(d.block)] : [blockLead(d.block, d.clip), blockLength(d.block)];
          const s = from + dxUs;
          const a = snap(s, d.candidates, thr);
          const b = snap(s + length, d.candidates, thr);
          const da = a === null ? Infinity : Math.abs(a - s);
          const db = b === null ? Infinity : Math.abs(b - (s + length));
          if (a !== null && da <= db) {
            dxUs = a - from;
            snapUs = a;
          } else if (b !== null) {
            dxUs = b - length - from;
            snapUs = b;
          }
        } else {
          const edge = d.mode === "trimL" ? d.clip.startUs + dxUs : d.clip.startUs + d.clip.durationUs + dxUs;
          const s = snap(edge, d.candidates, thr);
          if (s !== null) {
            dxUs += s - edge;
            snapUs = s;
          }
        }
      }
      if (d.group) {
        const floor = d.block && !lifted && d.trackId === MAIN_TRACK ? -blockLead(d.block, d.clip) : -Math.min(d.block?.[0].startUs ?? d.clip.startUs, ...d.group.map((c) => c.startUs));
        if (dxUs < floor) [dxUs, snapUs] = [floor, null];
      }
      return { ...d, moved: true, dxUs: Math.round(dxUs), snapUs, target, onLane };
    },
    [rows, lane, scroller],
  );

  const finish = (d: Drag) => {
    const { select, edit } = useEditor.getState();
    if (!d.moved) {
      if (d.atCut) return;
      const sel = useEditor.getState().selection;
      if (d.toggle) select(sel.includes(d.clip.id) ? sel.filter((id) => id !== d.clip.id) : [...sel, d.clip.id]);
      else select([d.clip.id]);
      return;
    }
    if (isFade(d.mode)) {
      const fadeUs = dragFade(d);
      if (fadeUs !== d.fadeUs) edit({ type: "updateClip", clipId: d.clip.id, ...(d.mode === "fadeIn" ? { fadeInUs: fadeUs } : { fadeOutUs: fadeUs }) });
      select([d.clip.id]);
      return;
    }
    const r = dragResult(d, live.current.minUs);
    const { project } = live.current;
    if (d.block) {
      const from = project?.tracks.find((t) => t.id === d.trackId);
      if (!project || !from) return;
      const ids = d.block.map((c) => c.id);
      const along = d.group?.map((c) => c.id) ?? [];
      let cmds: EditInput;
      if (d.target !== undefined) cmds = liftBlock(project, from, ids, along, d.dxUs, d.target);
      else if (packs(d)) {
        const { others, at } = mainSlot(mainClips(project), new Set(ids), blockStart(d), blockFloor(d));
        const before = others[at]?.id ?? null;
        cmds = (p) => moveBlock(p, ids, before, along);
      } else if (r.startUs !== d.clip.startUs) cmds = { type: "moveClips", clipIds: [...ids, ...along], offsetUs: r.startUs - d.clip.startUs };
      else return;
      keepSelection(edit(cmds));
      return;
    }
    const { target } = d;
    if (d.mode === "move") {
      if (target && typeof target === "object") {
        edit({ type: "moveClip", clipId: d.clip.id, trackId: target.below, startUs: r.startUs, newTrack: "below" });
      } else {
        const trackId = target === undefined ? d.trackId : target;
        if (trackId === d.trackId && r.startUs === d.clip.startUs) return;
        edit({ type: "moveClip", clipId: d.clip.id, trackId, startUs: r.startUs });
      }
    } else {
      edit(trimCmd(d, r));
    }
    select([d.clip.id]);
  };
  const finishRef = useRef(finish);
  finishRef.current = finish;

  const startClipDrag = useCallback(
    (e: PointerEvent, clip: Clip, track: Track, atCut?: "trimL" | "trimR") => {
      const { project } = live.current;
      if (track.locked) return boxSelect.current(e);
      if (e.button !== 0 || !project) return;
      e.stopPropagation();
      stopDrag.current?.();
      const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
      const x = e.clientX - rect.left;
      const edge = trimZone(rect.width);
      // The fade handles sit over the top of the trim zones.
      const fade = (e.target as HTMLElement).closest<HTMLElement>("[data-fade]")?.dataset.fade;
      const mode: Mode = atCut ?? (fade === "in" ? "fadeIn" : fade === "out" ? "fadeOut" : x <= edge ? "trimL" : x >= rect.width - edge ? "trimR" : "move");
      const asset = clipAsset(project, clip);
      const media = clip.content.type === "media" ? clip.content : null;
      const timed = media && asset && asset.kind !== "image" && media.speed !== 0 ? media : null;
      // Played backwards or on a ramp, the edges stop where the clip's way through its file reaches the file's ends;
      // the engine works out the source start, from the edge's time.
      const map = timed && isRetimed(timed) ? retime(timed, clip.durationUs) : null;
      const ends = map && asset ? [map.offsetOf(0), map.offsetOf(asset.durationUs)] : null;
      const sourceInUs = timed && !ends ? timed.sourceInUs : null;
      // The right edge stops where the source ends, at this clip's speed (floored like the engine).
      const maxDurUs = ends ? Math.floor(Math.max(...ends)) : sourceInUs !== null && asset && media ? Math.floor((asset.durationUs - sourceInUs) / media.speed) : null;
      const minLeftUs = ends ? Math.ceil(Math.min(...ends)) : null;
      const neighbours = track.id === MAIN_TRACK ? [] : track.clips.filter((c) => c.id !== clip.id);
      const floorUs = Math.max(0, ...neighbours.filter((c) => c.startUs < clip.startUs).map((c) => c.startUs + c.durationUs));
      const pushes = media?.speed === 0;
      const ceilUs = pushes ? Infinity : Math.min(Infinity, ...neighbours.filter((c) => c.startUs > clip.startUs).map((c) => c.startUs));
      const selection = useEditor.getState().selection;
      const grouped = mode === "move" && selection.length > 1 && selection.includes(clip.id);
      const group = grouped ? project.tracks.flatMap((t) => (t.id === MAIN_TRACK || t.id === track.id ? [] : t.clips.filter((c) => selection.includes(c.id)))) : null;
      const block = grouped ? (track.id === MAIN_TRACK ? mainClips(project) : [...track.clips].sort((a, b) => a.startUs - b.startUs)).filter((c) => selection.includes(c.id)) : null;
      const candidates = [0, useEditor.getState().timeUs];
      for (const t of project.tracks)
        if (isCaptionTrack(track) || !isCaptionTrack(t))
          for (const c of t.clips) if (c.id !== clip.id && !group?.includes(c) && !block?.includes(c)) candidates.push(c.startUs, c.startUs + c.durationUs);
      // While the AI edits, pressing a clip only selects it.
      const locked = !!useEditor.getState().aiRun;
      const el = scroller.current;
      const maxLeft = el ? el.scrollWidth - el.clientWidth : 0;
      let d: Drag = { clip, trackId: track.id, mode, atCut: !!atCut, startX: e.clientX, startY: e.clientY, startScroll: el?.scrollLeft ?? 0, moved: false, toggle: e.shiftKey || (MAC ? e.metaKey : e.ctrlKey), dxUs: 0, target: undefined, snapUs: null, candidates, maxDurUs, minLeftUs, floorUs, ceilUs, sourceInUs, speed: media?.speed ?? 1, fadeUs: (mode === "fadeIn" ? media?.fadeInUs : media?.fadeOutUs) ?? 0, maxFadeUs: maxFadeUs(clip.durationUs), group, block };
      setDrag(d);

      // Pointer moves are handled once per display frame: a fast mouse sends several per frame, and each
      // one would re-render the timeline. The last one is applied before a release commits the drag.
      let frame = 0;
      let latest: globalThis.PointerEvent | null = null;
      // A trim shows its edge's frame in the preview, with the playhead on it, and puts the playhead back when it ends.
      let shown: string | null = null;
      let playheadUs = 0;
      const epoch = useEditor.getState().snap?.sessionEpoch;
      const showEdge = () => {
        const { snap, playing, aiRun, timeUs } = useEditor.getState();
        if ((d.mode !== "trimL" && d.mode !== "trimR") || !snap || snap.sessionEpoch !== epoch || playing || aiRun) return;
        const r = dragResult(d, live.current.minUs);
        const key = `${r.startUs}:${r.durationUs}`;
        if (key === shown) return;
        if (shown === null) playheadUs = timeUs;
        shown = key;
        showEdit([trimCmd(d, r)]);
        closeSource();
        api.seek(trimEdge(d, r, snap.project.canvas.fps)).catch((e) => console.error("seek", e));
      };
      const apply = (scroll: boolean) => {
        frame = 0;
        if (!latest) return;
        const next = step(d, latest, track.kind);
        if (next) {
          setDrag((d = next));
          showEdge();
        }
        if (scroll && el && d.moved && !isFade(d.mode) && edgeScroll(el, latest.clientX, latest.clientY, lanesAt, d.mode === "move", maxLeft)) follow();
      };
      const follow = () => (frame ||= requestAnimationFrame(() => apply(true)));
      const end = (commit: boolean) => {
        unfollow();
        window.removeEventListener("keydown", onKey, true);
        el?.removeEventListener("scroll", follow);
        cancelAnimationFrame(frame);
        if (commit) apply(false);
        stopDrag.current = null;
        setDrag(null);
        if (commit) finishRef.current(d);
        if (shown !== null) {
          endPreview(true);
          // Playback started meanwhile goes on from where it is; another project keeps its own playhead.
          const { playing, snap, seek } = useEditor.getState();
          if (!playing && snap?.sessionEpoch === epoch) seek(playheadUs);
        }
      };
      const onKey = (ev: KeyboardEvent) => {
        if (ev.key === "Escape") {
          ev.stopPropagation();
          end(false);
        }
      };
      // A cancelled pointer or a lost window focus ends the drag like Esc: nothing changes.
      const unfollow = followPointer({
        move: (ev) => {
          if (locked) return;
          latest = ev;
          follow();
        },
        up: () => end(true),
        cancel: () => end(false),
      });
      window.addEventListener("keydown", onKey, true);
      el?.addEventListener("scroll", follow);
      stopDrag.current = () => end(false);
    },
    [step, scroller, lanesAt],
  );

  /** Where the playhead lands for a pointer at `x`: on a frame, or on a clip edge within 8 px while snapping. */
  const playheadAt = useCallback((x: number) => {
    const { project, zoom, snapping, timeAt } = live.current;
    const t = timeAt(x);
    if (!project) return t;
    const { fps } = project.canvas;
    return (snapping ? snap(t, clipEdges(project), (SNAP_PX / zoom) * US) : null) ?? Math.min(nearestFrame(t, fps), lastFrame(projectDuration(project), fps));
  }, []);

  const startScrub = useCallback(
    (e: PointerEvent) => {
      if (e.button !== 0) return;
      const { seek } = useEditor.getState();
      seek(playheadAt(e.clientX));
      let raf = 0;
      let lastX = e.clientX;
      followPointer({
        move: (ev) => {
          lastX = ev.clientX;
          if (!raf)
            raf = requestAnimationFrame(() => {
              raf = 0;
              seek(playheadAt(lastX));
            });
        },
      });
    },
    [playheadAt],
  );

  const [box, setBox] = useState<Box | null>(null);

  /**
   * A press on empty lane space: a click moves the playhead there and clears the selection; a drag
   * draws a box and selects every clip it touches, added to the selection with Shift or Cmd/Ctrl.
   */
  const startBoxSelect = useCallback(
    (e: PointerEvent) => {
      const el = scroller.current;
      if (e.button !== 0 || !el) return;
      stopDrag.current?.();
      const { select, selectCut, seek, selection: before, cut } = useEditor.getState();
      const add = e.shiftKey || (MAC ? e.metaKey : e.ctrlKey);
      const base = add ? before : [];
      // In the scroller's content, so the box stays on the clips when the timeline scrolls.
      const at = (x: number, y: number) => {
        const r = el.getBoundingClientRect();
        return { x: x - r.left + el.scrollLeft, y: y - r.top + el.scrollTop };
      };
      const start = at(e.clientX, e.clientY);
      let b: Box | null = null;
      let frame = 0;
      let pointer = { x: e.clientX, y: e.clientY };
      const apply = (autoScroll: boolean) => {
        frame = 0;
        if (!b && Math.hypot(pointer.x - e.clientX, pointer.y - e.clientY) <= 3) return;
        const r = el.getBoundingClientRect();
        if (autoScroll && edgeScroll(el, pointer.x, pointer.y, lanesAt, true)) frame = requestAnimationFrame(() => apply(true));
        const p = at(pointer.x, pointer.y);
        b = { left: Math.min(start.x, p.x), top: Math.min(start.y, p.y), width: Math.abs(p.x - start.x), height: Math.abs(p.y - start.y) };
        setBox(b);
        const [x0, y0] = [b.left + r.left - el.scrollLeft, b.top + r.top - el.scrollTop];
        const hit: string[] = [];
        for (const c of el.querySelectorAll<HTMLElement>("[data-clip-id]")) {
          const cr = c.getBoundingClientRect();
          if (cr.right > x0 && cr.left < x0 + b.width && cr.bottom > y0 && cr.top < y0 + b.height) hit.push(c.dataset.clipId!);
        }
        const ids = [...base, ...hit.filter((id) => !base.includes(id))];
        const { selection: sel, cut } = useEditor.getState();
        if (cut || ids.length !== sel.length || ids.some((id, i) => id !== sel[i])) select(ids);
      };
      const end = (commit: boolean) => {
        unfollow();
        window.removeEventListener("keydown", onKey, true);
        el.removeEventListener("scroll", follow);
        cancelAnimationFrame(frame);
        stopDrag.current = null;
        if (commit) apply(false);
        setBox(null);
        // A transition is selected apart from the clips, so it comes back on its own.
        if (!commit) (cut ? selectCut(cut) : select(before));
        else if (!b) {
          if (!add) select([]);
          seek(playheadAt(e.clientX));
        }
      };
      const onKey = (ev: KeyboardEvent) => {
        if (ev.key === "Escape") {
          ev.stopPropagation();
          end(false);
        }
      };
      const follow = () => (frame ||= requestAnimationFrame(() => apply(true)));
      const unfollow = followPointer({
        move: (ev) => {
          pointer = { x: ev.clientX, y: ev.clientY };
          follow();
        },
        up: (ev) => {
          pointer = { x: ev.clientX, y: ev.clientY };
          end(true);
        },
        cancel: () => end(false),
      });
      window.addEventListener("keydown", onKey, true);
      // Scrolling with the wheel mid-drag stretches the box too.
      el.addEventListener("scroll", follow);
      stopDrag.current = () => end(false);
    },
    [scroller, lanesAt, playheadAt],
  );

  const boxSelect = useRef(startBoxSelect);
  boxSelect.current = startBoxSelect;

  return { drag, box, startClipDrag, startScrub, startBoxSelect };
}
