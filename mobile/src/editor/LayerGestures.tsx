import * as Haptics from 'expo-haptics';
import { useEffect, useMemo, useRef, useState, type ComponentRef } from 'react';
import { PanResponder, Platform, StyleSheet, View, type GestureResponderEvent } from 'react-native';
import Svg, { ClipPath, Defs, Polygon } from 'react-native-svg';

import { cropEdits, dragCrop, type CropGrip } from '../../../src/lib/crop';
import { flipCrop, flipTransform, flipsOf, type Flips } from '../../../src/lib/flip';
import { alongQuad, maskHalf, onLayer, shapeHit, sidesOf, type Pt } from '../../../src/lib/hit';
import { masksOf, transformAtPlayhead, withMasks } from '../../../src/lib/keyframes';
import { EDGE_CORNERS, centreOf, cropDrag, cropQuad, stretchDrag, type Edge, type Guides, type ShapeSize } from '../../../src/lib/layerBox';
import { dragMask as draggedMask, maskOutline, maskValues, pathPoints, reshapePath } from '../../../src/lib/mask';
import { NO_CROP } from '../../../src/lib/presets';
import { findClip, lockedClips, transformEdit } from '../../../src/lib/project';
import { isLine } from '../../../src/lib/shapes';
import type { EditCmd, LayerBounds, Mask, Transform } from '../../../src/lib/types';
import { holdSides } from '../../modules/nuzky-engine';
import { call, edit, fail, useEngine } from '../engine';
import { sayWhy } from '../Messages';
import { color } from '../theme';
import type { Clip, Project } from '../types';
import { captionAt, editedCaptions, useCaptionUi } from './captions';
import { placeCanvas, useLayers } from './layers';
import { Loupe } from './Loupe';
import { MASK, MaskPen, POINT_PT, PointDots, useChosenMask, useMasks } from './MaskPen';
import { ObjectBrush, useObject } from './ObjectBrush';
import { ScreenPicker, usePickingScreen } from './panels/ChromaKey';
import { CROP, keptShare } from './panels/Crop';
import { FollowBox, useFollowBox } from './panels/Follow';
import { SHAPE } from './panels/Shape';
import { transformOf } from './panels/Transform';
import {
  Frame,
  GuideLines,
  MOVED_PT,
  SLOP_PT,
  SNAP_PT,
  angleOf,
  dist,
  draggedLayer,
  middle,
  near,
  nearQuad,
  outset,
  toSegment,
  travelled,
  turned,
  type Shown,
} from './placing';
import { endEdits, showEdits } from './previewEdits';
import {
  CAPTION_EDIT,
  MAIN_TRACK,
  TEXT_EDIT,
  clipKind,
  isCaptionTrack,
  openPanel,
  projectDuration,
  select,
  useEditor,
  useLock,
  type Item,
} from './state';

/** A line or an arrow thinner than this still catches a finger this wide. */
const FINGER_PT = 28;
/** How far from an edge a finger still takes it, while a panel lets the edges be dragged. */
const EDGE_PT = 24;
const MASK_SNAP = 0.02;
/** How much of each side of the screen, around a bar in its middle, Android gives up its Back for. */
const HELD_PT = 200;
/** How far around a shape its frame stands, so it hides neither the outline nor an arrow's head. */
const SHAPE_GAP = 6;

/** What the fingers change of the selected layer: its place, or while the panel for it is open an edge of its crop or
 * of a shape, or its mask. */
type Mode = 'place' | 'crop' | 'stretch' | 'mask';

function modeOf(clip: Clip | null, panel: string | null, mask: boolean): Mode {
  const c = clip?.content;
  if (panel === CROP && (c?.type === 'media' || c?.type === 'shape')) return 'crop';
  if (panel === SHAPE && c?.type === 'shape' && !isLine(c.kind)) return 'stretch';
  return panel === MASK && mask ? 'mask' : 'place';
}

const CROP_GRIPS: Record<Edge, CropGrip> = { left: [-1, 0], right: [1, 0], top: [0, -1], bottom: [0, 1] };

/** An edge under a finger, and how far from the edge itself the finger sees it: one out of sight waits at the rim. */
type Grip = { edge: Edge; off: Pt };

type Gesture = {
  mode: Mode;
  /** How the clip is mirrored: its crop and masks are kept of the picture as recorded, and dragged where they show. */
  flips: Flips;
  /** The width over the height a crop keeps while an edge is dragged; null on Free. */
  share: number | null;
  grip: Grip | null;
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
  /** The point of the drawn mask under the finger. */
  point: number | null;
  /** The chosen mask as the finger took it and its points as they are now. */
  reshaped: { index: number; held: Mask; points: Pt[]; size: Pt } | null;
  snapped: boolean;
};

/** A finger that has not moved yet: the layer it is on, whether it holds the selected one, and which of its edges or of the
 * points of its mask. */
type Press = { at: Pt; hit: LayerBounds | null; holds: boolean; grip: Grip | null; point: number | null };

type Box = { width: number; height: number };

/** The masks of `t` where the box of a clip mirrored by `flips` shows them. */
const shownMasks = (t: Transform, flips: Flips) => masksOf(flipTransform(t, flips));

/**
 * The topmost layer at `p`, in canvas pixels, `k` points each. A thin line catches a finger beside it, and so does any
 * picture or text over the video, which fills the frame, when the finger misses its box by a little. What is on a locked
 * track lets the finger through.
 */
function layerAt(project: Project, all: LayerBounds[], p: Pt, tUs: number, k: number): LayerBounds | null {
  const locked = lockedClips(project);
  const layers = all.filter((l) => !locked.has(l.clipId));
  const hit = layers.findLast((layer) => {
    const clip = findClip(project, layer.clipId)?.clip;
    if (!clip) return false;
    const radius = clip.content.type === 'media' ? (clip.content.shape?.radius ?? 0) : 0;
    return onLayer(p, layer, { radius, masks: shownMasks(transformAtPlayhead(clip, tUs), flipsOf(clip)), shape: shapeHit(clip) }, FINGER_PT / k);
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
  const { x, y, scale, rotation, crop } = g.now;
  const patch = {
    place: g.turned ? { x, y, scale, rotation } : { x, y },
    crop: { crop },
    mask: withMasks(masksOf(g.now)),
    stretch: { x, y },
  }[g.mode];
  if (g.captions) return [{ type: 'restyleTrack', trackId: g.captions, transform: { x, y, ...(g.turned ? { scale, rotation } : {}) } }];
  const clip = findClip(project, g.clipId)?.clip;
  if (!clip) return [];
  if (g.mode === 'crop' && g.share !== null) return cropEdits(clip, project, g.tUs, crop ?? NO_CROP);
  if (g.reshaped) return reshapePath(clip, g.reshaped.index, g.reshaped.held, g.reshaped.points, g.reshaped.size) ?? [];
  if (g.point !== null) return [];
  const moved = transformEdit(clip, project, g.tUs, patch);
  if (!g.stretched || clip.content.type !== 'shape') return [moved];
  return [{ type: 'updateClip', clipId: clip.id, shapeStyle: { ...clip.content.style, ...g.stretched } }, moved];
}

/**
 * The layers of the preview under the fingers. A tap selects the topmost one, and beside every layer lets the selected
 * one go. The selected layer has its frame: one finger moves it, two fingers anywhere scale and turn it about its centre
 * and move it, snapping to the frame's edges and middle as the desktop's selection box does. A drag that starts on
 * another picture or text over the video selects and moves that one. While Crop is open a finger on an edge crops it and
 * while a shape's look is open it stretches the shape; while Mask is open the fingers move, size and turn the mask, and one
 * on a point of a drawn mask moves that point; Follow, a mask
 * while it is drawn and the brush over an object put their own in place of all this.
 * While the Captions panel is open, the caption under the playhead is held as if it were selected, and moves every caption
 * with it. One gesture is one undo step; on a clip with keyframes it changes the keyframe at the playhead.
 */
export function LayerGestures({ project, item, box }: { project: Project; item: Item | null; box: Box }) {
  const following = useFollowBox(project, item);
  const pickingScreen = usePickingScreen();
  const drawing = useMasks((s) => s.drawing !== null);
  const marking = useObject((s) => s.marking !== null);
  if (pickingScreen) return <ScreenPicker project={project} box={box} />;
  if (drawing) return <MaskPen project={project} box={box} />;
  if (marking) return <ObjectBrush project={project} box={box} />;
  if (following && item) return <FollowBox project={project} clip={item.clip} box={box} />;
  return <Layers project={project} item={item} box={box} />;
}

function Layers({ project, item, box }: { project: Project; item: Item | null; box: Box }) {
  const lock = useLock();
  // At the very end, where no clip plays, the preview keeps the last frame.
  const lastUs = projectDuration(project) - 1;
  const tUs = useEngine((s) => (s.transport.playing ? null : Math.min(s.transport.tUs, lastUs)));
  const scrubbing = useEngine((s) => s.scrubbing);
  const panel = useEditor((s) => s.panel);
  const free = panel === null;
  const translation = useCaptionUi((s) => s.translation);
  const captions = panel === 'captions' ? editedCaptions(project, translation) : null;
  const clip = item ? (item.kind !== 'audio' && transformOf(item.clip) ? item.clip : null) : tUs === null ? null : captionAt(captions, tUs);
  const shown = !!clip && tUs !== null && tUs >= clip.startUs && tUs < clip.startUs + clip.durationUs;
  const [layers, setLayers] = useLayers(shown || !scrubbing);
  const [live, setLive] = useState<(Shown & { guides: Guides; masks?: Mask[]; point?: number | null }) | null>(null);
  const { cw, ch, k, ox, oy } = placeCanvas(project, box);

  const layer = useMemo(() => (layers.find((l) => l.clipId === clip?.id) as Shown | undefined) ?? null, [layers, clip?.id]);
  const masks = shown ? shownMasks(transformAtPlayhead(clip, tUs), flipsOf(clip)) : [];
  const chosen = useChosenMask(clip?.id, masks.length);
  const mode = modeOf(clip, panel, masks.length > 0);
  const onMain = item?.kind === 'video';
  // Bars of edges out of sight wait at the rim: of the canvas for the main video, which is cut there, else of the preview.
  const pad = 3 / k;
  const rim = onMain
    ? { left: pad, top: pad, right: cw - pad, bottom: ch - pad }
    : { left: pad - ox / k, top: pad - oy / k, right: (box.width - ox) / k - pad, bottom: (box.height - oy) / k - pad };
  const pin = ([x, y]: Pt): Pt => [Math.max(rim.left, Math.min(rim.right, x)), Math.max(rim.top, Math.min(rim.bottom, y))];
  const drawn = shown ? (live ?? layer) : null;
  const edged = mode === 'crop' ? [] : (live?.masks ?? masks);
  const path = mode === 'mask' && drawn && !lock && edged[chosen]?.kind === 'path' ? edged[chosen] : null;
  // A point out of sight waits at the preview's side.
  const inside = (v: number, size: number) => Math.max(RIM, Math.min(size - RIM, v));
  const inBox = ([x, y]: Pt): Pt => [inside(ox + x * k, box.width), inside(oy + y * k, box.height)];
  const points = path && drawn ? maskOutline(drawn.frame, path).lines[0].map(inBox) : [];
  const reach = path && drawn ? Math.min(...maskHalf(drawn.frame, path)) * k : 0;
  const at = { k, ox, oy, cw, ch };
  const state = { project, layers, shown, layer, clip, lock, ...at, playing: tUs === null, free, mode, chosen, pin, inBox, points, reach };
  const now = useRef(state);
  now.current = state;
  const press = useRef<Press | null>(null);
  const gesture = useRef<Gesture | null>(null);
  /** The gesture whose edit is on its way; the next one on the same layer goes on from where it left it. */
  const saving = useRef<Gesture | null>(null);

  const area = useRef<ComponentRef<typeof View>>(null);
  /** How far down the preview the bars of the left and right edge are, while they can be dragged. */
  const barsAt =
    shown && layer && !lock && (mode === 'crop' || mode === 'stretch') ? Math.round(oy + k * pin(centreOf(layer.corners))[1]) : null;
  useEffect(() => {
    if (Platform.OS !== 'android' || barsAt === null) return;
    area.current?.measureInWindow((_, y) => holdSides(y + barsAt - HELD_PT / 2, y + barsAt + HELD_PT / 2).catch(() => {}));
    return () => void holdSides(0, 0).catch(() => {});
  }, [barsAt, box.width, box.height]);

  const touchesOf = (e: GestureResponderEvent) => e.nativeEvent.touches.map((t): Pt => [t.pageX, t.pageY]);
  const canvasPoint = (e: GestureResponderEvent): Pt => {
    const { k, ox, oy } = now.current;
    return [(e.nativeEvent.locationX - ox) / k, (e.nativeEvent.locationY - oy) / k];
  };

  /** The edge of the selected layer a finger at `p` takes, while edges can be dragged; the middle of a small one is left to move it. */
  const edgeAt = (p: Pt): Grip | null => {
    const { mode, shown, layer, k, pin } = now.current;
    if (!shown || !layer || (mode !== 'crop' && mode !== 'stretch')) return null;
    const { corners } = layer;
    const reach = EDGE_PT / k;
    const within = nearQuad(p, corners, 0)
      ? Math.min(reach, Math.min(dist(corners[0], corners[1]), dist(corners[0], corners[3])) / 4)
      : reach;
    let best: Grip | null = null;
    let least = within;
    for (const { edge, from, to } of EDGE_CORNERS) {
      const [a, b] = [corners[from], corners[to]];
      const mid = middle(a, b);
      const bar = pin(mid);
      const far = Math.min(toSegment(p, a, b), dist(p, bar) <= reach ? (dist(p, bar) / reach) * within : Infinity);
      if (far <= least) [best, least] = [{ edge, off: [bar[0] - mid[0], bar[1] - mid[1]] }, far];
    }
    return best;
  };

  /** The point of the chosen drawn mask a finger at `p` takes; the middle of a small shape is left to move it. */
  const pointAt = (p: Pt): number | null => {
    const { points, reach, k, ox, oy } = now.current;
    const far = points.map((q) => dist([ox + p[0] * k, oy + p[1] * k], q));
    const nearest = far.indexOf(Math.min(...far));
    return nearest >= 0 && far[nearest] <= Math.min(POINT_PT, Math.max(POINT_PT / 2, reach)) ? nearest : null;
  };

  /** Takes hold of a layer with the fingers that are down; null when it cannot move now. */
  const hold = (clipId: string, at: Shown, touches: Pt[], mode: Mode, grip: Grip | null = null): Gesture | null => {
    const project = useEngine.getState().snapshot?.project;
    const found = project && findClip(project, clipId);
    if (now.current.lock) {
      sayWhy(now.current.lock);
      return null;
    }
    if (!found || !transformOf(found.clip)) return null;
    if (found.track.locked) {
      sayWhy(`${isCaptionTrack(found.track) ? 'The captions track' : found.track.name || 'The track'} is locked. Tap one of its clips to unlock it.`);
      return null;
    }
    const { content, keyframes } = found.clip;
    const tUs = useEngine.getState().transport.tUs;
    const before = saving.current?.clipId === clipId ? saving.current : null;
    const base = before?.now ?? transformAtPlayhead(found.clip, tUs);
    const from = before?.live ?? at;
    // "This one" was chosen for the selected caption alone.
    const one = !useCaptionUi.getState().all && useEditor.getState().selection?.clipId === clipId;
    const every = !one && isCaptionTrack(found.track) && keyframes.length === 0;
    return {
      mode,
      flips: flipsOf(found.clip),
      share: mode === 'crop' ? keptShare(project, found.clip, base) : null,
      grip,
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
      point: null,
      reshaped: null,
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
    const hit = layerAt(project, layers, at, useEngine.getState().transport.tUs, k);
    press.current = { at: touches[0], hit, holds, grip: edgeAt(at), point: pointAt(at) };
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
      // An edge or a point follows the finger that took it, so it stays where it is once another one comes.
      if (g.grip || g.point !== null) return void (g.touches = []);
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
    if (p.grip && touches.length === 1 && clip && layer) return hold(clip.id, layer, start, mode, p.grip);
    if ((p.holds || touches.length >= 2) && clip && layer) {
      const g = hold(clip.id, layer, start, mode === 'mask' ? 'mask' : 'place');
      if (g && touches.length === 1) g.point = p.point;
      return g;
    }
    const found = p.hit && findClip(project, p.hit.clipId);
    if (!p.hit || !found || !free || found.track.id === MAIN_TRACK || useEditor.getState().picked) return null;
    const g = hold(found.clip.id, p.hit as Shown, start, 'place');
    if (g) select({ trackId: found.track.id, clipId: found.clip.id });
    return g;
  };

  const drag = (g: Gesture, touches: Pt[]) => {
    const guides = g.grip
      ? dragEdge(g, g.grip, touches)
      : g.point !== null
        ? dragPoint(g, g.point, touches)
        : g.mode === 'mask'
          ? dragMask(g, touches)
          : dragLayer(g, touches);
    setLive({ ...g.live, guides, masks: shownMasks(g.now, g.flips), point: g.point });
    const cmds = editsOf(now.current.project, g);
    if (cmds.length > 0) showEdits(cmds);
  };

  const tick = (g: Gesture, snapped: boolean) => {
    if (snapped && !g.snapped) Haptics.selectionAsync().catch(() => {});
    g.snapped = snapped;
  };

  const travel = (g: Gesture, touches: Pt[]) => travelled(g.touches, touches, now.current.k);

  const dragLayer = (g: Gesture, touches: Pt[]): Guides => {
    const { k, cw, ch } = now.current;
    const { live, guides, snapped, now: place } = draggedLayer(g.base, g.from, travel(g, touches), [cw, ch], k);
    g.live = live;
    g.now = place;
    tick(g, snapped);
    return guides;
  };

  /** An edge of the crop, or of a shape, which grows from the edge across; where the finger is counts from where it took
   * hold. Dragged inwards, an edge out of sight comes to where its bar is; outwards it goes on from where it is. */
  const dragEdge = (g: Gesture, { edge, off }: Grip, touches: Pt[]): Guides => {
    const { k, cw, ch } = now.current;
    const by = travel(g, touches);
    const [x, y] = by.dx * off[0] + by.dy * off[1] > 0 ? off : [0, 0];
    const [dx, dy] = [by.dx + x, by.dy + y];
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
    const base = { ...g.base, crop: flipCrop(g.base.crop ?? NO_CROP, g.flips) };
    if (g.share !== null) {
      const { frame } = g.from;
      const [u, v] = alongQuad(frame, [frame[0][0] + dx, frame[0][1] + dy]);
      const crop = dragCrop(base.crop, CROP_GRIPS[edge], [u, v], [0, 0], g.share);
      g.now = { ...g.base, crop: flipCrop(crop, g.flips) };
      g.live = { corners: cropQuad(frame, crop), frame };
      return { x: [], y: [] };
    }
    const { crop, corners, guides } = cropDrag({ ...held, base }, [dx, dy], size, SNAP_PT / k);
    g.now = { ...g.base, crop: flipCrop(crop, g.flips) };
    g.live = { corners, frame: g.from.frame };
    tick(g, guides.x.length + guides.y.length > 0);
    return guides;
  };

  /** The mask under the fingers, wherever on the preview they are; its middle holds onto the picture's. */
  const dragMask = (g: Gesture, touches: Pt[]): Guides => {
    const { chosen } = now.current;
    const m = shownMasks(g.base, g.flips)[chosen];
    if (!m) return { x: [], y: [] };
    const { two, dx, dy, ratio, angle } = travel(g, touches);
    const { frame } = g.from;
    const [u, v] = alongQuad(frame, [frame[0][0] + dx, frame[0][1] + dy]);
    const [x, y] = [near(m.x + u, 0, MASK_SNAP), near(m.y + v, 0, MASK_SNAP)];
    const rotation = turned(m.rotation + angle, two);
    const sized = (side: number) => Math.round(Math.max(0.01, Math.min(4, side * ratio)) * 1000) / 1000;
    g.now = {
      ...g.base,
      ...maskValues(
        g.base,
        chosen,
        {
          x: Math.round(x * 1000) / 1000,
          y: Math.round(y * 1000) / 1000,
          ...(two ? { width: sized(m.width), height: sized(m.height), rotation: Math.round(rotation * 10) / 10 } : {}),
        },
        g.flips,
      ),
    };
    tick(g, (x === 0 && m.x !== 0) || (y === 0 && m.y !== 0) || (two && rotation % 90 === 0 && rotation !== m.rotation));
    return { x: [], y: [] };
  };

  /** A point of the drawn mask under the finger. One that would make the shape a line or too large leaves it as it was. */
  const dragPoint = (g: Gesture, point: number, touches: Pt[]): Guides => {
    const { chosen, inBox, k, ox, oy } = now.current;
    const held = shownMasks(g.base, g.flips)[chosen];
    const { dx, dy } = travel(g, touches);
    const { frame } = g.from;
    const from = held && maskOutline(frame, held).lines[0][point];
    if (!from) return { x: [], y: [] };
    const [x, y] = [ox + from[0] * k, oy + from[1] * k];
    const [seenX, seenY] = x < 0 || y < 0 || x > box.width || y > box.height ? inBox(from) : [x, y];
    const to: Pt = [(seenX - ox) / k + dx, (seenY - oy) / k + dy];
    const next = draggedMask(frame, held, { point }, from, to, 0, false);
    if (next !== held) {
      g.reshaped = { index: chosen, held, points: pathPoints(frame, held, point, from, to), size: sidesOf(frame) };
      g.now = { ...g.base, ...maskValues(g.base, chosen, next, g.flips) };
    }
    return { x: [], y: [] };
  };

  const end = () => {
    const p = press.current;
    const g = gesture.current;
    press.current = gesture.current = null;
    if (p) {
      if (now.current.free || useEditor.getState().picked) tapLayer(now.current.project, p.hit);
      return;
    }
    if (!g?.moved) return setLive(null);
    setLive((l) => l && { ...l, guides: { x: [], y: [] }, point: null });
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

  /** The system took the finger, as for Back or a call: the layer is as it was before. */
  const cancel = () => {
    const moved = gesture.current?.moved;
    press.current = gesture.current = null;
    if (!moved) return;
    setLive(null);
    endEdits();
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
      onPanResponderTerminate: cancel,
    }),
  ).current;

  // The main video is drawn inside the canvas, which cuts what is beyond it; other layers show their frame past it.
  const [dx, dy] = onMain ? [0, 0] : [ox, oy];
  const toScreen = ([x, y]: Pt): Pt => [dx + x * k, dy + y * k];
  const framed = drawn && outset(drawn.corners.map(toScreen), clip?.content.type === 'shape' && mode !== 'crop' ? SHAPE_GAP : 0);
  const outline = drawn && framed && (
    <>
      {mode === 'crop' && <Dashed points={drawn.frame.map(toScreen)} />}
      {edged.flatMap((m, i) => {
        const { closed, lines } = maskOutline(drawn.frame, m);
        return lines.map((line, j) => (
          <Dashed
            key={`${i}:${j}`}
            points={line.map(toScreen)}
            within={closed ? undefined : drawn.frame.map(toScreen)}
            solid={mode === 'mask' && i === chosen}
          />
        ));
      })}
      <Frame corners={framed} plain={mode !== 'place'} />
      {(mode === 'crop' || mode === 'stretch') && !lock && (
        <Bars corners={framed} pin={(p) => toScreen(pin([(p[0] - dx) / k, (p[1] - dy) / k]))} />
      )}
    </>
  );
  return (
    <View ref={area} style={[StyleSheet.absoluteFill, styles.area]} {...responder.panHandlers}>
      {onMain ? (
        <View pointerEvents="none" style={[styles.canvas, { left: ox, top: oy, width: cw * k, height: ch * k }]}>
          {outline}
        </View>
      ) : (
        outline
      )}
      {points.length > 0 && (
        <Svg pointerEvents="none" style={StyleSheet.absoluteFill}>
          <PointDots points={points} />
        </Svg>
      )}
      {typeof live?.point === 'number' && points[live.point] && (
        <Loupe
          at={points[live.point]}
          box={box}
          place={at}
          draw={(zoomed) => (
            <>
              <Polygon points={points.map((p) => zoomed(p).join(',')).join(' ')} fill="none" stroke={color.fg} strokeWidth={1.5} />
              <PointDots points={points.map(zoomed)} />
            </>
          )}
        />
      )}
      {live && <GuideLines guides={live.guides} size={[cw, ch]} k={k} ox={ox} oy={oy} />}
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

/** A dashed line around `points`: the whole of a cropped picture, or a mask's edge, of which only what is `within` shows;
 * `solid` for the mask under the fingers. */
function Dashed({ points, within, solid }: { points: Pt[]; within?: Pt[]; solid?: boolean }) {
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
        strokeOpacity={solid ? 1 : 0.8}
        strokeWidth={solid ? 1.5 : 1}
        strokeDasharray={solid ? undefined : '5 4'}
      />
    </Svg>
  );
}

const RIM = 8;
const BAR = 32;
const BAR_HEIGHT = 6;

const styles = StyleSheet.create({
  area: { overflow: 'hidden' },
  canvas: { position: 'absolute', overflow: 'hidden' },
  bar: {
    position: 'absolute',
    width: BAR,
    height: BAR_HEIGHT,
    borderRadius: BAR_HEIGHT / 2,
    backgroundColor: '#fff',
    borderWidth: 1,
    borderColor: '#00000055',
  },
});
