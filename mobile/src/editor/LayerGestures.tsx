import * as Haptics from 'expo-haptics';
import { useMemo, useRef, useState } from 'react';
import { PanResponder, StyleSheet, View, type GestureResponderEvent } from 'react-native';
import Svg, { ClipPath, Defs, Polygon } from 'react-native-svg';

import { alongQuad, onLayer, shapeHit, type Pt } from '../../../src/lib/hit';
import { transformAtPlayhead } from '../../../src/lib/keyframes';
import {
  EDGE_CORNERS,
  centreOf,
  cropDrag,
  guidesOf,
  rotateAbout,
  snapBy,
  stretchDrag,
  type Edge,
  type Guides,
  type ShapeSize,
} from '../../../src/lib/layerBox';
import { maskOutline } from '../../../src/lib/mask';
import { findClip, transformEdit } from '../../../src/lib/project';
import { isLine } from '../../../src/lib/shapes';
import type { EditCmd, LayerBounds, Mask, Transform } from '../../../src/lib/types';
import { call, edit, useEngine } from '../engine';
import { color } from '../theme';
import type { Clip, Project } from '../types';
import { captionAt, editedCaptions, useCaptionUi } from './captions';
import { fail } from './controls';
import { placeCanvas, useLayers } from './layers';
import { CROP } from './panels/Crop';
import { FollowBox, useFollowBox } from './panels/Follow';
import { MASK } from './panels/Mask';
import { SHAPE } from './panels/Shape';
import { transformOf } from './panels/Transform';
import { endEdits, showEdits } from './previewEdits';
import { CAPTION_EDIT, MAIN_TRACK, TEXT_EDIT, clipKind, isCaptionTrack, openPanel, select, useEditor, useLock, type Item } from './state';

const SNAP_PT = 8;
const SLOP_PT = 14;
const MOVED_PT = 4;
/** A line or an arrow thinner than this still catches a finger this wide. */
const FINGER_PT = 28;
/** How far from an edge a finger still takes it, while a panel lets the edges be dragged. */
const EDGE_PT = 24;
const ROTATE_SNAP = 4;
const MASK_SNAP = 0.02;

const dist = (a: Pt, b: Pt) => Math.hypot(b[0] - a[0], b[1] - a[1]);
const angleOf = (a: Pt, b: Pt) => (Math.atan2(b[1] - a[1], b[0] - a[0]) * 180) / Math.PI;
const middle = (a: Pt, b: Pt): Pt => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
const near = (v: number, to: number, by: number) => (Math.abs(v - to) < by ? to : v);
/** An angle in −180 to 180, pulled onto the quarter turn it is almost at. */
function turned(angle: number, snap: boolean) {
  const kept = ((((angle + 180) % 360) + 360) % 360) - 180;
  return snap ? near(kept, Math.round(kept / 90) * 90, ROTATE_SNAP) : kept;
}

function toSegment(p: Pt, a: Pt, b: Pt) {
  const len = dist(a, b) ** 2 || 1;
  const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1])) / len));
  return dist(p, [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
}

/** Whether `p` is inside the convex quad or within `slop` of its edges, so a finger finds a thin text. */
function nearQuad(p: Pt, q: Pt[], slop: number) {
  let sign = 0;
  let inside = true;
  for (let i = 0; i < 4; i++) {
    const [a, b] = [q[i], q[(i + 1) % 4]];
    const cross = Math.sign((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]));
    if (cross !== 0 && sign !== 0 && cross !== sign) inside = false;
    if (cross !== 0) sign = cross;
  }
  return inside || q.some((a, i) => toSegment(p, a, q[(i + 1) % 4]) <= slop);
}

/** What the fingers change of the selected layer: its place, or while the panel for it is open an edge of its crop or
 * of a shape, or its mask. */
type Mode = 'place' | 'crop' | 'stretch' | 'mask';

function modeOf(clip: Clip | null, panel: string | null, mask: boolean): Mode {
  const c = clip?.content;
  if (panel === CROP && (c?.type === 'media' || c?.type === 'shape')) return 'crop';
  if (panel === SHAPE && c?.type === 'shape' && !isLine(c.kind)) return 'stretch';
  return panel === MASK && mask ? 'mask' : 'place';
}

/** Where a layer is, as the engine drew it or as the fingers have it: the visible part and the whole of it. */
type Shown = { corners: Pt[]; frame: Pt[] };

type Gesture = {
  mode: Mode;
  edge: Edge | null;
  clipId: string;
  tUs: number;
  /** Every caption of the track moves with the one under the finger. */
  captions: string | null;
  base: Transform;
  from: Shown;
  touches: Pt[];
  moved: boolean;
  /** Two fingers were down, so the layer may have been scaled and turned too. */
  turned: boolean;
  now: Transform;
  live: Shown;
  /** A shape's size at the start and as it is stretched. */
  size: ShapeSize | null;
  stretched: ShapeSize | null;
  snapped: boolean;
};

/** A finger that has not moved yet: the layer it is on, whether it holds the selected one, and which of its edges. */
type Press = { at: Pt; hit: LayerBounds | null; holds: boolean; edge: Edge | null };

type Box = { width: number; height: number };

/**
 * The topmost layer at `p`, in canvas pixels, `k` points each. A thin line catches a finger beside it, and so does any
 * picture or text over the video, which fills the frame, when the finger misses its box by a little.
 */
function layerAt(project: Project, layers: LayerBounds[], p: Pt, tUs: number, k: number): LayerBounds | null {
  const hit = layers.findLast((layer) => {
    const clip = findClip(project, layer.clipId)?.clip;
    if (!clip) return false;
    const radius = clip.content.type === 'media' ? (clip.content.shape?.radius ?? 0) : 0;
    return onLayer(p, layer, { radius, mask: transformAtPlayhead(clip, tUs).mask, shape: shapeHit(clip) }, FINGER_PT / k);
  });
  const onVideo = (layer: LayerBounds) => findClip(project, layer.clipId)?.track.id === MAIN_TRACK;
  if (hit && !onVideo(hit)) return hit;
  const beside = ({ corners }: LayerBounds) => !nearQuad(p, corners as Pt[], 0) && nearQuad(p, corners as Pt[], SLOP_PT / k);
  return layers.findLast((layer) => !onVideo(layer) && beside(layer)) ?? hit ?? null;
}

/** What a tap on the preview does: selects the layer under it, lets go of the selected one, or opens the words of a
 * selected text or caption. */
function tapLayer(project: Project, hit: LayerBounds | null) {
  const { picked, selection } = useEditor.getState();
  const found = hit && findClip(project, hit.clipId);
  if (picked) {
    if (found)
      useEditor.setState({
        picked: picked.includes(found.clip.id) ? picked.filter((id) => id !== found.clip.id) : [...picked, found.clip.id],
      });
    return;
  }
  if (!found) return select(null);
  if (selection?.clipId !== found.clip.id) return select({ trackId: found.track.id, clipId: found.clip.id });
  const kind = clipKind(found.track);
  if (kind === 'text' || kind === 'caption') openPanel(kind === 'text' ? TEXT_EDIT : CAPTION_EDIT);
  else select(null);
}

/** The edits that keep the layer as the gesture has it; a caption may take its whole track along (`hold`). */
function editsOf(project: Project, g: Gesture): EditCmd[] {
  const { x, y, scale, rotation, crop, mask } = g.now;
  const patch = {
    place: g.turned ? { x, y, scale, rotation } : { x, y },
    crop: { crop },
    mask: { mask },
    stretch: { x, y },
  }[g.mode];
  if (g.captions) return [{ type: 'restyleTrack', trackId: g.captions, transform: { x, y, ...(g.turned ? { scale, rotation } : {}) } }];
  const clip = findClip(project, g.clipId)?.clip;
  if (!clip) return [];
  const moved = transformEdit(clip, project, g.tUs, patch);
  if (!g.stretched || clip.content.type !== 'shape') return [moved];
  return [{ type: 'updateClip', clipId: clip.id, shapeStyle: { ...clip.content.style, ...g.stretched } }, moved];
}

/**
 * The layers of the preview under the fingers. A tap selects the topmost one, and beside every layer lets the selected
 * one go. The selected layer has its frame: one finger moves it, two fingers anywhere scale and turn it about its centre
 * and move it, snapping to the frame's edges and middle as the desktop's selection box does. A drag that starts on
 * another picture or text over the video selects and moves that one. While Crop is open a finger on an edge crops it and
 * while a shape's look is open it stretches the shape; while Mask is open the fingers move, size and turn the mask; Follow
 * puts its own box in place of all this. While the Captions panel is open, the caption under the playhead is held as if it
 * were selected, and moves every caption with it. One gesture is one undo step; on a clip with keyframes it changes the
 * keyframe at the playhead.
 */
export function LayerGestures({ project, item, box }: { project: Project; item: Item | null; box: Box }) {
  const following = useFollowBox(project, item);
  if (following && item) return <FollowBox project={project} clip={item.clip} box={box} />;
  return <Layers project={project} item={item} box={box} />;
}

function Layers({ project, item, box }: { project: Project; item: Item | null; box: Box }) {
  const lock = useLock();
  const tUs = useEngine((s) => (s.transport.playing ? null : s.transport.tUs));
  const scrubbing = useEngine((s) => s.scrubbing);
  const panel = useEditor((s) => s.panel);
  const free = panel === null;
  const translation = useCaptionUi((s) => s.translation);
  const captions = panel === 'captions' ? editedCaptions(project, translation) : null;
  const clip = item ? (item.kind !== 'audio' && transformOf(item.clip) ? item.clip : null) : tUs === null ? null : captionAt(captions, tUs);
  const shown = !!clip && tUs !== null && tUs >= clip.startUs && tUs < clip.startUs + clip.durationUs;
  const [layers, setLayers] = useLayers(shown || !scrubbing);
  const [live, setLive] = useState<(Shown & { guides: Guides; mask?: Mask | null }) | null>(null);
  const { cw, ch, k, ox, oy } = placeCanvas(project, box);

  const layer = useMemo(() => (layers.find((l) => l.clipId === clip?.id) as Shown | undefined) ?? null, [layers, clip?.id]);
  const mask = (shown && transformAtPlayhead(clip, tUs).mask) || null;
  const mode = modeOf(clip, panel, !!mask);
  const onMain = item?.kind === 'video';
  // Bars of edges out of sight wait at the rim: of the canvas for the main video, which is cut there, else of the preview.
  const pad = 3 / k;
  const rim = onMain
    ? { left: pad, top: pad, right: cw - pad, bottom: ch - pad }
    : { left: pad - ox / k, top: pad - oy / k, right: (box.width - ox) / k - pad, bottom: (box.height - oy) / k - pad };
  const pin = ([x, y]: Pt): Pt => [Math.max(rim.left, Math.min(rim.right, x)), Math.max(rim.top, Math.min(rim.bottom, y))];
  const state = { project, layers, shown, layer, clip, lock, k, ox, oy, cw, ch, playing: tUs === null, free, mode, pin };
  const now = useRef(state);
  now.current = state;
  const press = useRef<Press | null>(null);
  const gesture = useRef<Gesture | null>(null);
  /** The gesture whose edit is on its way; the next one on the same layer goes on from where it left it. */
  const saving = useRef<Gesture | null>(null);

  const touchesOf = (e: GestureResponderEvent) => e.nativeEvent.touches.map((t): Pt => [t.pageX, t.pageY]);
  const canvasPoint = (e: GestureResponderEvent): Pt => {
    const { k, ox, oy } = now.current;
    return [(e.nativeEvent.locationX - ox) / k, (e.nativeEvent.locationY - oy) / k];
  };

  /** The edge of the selected layer a finger at `p` takes, while edges can be dragged; the middle of a small one is left to move it. */
  const edgeAt = (p: Pt): Edge | null => {
    const { mode, shown, layer, k, pin } = now.current;
    if (!shown || !layer || (mode !== 'crop' && mode !== 'stretch')) return null;
    const { corners } = layer;
    const reach = EDGE_PT / k;
    const within = nearQuad(p, corners, 0)
      ? Math.min(reach, Math.min(dist(corners[0], corners[1]), dist(corners[0], corners[3])) / 4)
      : reach;
    let best: Edge | null = null;
    let least = within;
    for (const { edge, from, to } of EDGE_CORNERS) {
      const [a, b] = [corners[from], corners[to]];
      const bar = pin(middle(a, b));
      const far = Math.min(toSegment(p, a, b), dist(p, bar) <= reach ? (dist(p, bar) / reach) * within : Infinity);
      if (far <= least) [best, least] = [edge, far];
    }
    return best;
  };

  /** Takes hold of a layer with the fingers that are down; null when it cannot move now. */
  const hold = (clipId: string, at: Shown, touches: Pt[], mode: Mode, edge: Edge | null = null): Gesture | null => {
    const project = useEngine.getState().snapshot?.project;
    const found = project && findClip(project, clipId);
    if (now.current.lock) {
      useEngine.setState({ error: now.current.lock });
      return null;
    }
    if (!found || !transformOf(found.clip)) return null;
    const { content, keyframes } = found.clip;
    const tUs = useEngine.getState().transport.tUs;
    const before = saving.current?.clipId === clipId ? saving.current : null;
    const base = before?.now ?? transformAtPlayhead(found.clip, tUs);
    const from = before?.live ?? at;
    const every = useCaptionUi.getState().all && isCaptionTrack(found.track) && keyframes.length === 0;
    return {
      mode,
      edge,
      clipId,
      tUs,
      captions: every ? found.track.id : null,
      base,
      from,
      touches,
      moved: false,
      turned: touches.length >= 2,
      now: base,
      live: from,
      size: before?.stretched ?? (content.type === 'shape' ? { width: content.style.width, height: content.style.height } : null),
      stretched: null,
      snapped: false,
    };
  };

  const begin = (e: GestureResponderEvent) => {
    const { project, layers, layer, clip, k, mode } = now.current;
    const touches = touchesOf(e);
    if (touches.length >= 2) {
      press.current = null;
      gesture.current = clip && layer ? hold(clip.id, layer, touches, mode === 'mask' ? 'mask' : 'place') : null;
      return;
    }
    const at = canvasPoint(e);
    const holds = !!layer && (mode === 'mask' || nearQuad(at, layer.corners, SLOP_PT / k));
    press.current = { at: touches[0], hit: layerAt(project, layers, at, useEngine.getState().transport.tUs, k), holds, edge: edgeAt(at) };
  };

  const move = (e: GestureResponderEvent) => {
    const touches = touchesOf(e);
    const p = press.current;
    if (p) {
      if (touches.length === 1 && dist(touches[0], p.at) <= MOVED_PT) return;
      press.current = null;
      gesture.current = grab(p, touches);
    }
    const g = gesture.current;
    if (!g) return;
    if (touches.length !== g.touches.length) {
      // An edge follows the finger that took it, so it stays where it is once another one comes.
      if (g.edge) return void (g.touches = []);
      Object.assign(g, { base: g.now, from: g.live, touches, turned: g.turned || touches.length >= 2 });
      return;
    }
    if (!g.moved && !touches.some((p, i) => dist(p, g.touches[i]) > MOVED_PT)) return;
    g.moved = true;
    drag(g, touches);
  };

  /** The layer a finger that starts to move takes: the selected one it holds, else the one under it, selected with it. The
   * main video fills the frame, so it moves only once it is selected. */
  const grab = (p: Press, touches: Pt[]): Gesture | null => {
    const { project, clip, layer, free, mode } = now.current;
    const start = touches.length === 1 ? [p.at] : touches;
    if (p.edge && touches.length === 1 && clip && layer) return hold(clip.id, layer, start, mode, p.edge);
    if ((p.holds || touches.length >= 2) && clip && layer) return hold(clip.id, layer, start, mode === 'mask' ? 'mask' : 'place');
    const found = p.hit && findClip(project, p.hit.clipId);
    if (!p.hit || !found || !free || found.track.id === MAIN_TRACK || useEditor.getState().picked) return null;
    const g = hold(found.clip.id, p.hit as Shown, start, 'place');
    if (g) select({ trackId: found.track.id, clipId: found.clip.id });
    return g;
  };

  const drag = (g: Gesture, touches: Pt[]) => {
    const guides = g.edge ? dragEdge(g, g.edge, touches) : g.mode === 'mask' ? dragMask(g, touches) : dragLayer(g, touches);
    setLive({ ...g.live, guides, mask: g.now.mask });
    const cmds = editsOf(now.current.project, g);
    if (cmds.length > 0) showEdits(cmds);
  };

  const tick = (g: Gesture, snapped: boolean) => {
    if (snapped && !g.snapped) Haptics.selectionAsync().catch(() => {});
    g.snapped = snapped;
  };

  /** How far the fingers went: along the canvas, how much further apart they are, and by which angle they turned. */
  const travel = (g: Gesture, touches: Pt[]) => {
    const { k } = now.current;
    const two = touches.length >= 2;
    const [m, m0] = two ? [middle(touches[0], touches[1]), middle(g.touches[0], g.touches[1])] : [touches[0], g.touches[0]];
    return {
      two,
      dx: (m[0] - m0[0]) / k,
      dy: (m[1] - m0[1]) / k,
      ratio: two ? dist(touches[0], touches[1]) / Math.max(1, dist(g.touches[0], g.touches[1])) : 1,
      angle: two ? angleOf(touches[0], touches[1]) - angleOf(g.touches[0], g.touches[1]) : 0,
    };
  };

  const dragLayer = (g: Gesture, touches: Pt[]): Guides => {
    const { k, cw, ch } = now.current;
    const { two, ratio, angle, ...by } = travel(g, touches);
    const scale = Math.max(0.1, Math.min(10, g.base.scale * ratio));
    const rotation = turned(g.base.rotation + angle, two);
    const pivot: Pt = [cw * (0.5 + g.base.x), ch * (0.5 + g.base.y)];
    const grown = scale / g.base.scale;
    const place = (dx: number, dy: number) => (p: Pt) => {
      const scaled: Pt = [pivot[0] + (p[0] - pivot[0]) * grown, pivot[1] + (p[1] - pivot[1]) * grown];
      const [x, y] = rotateAbout(scaled, pivot, rotation - g.base.rotation);
      return [x + dx, y + dy] as Pt;
    };
    const size: Pt = [cw, ch];
    const each = (v: Pt) => g.from.corners.map(() => v);
    const at = g.from.corners.map(place(by.dx, by.dy));
    const dx = by.dx + snapBy(at, each([1, 0]), size, SNAP_PT / k, true);
    const dy = by.dy + snapBy(at, each([0, 1]), size, SNAP_PT / k, true);
    g.live = { corners: g.from.corners.map(place(dx, dy)), frame: g.from.frame.map(place(dx, dy)) };
    const guides = guidesOf(g.live.corners, each([1, 1]), size, true);
    tick(g, guides.x.length + guides.y.length > 0 || (two && rotation % 90 === 0 && rotation !== g.base.rotation));
    g.now = {
      ...g.base,
      x: Math.round((g.base.x + dx / cw) * 10000) / 10000,
      y: Math.round((g.base.y + dy / ch) * 10000) / 10000,
      scale: Math.round(scale * 1000) / 1000,
      rotation: Math.round(rotation * 10) / 10,
    };
    return guides;
  };

  /** An edge of the crop, or of a shape, which grows from the edge across; where the finger is counts from where it took hold. */
  const dragEdge = (g: Gesture, edge: Edge, touches: Pt[]): Guides => {
    const { k, cw, ch } = now.current;
    const { dx, dy } = travel(g, touches);
    const held = { edge, ...g.from, base: g.base, from: [0, 0] as Pt };
    const size: Pt = [cw, ch];
    if (g.mode === 'stretch' && g.size) {
      const { patch, size: side, corners, frame, guides } = stretchDrag(held, g.size, [dx, dy], size, SNAP_PT / k);
      g.now = { ...g.base, ...patch };
      g.stretched = { ...g.size, ...side };
      g.live = { corners, frame };
      tick(g, guides.x.length + guides.y.length > 0);
      return guides;
    }
    const { crop, corners, guides } = cropDrag(held, [dx, dy], size, SNAP_PT / k);
    g.now = { ...g.base, crop };
    g.live = { corners, frame: g.from.frame };
    tick(g, guides.x.length + guides.y.length > 0);
    return guides;
  };

  /** The mask under the fingers, wherever on the preview they are; its middle holds onto the picture's. */
  const dragMask = (g: Gesture, touches: Pt[]): Guides => {
    const m = g.base.mask;
    if (!m) return { x: [], y: [] };
    const { two, dx, dy, ratio, angle } = travel(g, touches);
    const { frame } = g.from;
    const [u, v] = alongQuad(frame, [frame[0][0] + dx, frame[0][1] + dy]);
    const [x, y] = [near(m.x + u, 0, MASK_SNAP), near(m.y + v, 0, MASK_SNAP)];
    const rotation = turned(m.rotation + angle, two);
    const sized = (side: number) => Math.round(Math.max(0.01, Math.min(4, side * ratio)) * 1000) / 1000;
    g.now = {
      ...g.base,
      mask: {
        ...m,
        x: Math.round(x * 1000) / 1000,
        y: Math.round(y * 1000) / 1000,
        ...(two ? { width: sized(m.width), height: sized(m.height), rotation: Math.round(rotation * 10) / 10 } : {}),
      },
    };
    tick(g, (x === 0 && m.x !== 0) || (y === 0 && m.y !== 0) || (two && rotation % 90 === 0 && rotation !== m.rotation));
    return { x: [], y: [] };
  };

  const end = (e: GestureResponderEvent | null) => {
    const p = press.current;
    const g = gesture.current;
    press.current = gesture.current = null;
    if (p) {
      if (e && (now.current.free || useEditor.getState().picked)) tapLayer(now.current.project, p.hit);
      return;
    }
    if (!g?.moved) return setLive(null);
    setLive((l) => l && { ...l, guides: { x: [], y: [] } });
    const project = useEngine.getState().snapshot?.project;
    const cmds = project ? editsOf(project, g) : [];
    saving.current = g;
    (cmds.length > 0 ? edit(cmds) : Promise.resolve())
      .catch(fail)
      .then(() => {
        if (!gesture.current) endEdits();
        return call<LayerBounds[]>('layers', { tUs: g.tUs }).then(setLayers);
      })
      .catch(() => {})
      .finally(() => {
        if (saving.current !== g) return;
        saving.current = null;
        if (!gesture.current) setLive(null);
      });
  };

  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: (e) => {
        const { shown, layer, playing, free, k, mode } = now.current;
        if (playing || !k) return false;
        if (free || useEditor.getState().picked) return true;
        if (!shown || !layer) return false;
        const at = canvasPoint(e);
        return e.nativeEvent.touches.length >= 2 || mode === 'mask' || nearQuad(at, layer.corners, SLOP_PT / k) || edgeAt(at) !== null;
      },
      onMoveShouldSetPanResponder: (e) => now.current.shown && !!now.current.layer && e.nativeEvent.touches.length >= 2,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: begin,
      onPanResponderMove: move,
      onPanResponderRelease: end,
      onPanResponderTerminate: () => end(null),
    }),
  ).current;

  const drawn = shown ? (live ?? layer) : null;
  const edged = live?.mask ?? mask;
  // The main video is drawn inside the canvas, which cuts what is beyond it; other layers show their frame past it.
  const [dx, dy] = onMain ? [0, 0] : [ox, oy];
  const toScreen = ([x, y]: Pt): Pt => [dx + x * k, dy + y * k];
  const outline = drawn && (
    <>
      {mode === 'crop' && <Dashed points={drawn.frame.map(toScreen)} />}
      {edged && mode !== 'crop' && (
        <Dashed
          points={maskOutline(drawn.frame, edged).map(toScreen)}
          within={edged.kind === 'linear' ? drawn.frame.map(toScreen) : undefined}
        />
      )}
      <Frame corners={drawn.corners.map(toScreen)} plain={mode !== 'place'} />
      {(mode === 'crop' || mode === 'stretch') && !lock && (
        <Bars corners={drawn.corners.map(toScreen)} pin={(p) => toScreen(pin([(p[0] - dx) / k, (p[1] - dy) / k]))} />
      )}
    </>
  );
  return (
    <View style={[StyleSheet.absoluteFill, styles.area]} {...responder.panHandlers}>
      {onMain ? (
        <View pointerEvents="none" style={[styles.canvas, { left: ox, top: oy, width: cw * k, height: ch * k }]}>
          {outline}
        </View>
      ) : (
        outline
      )}
      {live?.guides.x.map((x) => (
        <View key={`x${x}`} pointerEvents="none" style={[styles.guide, { left: ox + x * k - 0.5, top: oy, width: 1, height: ch * k }]} />
      ))}
      {live?.guides.y.map((y) => (
        <View key={`y${y}`} pointerEvents="none" style={[styles.guide, { top: oy + y * k - 0.5, left: ox, height: 1, width: cw * k }]} />
      ))}
    </View>
  );
}

/** A white outline with a handle at each corner, turned as the clip is; `plain` leaves the handles out. */
function Frame({ corners, plain }: { corners: Pt[]; plain?: boolean }) {
  const [cx, cy] = centreOf(corners);
  const width = dist(corners[0], corners[1]);
  const height = dist(corners[0], corners[3]);
  const handles = [
    { left: -5, top: -5 },
    { right: -5, top: -5 },
    { left: -5, bottom: -5 },
    { right: -5, bottom: -5 },
  ];
  return (
    <View
      pointerEvents="none"
      style={[
        styles.box,
        { left: cx - width / 2, top: cy - height / 2, width, height, transform: [{ rotate: `${angleOf(corners[0], corners[1])}deg` }] },
      ]}>
      {!plain && handles.map((corner, i) => <View key={i} style={[styles.handle, corner]} />)}
    </View>
  );
}

/** A bar in the middle of each edge that can be dragged, at the rim for an edge out of sight. */
function Bars({ corners, pin }: { corners: Pt[]; pin: (p: Pt) => Pt }) {
  return EDGE_CORNERS.map(({ edge, from, to }) => {
    const [x, y] = pin(middle(corners[from], corners[to]));
    return (
      <View
        key={edge}
        pointerEvents="none"
        style={[
          styles.bar,
          { left: x - BAR / 2, top: y - BAR_HEIGHT / 2, transform: [{ rotate: `${angleOf(corners[from], corners[to])}deg` }] },
        ]}
      />
    );
  });
}

/** A dashed line around `points`: the whole of a cropped picture, or a mask's edge, of which only what is `within` shows. */
function Dashed({ points, within }: { points: Pt[]; within?: Pt[] }) {
  const path = (q: Pt[]) => q.map((p) => p.join(',')).join(' ');
  return (
    <Svg pointerEvents="none" style={StyleSheet.absoluteFill}>
      {within && (
        <Defs>
          <ClipPath id="within">
            <Polygon points={path(within)} />
          </ClipPath>
        </Defs>
      )}
      <Polygon
        points={path(points)}
        clipPath={within && 'url(#within)'}
        fill="none"
        stroke={color.fg}
        strokeOpacity={0.8}
        strokeWidth={1}
        strokeDasharray="5 4"
      />
    </Svg>
  );
}

const BAR = 32;
const BAR_HEIGHT = 6;

const styles = StyleSheet.create({
  area: { overflow: 'hidden' },
  canvas: { position: 'absolute', overflow: 'hidden' },
  box: { position: 'absolute', borderWidth: 1.5, borderColor: color.fg },
  handle: {
    position: 'absolute',
    width: 10,
    height: 10,
    borderRadius: 5,
    backgroundColor: '#fff',
    borderWidth: 1,
    borderColor: '#00000055',
  },
  bar: {
    position: 'absolute',
    width: BAR,
    height: BAR_HEIGHT,
    borderRadius: BAR_HEIGHT / 2,
    backgroundColor: '#fff',
    borderWidth: 1,
    borderColor: '#00000055',
  },
  guide: { position: 'absolute', backgroundColor: color.warn },
});
