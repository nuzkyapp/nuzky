import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { croppable, startCrop } from "../../lib/cropUi";
import { followPointer } from "../../lib/drag";
import { NO_FLIPS, flipCrop, flipMask, flipsOf, type Flips } from "../../lib/flip";
import { NO_CROP } from "../../lib/presets";
import { onLayer, shapeHit, type Pt, type ShapeHit } from "../../lib/hit";
import { EDGE_CORNERS, centreOf, cropDrag, guidesOf, rotateAbout, snapBy, stretchDrag, turnHandle, type Edge, type Guides, type ShapeSize, type TurnHandle } from "../../lib/layerBox";
import { masksOf } from "../../lib/keyframes";
import { maskOutline } from "../../lib/mask";
import { useHeldMask } from "../../lib/maskUi";
import { isLine } from "../../lib/shapes";
import { editClip, findClip, isCaptionTrack, lockedClips, placeCaptions, setClipTransform, transformAtPlayhead, transformEdit, useAiLocked, useEditor } from "../../lib/store";
import type { LayerBounds, Project, Transform } from "../../lib/types";
import { useStyleUi } from "../inspector/TextSection";

type Mode = "move" | "scale" | "rotate" | Edge;

const HANDLE = 9;
const CROP_BAR = 18;
const ROTATE_GAP = 24;
const ROTATE_CLEAR = 16;
const SNAP_SCREEN_PX = 6;
/** How far a press may shake, in screen pixels, before it moves the layer; a double click shakes too. */
const SHAKE = 3;
/** A line or an arrow thinner than this on screen still catches a click this wide. */
const MIN_HIT = 20;

const angleOf = (c: Pt, p: Pt) => (Math.atan2(p[1] - c[1], p[0] - c[0]) * 180) / Math.PI;

/** The corner radius of a video or image, as a share of half its shorter visible side. */
function shapeRadius(project: Project, clipId: string) {
  const content = findClip(project, clipId)?.clip.content;
  return content?.type === "media" ? (content.shape?.radius ?? 0) : 0;
}

interface Gesture {
  mode: Mode;
  /** The edge bars stretch a shape instead of cropping: its size at the start, which they change. */
  shape: ShapeSize | null;
  clipId: string;
  base: Transform;
  /** How the layer's picture is mirrored in its box, which its crop follows. */
  flips: Flips;
  corners: Pt[];
  /** The whole layer before its crop. */
  frame: Pt[];
  start: Pt;
  key: string;
  /** The round handle a rotation holds, in canvas pixels; it stays under the pointer. */
  turn?: TurnHandle;
}

/**
 * The layers a selection box works on: the clips of the video at the playhead, or the texts of a cover.
 * Ids are `LayerBounds.clipId`.
 */
export interface LayerSource {
  /** The picture the layers sit on, in its own pixels. */
  canvas: { width: number; height: number };
  /** Where the layers are drawn now, bottom to top. */
  bounds: LayerBounds[];
  /** Where they are for a press: the clips ask the engine again, as the playhead may have moved. */
  current: () => Promise<LayerBounds[]>;
  /** Where they are once the gesture's last change is confirmed, so the box never jumps back. */
  settled: (last: Promise<unknown>) => Promise<LayerBounds[]>;
  onBounds: (bounds: LayerBounds[]) => void;
  selected: string | null;
  /** True when `id` is the one layer selected; a press on another layer selects it alone. */
  isOnlySelected: (id: string) => boolean;
  select: (id: string | null) => void;
  /** The layer's transform as the edit will change it, at the playhead for clips. */
  transform: (id: string) => Transform | null;
  /** A video or image mirrored in its box: its crop and mask stay on the same part of the picture. */
  flips?: (id: string) => Flips;
  change: (id: string, patch: Partial<Transform>, key: string) => Promise<unknown>;
  /** Videos and images crop; text does not. */
  croppable: (id: string) => boolean;
  /** A rectangle or an ellipse, whose edge bars stretch it; its size now. A line or an arrow has none: its corners
   * make it longer, keeping its thickness. */
  shape?: (id: string) => ShapeSize | null;
  /** Gives the shape a new size and moves it by `patch`, so the edge across from the dragged one stays put. */
  stretch?: (id: string, size: Partial<ShapeSize>, patch: Partial<Transform>, key: string) => Promise<unknown>;
  /** Corner radius as a share of half the shorter visible side, so a click beside a circle reaches the layer below. */
  radius: (id: string) => number;
  /** A shape: a click outside an ellipse's curve or a rounded rectangle's corners reaches the layer below, and a line or
   * an arrow thinner than a click on screen still catches one. */
  shapeHit?: (id: string) => ShapeHit | null;
  /** While the AI edits, a click still selects but nothing moves. */
  locked: () => boolean;
  /** The box hides, e.g. while the video plays. */
  hidden: boolean;
  /** What a double click on the layer opens. */
  open?: (id: string) => void;
  /** The layer's mask the preview's handles change in place of the layer, or -1. */
  heldMask?: number;
}

/**
 * Selection box over the preview frame: click selects the top-most layer under the pointer,
 * dragging moves it, corners scale it, the round handle rotates it (Shift snaps to 15°). On videos and
 * images the bars in the middle of each edge crop that edge; on shapes they stretch it, keeping its outline as wide.
 * A double click on a video or an image opens its crop. Moving, scaling, cropping and stretching snap the box to the edges and middle of the frame.
 * Draws nothing while the engine reports no layer bounds.
 *
 * `bleed` is how far the visible preview area reaches past the frame on each side. The box may
 * extend past the frame; handles that would leave the visible area are pinned to its edge.
 */
export function LayerOverlay({ width, height, bleed }: { width: number; height: number; bleed: { x: number; y: number } }) {
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const revision = useEditor((s) => s.snap!.revision);
  const selection = useEditor((s) => s.selection);
  const playing = useEditor((s) => s.playing);
  // The box hides while playing, so the playhead only matters once paused.
  const timeUs = useEditor((s) => (s.playing ? null : s.timeUs));
  const [bounds, setBounds] = useState<LayerBounds[]>([]);
  const project = () => useEditor.getState().snap!.project;
  const free = (all: LayerBounds[]) => {
    const fixed = lockedClips(project());
    return fixed.size ? all.filter((b) => !fixed.has(b.clipId)) : all;
  };
  // Re-rendered with the clip's content, so only the boolean is watched.
  const media = useEditor((s) => (selection.length === 1 ? findClip(s.snap!.project, selection[0])?.clip.content.type === "media" : false));

  useEffect(() => {
    if (timeUs === null) return;
    let alive = true;
    api
      .layerBounds(timeUs)
      .then((b) => alive && setBounds(free(b)))
      .catch(() => alive && setBounds([]));
    return () => {
      alive = false;
    };
  }, [timeUs, revision]);

  const only = useEditor((s) => (s.selection.length === 1 ? findClip(s.snap!.project, s.selection[0])?.clip : undefined));
  const heldMask = useHeldMask(only?.id ?? null, only ? masksOf(transformAtPlayhead(only, timeUs ?? 0)).length : 0);

  const source: LayerSource = {
    heldMask,
    canvas,
    bounds,
    current: () => api.layerBounds(useEditor.getState().timeUs).then(free),
    settled: (last) => last.then(() => api.layerBounds(useEditor.getState().timeUs)).then(free),
    onBounds: setBounds,
    selected: selection.length === 1 ? selection[0] : null,
    isOnlySelected: (id) => {
      const sel = useEditor.getState().selection;
      return sel.length === 1 && sel[0] === id;
    },
    select: (id) => useEditor.getState().select(id ? [id] : []),
    transform: (id) => {
      const found = findClip(project(), id);
      return found ? transformAtPlayhead(found.clip, useEditor.getState().timeUs) : null;
    },
    flips: (id) => {
      const found = findClip(project(), id);
      return found ? flipsOf(found.clip) : NO_FLIPS;
    },
    // The store builds the edit from the latest confirmed clip, so a keyframe written earlier
    // in this gesture is updated, not duplicated, and other fields are never reverted.
    // On All captions a caption takes every caption of its track with it, as Position does; one with keyframes moves alone.
    change: (id, patch, key) => {
      const found = findClip(project(), id);
      const everyCaption = found && isCaptionTrack(found.track) && found.clip.keyframes.length === 0 && useStyleUi.getState().allCaptions;
      return everyCaption ? placeCaptions(patch, key, found.track.id) : setClipTransform(id, patch, key);
    },
    croppable: (id) => id === selection[0] && media,
    shape: (id) => {
      const c = findClip(project(), id)?.clip.content;
      return c?.type === "shape" && !isLine(c.kind) ? { width: c.style.width, height: c.style.height } : null;
    },
    stretch: (id, size, patch, key) => {
      const timeUs = useEditor.getState().timeUs;
      return editClip(
        id,
        (c, _track, project) => (c.content.type === "shape" ? [{ type: "updateClip", clipId: c.id, shapeStyle: { ...c.content.style, ...size } }, transformEdit(c, project, timeUs, patch)] : null),
        key,
      );
    },
    radius: (id) => shapeRadius(project(), id),
    shapeHit: (id) => shapeHit(findClip(project(), id)?.clip),
    locked: () => !!useEditor.getState().aiRun,
    hidden: playing,
    open: (id) => croppable(id) && startCrop(id),
  };
  return <LayerBox width={width} height={height} bleed={bleed} source={source} />;
}

/** The layer's masks where its box shows them, after the picture's flip. */
function shownMasks(source: LayerSource, id: string) {
  const flips = source.flips?.(id) ?? NO_FLIPS;
  return masksOf(source.transform(id)).map((mask) => flipMask(mask, flips));
}

/** The selection box and its gestures over any picture of layers; see `LayerOverlay`. */
export function LayerBox({ width, height, bleed, source }: { width: number; height: number; bleed: { x: number; y: number }; source: LayerSource }) {
  const { canvas, bounds } = source;
  const locked = useAiLocked();
  const ref = useRef<HTMLDivElement>(null);
  const [live, setLive] = useState<{ corners: Pt[]; frame?: Pt[]; guides: Guides; turn?: TurnHandle } | null>(null);
  // Ends the running gesture's window listeners and frame request; also called on unmount.
  const stop = useRef<(() => void) | null>(null);
  // The gesture outlives renders; it reads the source as it is now.
  const src = useRef(source);
  src.current = source;
  const k = width / canvas.width;

  useEffect(() => () => stop.current?.(), []);

  const toCanvas = (x: number, y: number): Pt => {
    const r = ref.current!.getBoundingClientRect();
    return [(x - r.left) / k, (y - r.top) / k];
  };

  /** Changed transform fields, box and guides for the pointer at `p` during gesture `g`. */
  const solve = (g: Gesture, p: Pt, shift: boolean): { patch: Partial<Transform>; size?: Partial<ShapeSize>; corners: Pt[]; guides: Guides; turn?: TurnHandle } => {
    // The layer scales and turns about the centre of the whole picture, which a crop moves off the box's centre.
    const pivot = centreOf(g.frame);
    const size: Pt = [canvas.width, canvas.height];
    // A click that shakes a pixel does not snap the layer away.
    const tol = Math.hypot(p[0] - g.start[0], p[1] - g.start[1]) * k < SNAP_SCREEN_PX ? 0 : SNAP_SCREEN_PX / k;
    const t = { ...g.base };
    let corners = g.corners;
    // How far each corner moves per unit of the gesture; a rotation does not snap.
    const each = (v: Pt) => g.corners.map(() => v);
    let vel = each([0, 0]);
    let turn: TurnHandle | undefined;
    if (g.mode === "move") {
      const shifted = (dx: number, dy: number) => g.corners.map(([x, y]): Pt => [x + dx, y + dy]);
      let dx = p[0] - g.start[0];
      let dy = p[1] - g.start[1];
      dx += snapBy(shifted(dx, dy), each([1, 0]), size, tol, true);
      dy += snapBy(shifted(dx, dy), each([0, 1]), size, tol, true);
      t.x = g.base.x + dx / canvas.width;
      t.y = g.base.y + dy / canvas.height;
      corners = shifted(dx, dy);
      vel = each([1, 1]);
    } else if (g.mode === "scale") {
      const scaled = (ratio: number) => g.corners.map(([x, y]): Pt => [pivot[0] + (x - pivot[0]) * ratio, pivot[1] + (y - pivot[1]) * ratio]);
      vel = g.corners.map(([x, y]): Pt => [x - pivot[0], y - pivot[1]]);
      let ratio = Math.hypot(p[0] - pivot[0], p[1] - pivot[1]) / Math.max(1, Math.hypot(g.start[0] - pivot[0], g.start[1] - pivot[1]));
      ratio += snapBy(scaled(ratio), vel, size, tol, false);
      t.scale = Math.max(0.1, Math.min(10, g.base.scale * ratio));
      corners = scaled(t.scale / g.base.scale);
    } else if (g.mode === "rotate") {
      let rot = g.base.rotation + angleOf(pivot, p) - angleOf(pivot, g.start);
      rot = ((((rot + 180) % 360) + 360) % 360) - 180;
      if (shift) rot = Math.round(rot / 15) * 15;
      t.rotation = Math.round(rot * 10) / 10;
      const turned = (q: Pt) => rotateAbout(q, pivot, t.rotation - g.base.rotation);
      corners = g.corners.map(turned);
      turn = g.turn && { from: turned(g.turn.from), at: turned(g.turn.at) };
    } else {
      const base = { ...g.base, crop: flipCrop(g.base.crop ?? NO_CROP, g.flips) };
      const drag = { edge: g.mode, corners: g.corners, frame: g.frame, base, from: g.start };
      if (g.shape) return stretchDrag(drag, g.shape, p, size, tol);
      const { crop, corners, guides } = cropDrag(drag, p, size, tol);
      return { patch: { crop: flipCrop(crop, g.flips) }, corners, guides };
    }
    const patch = g.mode === "move" ? { x: t.x, y: t.y } : g.mode === "scale" ? { scale: t.scale } : { rotation: t.rotation };
    return { patch, corners, guides: guidesOf(corners, vel, size, g.mode === "move"), turn };
  };

  const run = (g: Gesture, initial: { x: number; y: number; shift: boolean }) => {
    stop.current?.();
    let latest = initial;
    let raf = 0;
    let lastEdit: Promise<unknown> | null = null;
    const apply = () => {
      raf = 0;
      if (!ref.current) return;
      const to = toCanvas(latest.x, latest.y);
      if (g.mode === "move" && !lastEdit && Math.hypot(to[0] - g.start[0], to[1] - g.start[1]) * k < SHAKE) return;
      const { patch, size, corners, guides, turn } = solve(g, to, latest.shift);
      // While cropping, a dashed outline shows the whole layer.
      setLive({ corners, frame: g.mode in NO_CROP && !g.shape ? g.frame : undefined, guides, turn });
      lastEdit = size && src.current.stretch ? src.current.stretch(g.clipId, size, patch, g.key) : src.current.change(g.clipId, patch, g.key);
    };
    const halt = () => {
      cancelAnimationFrame(raf);
      raf = 0;
      stop.current = null;
    };
    const settle = () => {
      if (!lastEdit) return setLive(null);
      setLive((l) => l && { ...l, guides: { x: [], y: [] } });
      // Keep the live box until the engine reports where the layer ended up, so it never jumps back.
      src.current
        .settled(lastEdit)
        .then((b) => ref.current && src.current.onBounds(b))
        .catch(() => undefined)
        .finally(() => ref.current && setLive(null));
    };
    const unfollow = followPointer({
      move: (e) => {
        latest = { x: e.clientX, y: e.clientY, shift: e.shiftKey };
        if (!raf) raf = requestAnimationFrame(apply);
      },
      up: () => {
        const pending = raf !== 0;
        halt();
        if (pending) apply();
        settle();
      },
      // The system took the pointer (e.g. a touch turned into a scroll): keep what was applied.
      cancel: () => {
        halt();
        settle();
      },
    });
    stop.current = () => {
      unfollow();
      halt();
    };
  };

  const begin = (mode: Mode, b: LayerBounds, e: { clientX: number; clientY: number }) => {
    const base = src.current.transform(b.clipId);
    if (!base) return null;
    const shape = mode in NO_CROP ? (src.current.shape?.(b.clipId) ?? null) : null;
    const flips = src.current.flips?.(b.clipId) ?? NO_FLIPS;
    return { mode, shape, clipId: b.clipId, corners: b.corners as Pt[], frame: b.frame as Pt[], base, flips, start: toCanvas(e.clientX, e.clientY), key: `preview:${b.clipId}:${Date.now()}` };
  };

  /** The top-most of the layers under the pointer. */
  const layerAt = (list: LayerBounds[], e: { clientX: number; clientY: number }) => {
    const [p, at] = [toCanvas(e.clientX, e.clientY), src.current];
    return list.findLast((b) => onLayer(p, b, { radius: at.radius(b.clipId), masks: shownMasks(at, b.clipId), shape: at.shapeHit?.(b.clipId) }, MIN_HIT / k));
  };

  const onDoubleClick = async (e: React.MouseEvent) => {
    if (source.hidden || !source.open || (e.target as Element).closest("[data-handle]")) return;
    const at = { clientX: e.clientX, clientY: e.clientY };
    const list = await src.current.current().catch(() => []);
    const hit = ref.current && layerAt(list, at);
    if (hit) src.current.open?.(hit.clipId);
  };

  // Moves that arrive while the bounds request is in flight are replayed once it resolves.
  const onPointerDown = async (e: React.PointerEvent) => {
    if (e.button !== 0 || source.hidden) return;
    const down = { clientX: e.clientX, clientY: e.clientY };
    let latest = { x: e.clientX, y: e.clientY, shift: e.shiftKey };
    let released = false;
    const release = () => (released = true);
    stop.current?.();
    const unfollow = followPointer({ move: (ev) => (latest = { x: ev.clientX, y: ev.clientY, shift: ev.shiftKey }), up: release, cancel: release });
    const detach = () => {
      unfollow();
      stop.current = null;
    };
    stop.current = detach;
    let list: LayerBounds[] = [];
    try {
      list = await src.current.current();
    } catch {
      /* no bounds: nothing to select */
    }
    // Unmounted or replaced by another gesture while waiting.
    if (stop.current !== detach) return;
    detach();
    if (!ref.current) return;
    const at = src.current;
    at.onBounds(list);
    if (list.length === 0) return;
    const hit = layerAt(list, down);
    if (!hit) {
      at.select(null);
      return;
    }
    if (!at.isOnlySelected(hit.clipId)) at.select(hit.clipId);
    // While the AI edits, a click still selects but nothing moves.
    if (released || at.locked()) return;
    const g = begin("move", hit, down);
    if (g) run(g, latest);
  };

  const onHandle = (mode: Mode, b: LayerBounds, turn?: TurnHandle) => (e: React.PointerEvent) => {
    if (e.button !== 0 || src.current.locked()) return;
    e.stopPropagation();
    const g = begin(mode, b, e);
    if (g) run({ ...g, turn }, { x: e.clientX, y: e.clientY, shift: e.shiftKey });
  };

  const selected = source.selected === null ? undefined : bounds.find((b) => b.clipId === source.selected);
  const corners = live?.corners ?? (selected?.corners as Pt[] | undefined);
  const screen = corners?.map(([x, y]) => [x * k, y * k] as Pt);
  const croppable = !!selected && source.croppable(selected.clipId);
  const shape = selected && selected.clipId === source.selected ? (source.shape?.(selected.clipId) ?? null) : null;
  const held = source.heldMask ?? -1;
  const edges = (selected && !live ? shownMasks(source, selected.clipId) : []).flatMap((mask, i) => {
    if (i === held) return [];
    const { closed, lines } = maskOutline(selected!.frame as Pt[], mask);
    return lines.map((line) => ({ kind: mask.kind, closed, points: line.map(([x, y]) => `${x * k},${y * k}`).join(" ") }));
  });
  const handles = !locked && held < 0;
  const frameClip = selected ? (selected.frame as Pt[]).map(([x, y]) => `${x * k},${y * k}`).join(" ") : "";
  // Visible preview area in overlay coordinates; the preview clips everything outside it.
  const pad = HANDLE / 2 + 1;
  const pin = (p: Pt): Pt => [
    Math.max(-bleed.x + pad, Math.min(width + bleed.x - pad, p[0])),
    Math.max(-bleed.y + pad, Math.min(height + bleed.y - pad, p[1])),
  ];
  const times = (p: Pt, by: number): Pt => [p[0] * by, p[1] * by];
  const turn = live?.turn
    ? { from: pin(times(live.turn.from, k)), at: pin(times(live.turn.at, k)) }
    : screen && turnHandle(screen, selected && !live ? times(centreOf(selected.frame as Pt[]), k) : null, pin, ROTATE_GAP, ROTATE_CLEAR);
  const guide = "pointer-events-none absolute bg-warn shadow-[0_0_0_1px_rgba(0,0,0,0.55)]";

  return (
    <div ref={ref} className="absolute inset-0" style={{ cursor: selected && !locked ? "move" : "default" }} onPointerDown={onPointerDown} onDoubleClick={onDoubleClick} data-testid="layer-overlay">
      {screen && selected && !source.hidden && (
        <>
          <svg className="pointer-events-none absolute inset-0 overflow-visible" width={width} height={height}>
            {live?.frame && (
              <polygon points={live.frame.map(([x, y]) => `${x * k},${y * k}`).join(" ")} fill="none" stroke="var(--color-fg)" strokeOpacity={0.6} strokeWidth={1} strokeDasharray="4 4" />
            )}
            {edges.length > 0 && (
              <clipPath id={`layer-frame-${selected.clipId}`}>
                <polygon points={frameClip} />
              </clipPath>
            )}
            {edges.map(({ kind, closed, points }, i) => {
              const look = { "data-mask-edge": kind, points, fill: "none", stroke: "var(--color-fg)", strokeOpacity: 0.8, strokeWidth: 1, strokeDasharray: "5 4" };
              return closed ? <polygon key={i} {...look} /> : <polyline key={i} clipPath={`url(#layer-frame-${selected.clipId})`} {...look} />;
            })}
            <polygon points={screen.map((p) => p.join(",")).join(" ")} fill="none" stroke="var(--color-fg)" strokeOpacity={held < 0 ? 0.9 : 0.45} strokeWidth={1} />
            {handles && turn && <line x1={turn.from[0]} y1={turn.from[1]} x2={turn.at[0]} y2={turn.at[1]} stroke="var(--color-fg)" strokeOpacity={0.72} strokeWidth={1} />}
          </svg>
          {/* Over the box's outline, which would hide a guide on the frame's edge. */}
          {live?.guides.x.map((x) => <div key={`x${x}`} data-guide="x" className={`${guide} inset-y-0 w-px`} style={{ left: Math.min(width - 1, Math.max(0, x * k - 0.5)) }} />)}
          {live?.guides.y.map((y) => <div key={`y${y}`} data-guide="y" className={`${guide} inset-x-0 h-px`} style={{ top: Math.min(height - 1, Math.max(0, y * k - 0.5)) }} />)}
          {handles && screen.map(pin).map(([x, y], i) => (
            <div
              key={i}
              role="presentation"
              data-handle="scale"
              onPointerDown={onHandle("scale", selected)}
              className="absolute rounded-[2px] border border-black/[.67] bg-fg"
              style={{ left: x - HANDLE / 2, top: y - HANDLE / 2, width: HANDLE, height: HANDLE, cursor: i % 2 === 0 ? "nwse-resize" : "nesw-resize" }}
            />
          ))}
          {handles &&
            (croppable || shape) &&
            EDGE_CORNERS.map(({ edge, from, to }) => {
              // On a short edge the bar would cover the corner handles; the inspector still crops or sizes it.
              if (Math.hypot(screen[to][0] - screen[from][0], screen[to][1] - screen[from][1]) < CROP_BAR + 2 * HANDLE + 8) return null;
              const [x, y] = pin([(screen[from][0] + screen[to][0]) / 2, (screen[from][1] + screen[to][1]) / 2]);
              const angle = angleOf(screen[from], screen[to]);
              return (
                <div
                  key={edge}
                  role="presentation"
                  title={shape ? `Drag to stretch the ${edge} edge` : `Drag to crop the ${edge} edge`}
                  data-handle={`${shape ? "stretch" : "crop"}-${edge}`}
                  onPointerDown={onHandle(edge, selected)}
                  className="absolute rounded-full border border-black/60 bg-fg"
                  style={{
                    left: x - CROP_BAR / 2,
                    top: y - 2.5,
                    width: CROP_BAR,
                    height: 5,
                    transform: `rotate(${angle}deg)`,
                    cursor: edge === "left" || edge === "right" ? "ew-resize" : "ns-resize",
                  }}
                />
              );
            })}
          {handles && turn && <div
            role="presentation"
            title="Rotate (Shift snaps to 15°)"
            data-handle="rotate"
            onPointerDown={onHandle("rotate", selected, { from: times(turn.from, 1 / k), at: times(turn.at, 1 / k) })}
            className="absolute rounded-full border border-black/60 bg-fg"
            style={{ left: turn.at[0] - 5.5, top: turn.at[1] - 5.5, width: 11, height: 11, cursor: "grab" }}
          />}
        </>
      )}
    </div>
  );
}
