import { useCallback, useEffect, useRef, useState, type PointerEvent, type RefObject } from "react";
import { api } from "../../lib/api";
import { followPointer } from "../../lib/drag";
import { closeSource } from "../../lib/source";
import { blockLead, blockLength, blockFloor, blockSpan, blockStart, liftBlock, mainSlot, moveBlock, packs, snap, trimEdge, trimEdit, trimLimits, trimResult, type Moving, type TrimLimits } from "../../lib/moves";
import { FADE_STEP_US, MAIN_TRACK, clipEdges, findClip, isCaptionTrack, mainClips, maxFadeUs, projectDuration, endPreview, showEdit, useEditor, type EditInput } from "../../lib/store";
import { US, lastFrame, nearestFrame } from "../../lib/time";
import type { Clip, Project, Snapshot, Track } from "../../lib/types";
import { trimZone } from "./ClipView";
import { MAC } from "../../lib/system";

export const SNAP_PX = 8;
// How near the line between two tracks the pointer drops a clip on a new track there.
const GAP_PX = 6;
// Cmd on a Mac, where Ctrl-click is a right click.

type Mode = "move" | "trimL" | "trimR" | "fadeIn" | "fadeOut";

export const isFade = (mode: Mode) => mode === "fadeIn" || mode === "fadeOut";

export interface Drag extends Moving, TrimLimits {
  mode: Mode;
  atCut: boolean;
  startX: number;
  startY: number;
  /** The lanes' scroll when the press began, so the timeline scrolling under a drag moves it with the pointer. */
  startScroll: number;
  moved: boolean;
  toggle: boolean;
  /** Over the empty lane above the main track, which takes a video clip onto a new track right above it. */
  onLane?: boolean;
  snapUs: number | null;
  candidates: number[];
  /** A fade drag: the sound fade at that end when it started, and the longest it may get. */
  fadeUs: number;
  maxFadeUs: number;
}

/** Clip timing while a drag is in progress. */
export function dragResult(d: Drag, minUs: number): { startUs: number; durationUs: number; sourceInUs?: number } {
  const { clip } = d;
  if (d.mode === "move") return { startUs: Math.max(0, clip.startUs + d.dxUs), durationUs: clip.durationUs };
  return trimResult(clip, d, d.mode === "trimL" ? "left" : "right", d.dxUs, minUs);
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
      edit(trimEdit(d.clip, r));
    }
    select([d.clip.id]);
  };
  const finishRef = useRef(finish);
  finishRef.current = finish;

  const startClipDrag = useCallback(
    (e: PointerEvent, clip: Clip, trackId: string, atCut?: "trimL" | "trimR") => {
      const { project } = live.current;
      const track = project?.tracks.find((t) => t.id === trackId);
      if (track?.locked) return boxSelect.current(e);
      if (e.button !== 0 || !project || !track) return;
      e.stopPropagation();
      stopDrag.current?.();
      const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
      const x = e.clientX - rect.left;
      const edge = trimZone(rect.width);
      // The fade handles sit over the top of the trim zones.
      const fade = (e.target as HTMLElement).closest<HTMLElement>("[data-fade]")?.dataset.fade;
      const mode: Mode = atCut ?? (fade === "in" ? "fadeIn" : fade === "out" ? "fadeOut" : x <= edge ? "trimL" : x >= rect.width - edge ? "trimR" : "move");
      const media = clip.content.type === "media" ? clip.content : null;
      const selection = useEditor.getState().selection;
      const grouped = mode === "move" && selection.length > 1 && selection.includes(clip.id);
      const group = grouped ? project.tracks.flatMap((t) => (t.id === MAIN_TRACK || t.id === track.id ? [] : t.clips.filter((c) => selection.includes(c.id)))) : null;
      const block = grouped ? (track.id === MAIN_TRACK ? mainClips(project) : [...track.clips].sort((a, b) => a.startUs - b.startUs)).filter((c) => selection.includes(c.id)) : null;
      const candidates = [0, useEditor.getState().timeUs];
      for (const t of project.tracks)
        if (isCaptionTrack(track) || !isCaptionTrack(t))
          for (const c of t.clips) if (c.id !== clip.id && !group?.includes(c) && !block?.includes(c)) candidates.push(c.startUs, c.startUs + c.durationUs);
      // While the AI edits, pressing a clip only selects it.
      const locked = !!useEditor.getState().aiRun || useEditor.getState().own !== null;
      const el = scroller.current;
      const maxLeft = el ? el.scrollWidth - el.clientWidth : 0;
      let d: Drag = { clip, trackId: track.id, mode, atCut: !!atCut, startX: e.clientX, startY: e.clientY, startScroll: el?.scrollLeft ?? 0, moved: false, toggle: e.shiftKey || (MAC ? e.metaKey : e.ctrlKey), dxUs: 0, target: undefined, snapUs: null, candidates, ...trimLimits(project, track, clip), fadeUs: (mode === "fadeIn" ? media?.fadeInUs : media?.fadeOutUs) ?? 0, maxFadeUs: maxFadeUs(clip.durationUs), group, block };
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
        showEdit([trimEdit(clip, r)]);
        closeSource();
        api.seek(trimEdge(clip, d, d.mode === "trimL" ? "left" : "right", track.id === MAIN_TRACK, r, snap.project.canvas.fps)).catch((e) => console.error("seek", e));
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
        const { project, zoom } = live.current;
        for (const row of el.querySelectorAll<HTMLElement>("[data-track-id]")) {
          const lane = row.getBoundingClientRect();
          // A clip is inset by 4 px above and below and by 1 px at its sides, as ClipView draws it.
          if (lane.bottom - 4 <= y0 || lane.top + 4 >= y0 + b.height) continue;
          for (const c of project?.tracks.find((t) => t.id === row.dataset.trackId)?.clips ?? []) {
            const from = lane.left + (c.startUs / US) * zoom + 1;
            if (from + Math.max(2, (c.durationUs / US) * zoom - 2) > x0 && from < x0 + b.width) hit.push(c.id);
          }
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
