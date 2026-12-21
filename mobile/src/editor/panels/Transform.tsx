import * as Haptics from 'expo-haptics';
import { ChevronLeft, ChevronRight, Diamond } from 'lucide-react-native';
import { useEffect, useMemo, useRef, useState } from 'react';
import { PanResponder, Pressable, StyleSheet, Text, View, type GestureResponderEvent } from 'react-native';
import { useShallow } from 'zustand/react/shallow';

import { onLayer, shapeHit, type Pt } from '../../../../src/lib/hit';
import { clipOffset, keyframeIndexAt, keyframeTolerance, transformAtPlayhead, upsertKeyframe } from '../../../../src/lib/keyframes';
import { findClip, transformEdit } from '../../../../src/lib/project';
import type { EditCmd, LayerBounds, Transform } from '../../../../src/lib/types';
import { call, edit, message, useEngine, seek } from '../../engine';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { captionAt, editedCaptions, useCaptionUi } from '../captions';
import { endEdits, showEdits } from '../previewEdits';
import { CAPTION_EDIT, MAIN_TRACK, TEXT_EDIT, clipKind, isCaptionTrack, openPanel, select, useEditor, useLock, type Item } from '../state';
import type { ItemTool } from '../tools';
import { ToolPanel } from '../ToolPanel';

type Guides = { x: number[]; y: number[] };

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

export const transformOf = (clip: Clip): Transform | null => ('transform' in clip.content ? clip.content.transform : null);

/** Adds a keyframe at the playhead with the picture as it is there, or removes the one there. */
function toggleKeyframe(clipId: string) {
  const project = useEngine.getState().snapshot?.project;
  const clip = project && findClip(project, clipId)?.clip;
  if (!project || !clip) return;
  const tol = keyframeTolerance(project.canvas.fps);
  const tUs = useEngine.getState().transport.tUs;
  const offset = clipOffset(clip, tUs);
  const i = keyframeIndexAt(clip, offset, tol);
  const add = () => [{ type: 'setKeyframes', clipId, keyframes: upsertKeyframe(clip, offset, transformAtPlayhead(clip, tUs), tol) }];
  const rest = clip.keyframes.filter((_, j) => j !== i);
  const remove = { type: 'setKeyframes', clipId, keyframes: rest };
  // The last keyframe's values stay as the clip's fixed transform.
  edit(i < 0 ? add() : rest.length > 0 ? [remove] : [{ type: 'updateClip', clipId, transform: clip.keyframes[i].transform }, remove]).catch(
    fail,
  );
}

function KeyframesPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { clip } = item;
  const tol = keyframeTolerance(project.canvas.fps);
  const [at, prev, next, inside, scale] = useEngine(
    useShallow((s) => {
      const t = s.transport.tUs - clip.startUs;
      return [
        keyframeIndexAt(clip, t, tol),
        clip.keyframes.findLastIndex((k) => k.tUs < t - tol),
        clip.keyframes.findIndex((k) => k.tUs > t + tol),
        t >= 0 && t <= clip.durationUs,
        Math.round(transformAtPlayhead(clip, s.transport.tUs).scale * 100) / 100,
      ] as const;
    }),
  );
  const count = clip.keyframes.length;
  const why = lock ?? (inside ? undefined : 'Move the playhead over this clip');
  return (
    <ToolPanel
      title="Keyframes"
      detail={`${count === 0 ? 'No keyframes' : `${count} ${count === 1 ? 'keyframe' : 'keyframes'}`} · ${scale}×`}>
      <View style={styles.keys}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Previous keyframe"
          accessibilityState={{ disabled: prev < 0 }}
          disabled={prev < 0}
          onPress={() => seek(clip.startUs + clip.keyframes[prev].tUs)}
          style={[styles.step, prev < 0 && styles.off]}>
          <ChevronLeft size={20} color={color.fg} />
        </Pressable>
        <Pressable
          accessibilityRole="button"
          accessibilityHint={why}
          accessibilityState={{ disabled: !!why }}
          onPress={() => (why ? useEngine.setState({ error: why }) : toggleKeyframe(clip.id))}
          style={[styles.toggle, at >= 0 && styles.toggleOn, !!why && styles.off]}>
          <Diamond size={16} color={at >= 0 ? color.accent : color.fg} fill={at >= 0 ? color.accent : 'none'} />
          <Text style={[styles.toggleLabel, at >= 0 && { color: color.accent }]}>{at >= 0 ? 'Remove keyframe' : 'Add keyframe'}</Text>
        </Pressable>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Next keyframe"
          accessibilityState={{ disabled: next < 0 }}
          disabled={next < 0}
          onPress={() => seek(clip.startUs + clip.keyframes[next].tUs)}
          style={[styles.step, next < 0 && styles.off]}>
          <ChevronRight size={20} color={color.fg} />
        </Pressable>
      </View>
    </ToolPanel>
  );
}

export const TRANSFORM_TOOLS: ItemTool[] = [
  {
    id: 'keyframes',
    label: 'Keyframes',
    Icon: Diamond,
    kinds: ['video', 'overlay', 'text'],
    when: ({ clip }) => !!transformOf(clip),
    useOn: ({ clip }) => clip.keyframes.length > 0,
    Panel: KeyframesPanel,
  },
];

const SNAP_PT = 8;
const SLOP_PT = 14;
const MOVED_PT = 4;
/** A line or an arrow thinner than this still catches a finger this wide. */
const FINGER_PT = 28;
const ROTATE_SNAP = 4;

const centreOf = (q: Pt[]): Pt => [(q[0][0] + q[2][0]) / 2, (q[0][1] + q[2][1]) / 2];
const dist = (a: Pt, b: Pt) => Math.hypot(b[0] - a[0], b[1] - a[1]);
const angleOf = (a: Pt, b: Pt) => (Math.atan2(b[1] - a[1], b[0] - a[0]) * 180) / Math.PI;

function rotateAbout(p: Pt, c: Pt, deg: number): Pt {
  const r = (deg * Math.PI) / 180;
  const [dx, dy] = [p[0] - c[0], p[1] - c[1]];
  return [c[0] + dx * Math.cos(r) - dy * Math.sin(r), c[1] + dx * Math.sin(r) + dy * Math.cos(r)];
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
  if (inside) return true;
  return q.some((a, i) => {
    const b = q[(i + 1) % 4];
    const len = dist(a, b) ** 2 || 1;
    const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1])) / len));
    return dist(p, [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]) <= slop;
  });
}

/** How far to move the box along axis `a` so its nearest edge or centre lands on an edge or the middle of the frame. */
function snapBy(q: Pt[], a: 0 | 1, size: number, tol: number) {
  const along = q.map((p) => p[a]);
  const features = [Math.min(...along), Math.max(...along), (along[0] + along[2]) / 2];
  let by = 0;
  let best = tol;
  for (const f of features)
    for (const line of [0, size / 2, size])
      if (Math.abs(line - f) < best) {
        best = Math.abs(line - f);
        by = line - f;
      }
  return by;
}

const guidesOf = (q: Pt[], a: 0 | 1, size: number) => {
  const along = q.map((p) => p[a]);
  const features = [Math.min(...along), Math.max(...along), (along[0] + along[2]) / 2];
  return [0, size / 2, size].filter((line) => features.some((f) => Math.abs(f - line) < 0.5));
};

type Gesture = {
  clipId: string;
  tUs: number;
  base: Transform;
  /** Every caption of the track moves with the one under the finger. */
  captions: string | null;
  corners: Pt[];
  touches: Pt[];
  moved: boolean;
  /** Two fingers were down, so the layer may have been scaled and turned too. */
  turned: boolean;
  now: Transform;
  live: Pt[];
  snapped: boolean;
};

/** A finger that has not moved yet: the layer it is on, and whether it holds the selected one. */
type Press = { at: Pt; hit: LayerBounds | null; holds: boolean };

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

/** The edit that puts the layer where the gesture has it; a caption may take its whole track along (`hold`). */
function placeEdit(project: Project, g: Gesture): EditCmd | null {
  const { x, y, scale, rotation } = g.now;
  const patch = g.turned ? { x, y, scale, rotation } : { x, y };
  if (g.captions) return { type: 'restyleTrack', trackId: g.captions, transform: patch };
  const clip = findClip(project, g.clipId)?.clip;
  return clip ? transformEdit(clip, project, g.tUs, patch) : null;
}

/**
 * The layers of the preview under the fingers. A tap selects the topmost one, and beside every layer lets the selected
 * one go. The selected layer has its frame: one finger moves it, two fingers anywhere scale and turn it about its centre
 * and move it, snapping to the frame's edges and middle as the desktop's selection box does. A drag that starts on
 * another picture or text over the video selects and moves that one. One gesture is one undo step; on a clip with
 * keyframes it changes the keyframe at the playhead. While the Captions panel is open, the caption under the playhead is
 * held as if it were selected, and moves every caption with it.
 */
export function LayerGestures({ project, item, box }: { project: Project; item: Item | null; box: { width: number; height: number } }) {
  const lock = useLock();
  const tUs = useEngine((s) => (s.transport.playing ? null : s.transport.tUs));
  const translation = useCaptionUi((s) => s.translation);
  const captions = useEditor((s) => s.panel === 'captions') ? editedCaptions(project, translation) : null;
  const scrubbing = useEngine((s) => s.scrubbing);
  const revision = useEngine((s) => s.snapshot?.revision);
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const free = useEditor((s) => s.panel === null);
  const clip = item ? (item.kind !== 'audio' && transformOf(item.clip) ? item.clip : null) : tUs === null ? null : captionAt(captions, tUs);
  const shown = !!clip && tUs !== null && tUs >= clip.startUs && tUs < clip.startUs + clip.durationUs;
  const [layers, setLayers] = useState<LayerBounds[]>([]);
  const [live, setLive] = useState<{ corners: Pt[]; guides: Guides } | null>(null);
  const { width: cw, height: ch } = project.canvas;
  const k = Math.min(box.width / cw, box.height / ch);
  const [ox, oy] = [(box.width - cw * k) / 2, (box.height - ch * k) / 2];

  const wanted = tUs !== null && (shown || !scrubbing);
  useEffect(() => {
    if (!wanted) return;
    let stale = false;
    call<LayerBounds[]>('layers', { tUs })
      .then((all) => !stale && setLayers(all))
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [wanted, tUs, revision, epoch]);

  const corners = useMemo(() => (layers.find((l) => l.clipId === clip?.id)?.corners as Pt[] | undefined) ?? null, [layers, clip?.id]);
  const now = useRef({ project, layers, shown, corners, clip, lock, k, ox, oy, cw, ch, playing: tUs === null, free });
  now.current = { project, layers, shown, corners, clip, lock, k, ox, oy, cw, ch, playing: tUs === null, free };
  const press = useRef<Press | null>(null);
  const gesture = useRef<Gesture | null>(null);
  /** The gesture whose edit is on its way; the next one on the same layer goes on from where it left it. */
  const saving = useRef<Gesture | null>(null);

  const touchesOf = (e: GestureResponderEvent) => e.nativeEvent.touches.map((t): Pt => [t.pageX, t.pageY]);
  const canvasPoint = (e: GestureResponderEvent): Pt => {
    const { k, ox, oy } = now.current;
    return [(e.nativeEvent.locationX - ox) / k, (e.nativeEvent.locationY - oy) / k];
  };

  /** Takes hold of a layer with the fingers that are down; null when it cannot move now. */
  const hold = (clipId: string, corners: Pt[], touches: Pt[]): Gesture | null => {
    const project = useEngine.getState().snapshot?.project;
    const found = project && findClip(project, clipId);
    if (now.current.lock) {
      useEngine.setState({ error: now.current.lock });
      return null;
    }
    if (!found || !transformOf(found.clip)) return null;
    const tUs = useEngine.getState().transport.tUs;
    const before = saving.current?.clipId === clipId ? saving.current : null;
    const base = before?.now ?? transformAtPlayhead(found.clip, tUs);
    const from = before?.live ?? corners;
    const every = useCaptionUi.getState().all && isCaptionTrack(found.track) && found.clip.keyframes.length === 0;
    const captions = every ? found.track.id : null;
    return {
      clipId,
      tUs,
      base,
      captions,
      corners: from,
      touches,
      moved: false,
      turned: touches.length >= 2,
      now: base,
      live: from,
      snapped: false,
    };
  };

  const begin = (e: GestureResponderEvent) => {
    const { project, layers, corners, clip, k } = now.current;
    const touches = touchesOf(e);
    if (touches.length >= 2) {
      press.current = null;
      gesture.current = clip && corners ? hold(clip.id, corners, touches) : null;
      return;
    }
    const at = canvasPoint(e);
    const holds = !!corners && nearQuad(at, corners, SLOP_PT / k);
    press.current = { at: touches[0], hit: layerAt(project, layers, at, useEngine.getState().transport.tUs, k), holds };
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
      Object.assign(g, { base: g.now, corners: g.live, touches, turned: g.turned || touches.length >= 2 });
      return;
    }
    if (!g.moved && !touches.some((p, i) => dist(p, g.touches[i]) > MOVED_PT)) return;
    g.moved = true;
    drag(g, touches);
  };

  /** The layer a finger that starts to move takes: the selected one it holds, else the one under it, selected with it. The
   * main video fills the frame, so it moves only once it is selected. */
  const grab = (p: Press, touches: Pt[]): Gesture | null => {
    const { project, clip, corners, free } = now.current;
    const start = touches.length === 1 ? [p.at] : touches;
    if ((p.holds || touches.length >= 2) && clip && corners) return hold(clip.id, corners, start);
    const found = p.hit && findClip(project, p.hit.clipId);
    if (!p.hit || !found || !free || found.track.id === MAIN_TRACK || useEditor.getState().picked) return null;
    const g = hold(found.clip.id, p.hit.corners as Pt[], start);
    if (g) select({ trackId: found.track.id, clipId: found.clip.id });
    return g;
  };

  const drag = (g: Gesture, touches: Pt[]) => {
    const { k, cw, ch } = now.current;
    const two = touches.length >= 2;
    const mid = (ps: Pt[]): Pt => (two ? [(ps[0][0] + ps[1][0]) / 2, (ps[0][1] + ps[1][1]) / 2] : ps[0]);
    const ratio = two ? dist(touches[0], touches[1]) / Math.max(1, dist(g.touches[0], g.touches[1])) : 1;
    const scale = Math.max(0.1, Math.min(10, g.base.scale * ratio));
    let rotation = g.base.rotation + (two ? angleOf(touches[0], touches[1]) - angleOf(g.touches[0], g.touches[1]) : 0);
    rotation = ((((rotation + 180) % 360) + 360) % 360) - 180;
    const square = Math.round(rotation / 90) * 90;
    if (two && Math.abs(rotation - square) < ROTATE_SNAP) rotation = square;
    const pivot: Pt = [cw * (0.5 + g.base.x), ch * (0.5 + g.base.y)];
    const [m, m0] = [mid(touches), mid(g.touches)];
    let [dx, dy] = [(m[0] - m0[0]) / k, (m[1] - m0[1]) / k];
    const placed = g.corners.map((p) => {
      const scaled: Pt = [pivot[0] + (p[0] - pivot[0]) * (scale / g.base.scale), pivot[1] + (p[1] - pivot[1]) * (scale / g.base.scale)];
      const turned = rotateAbout(scaled, pivot, rotation - g.base.rotation);
      return [turned[0] + dx, turned[1] + dy] as Pt;
    });
    const tol = SNAP_PT / k;
    const sx = snapBy(placed, 0, cw, tol);
    const sy = snapBy(placed, 1, ch, tol);
    [dx, dy] = [dx + sx, dy + sy];
    const shifted = placed.map(([x, y]): Pt => [x + sx, y + sy]);
    const guides = { x: guidesOf(shifted, 0, cw), y: guidesOf(shifted, 1, ch) };
    const snapped = guides.x.length + guides.y.length > 0 || (two && rotation === square && rotation !== g.base.rotation);
    if (snapped && !g.snapped) Haptics.selectionAsync().catch(() => {});
    g.snapped = snapped;
    g.now = {
      ...g.base,
      x: Math.round((g.base.x + dx / cw) * 10000) / 10000,
      y: Math.round((g.base.y + dy / ch) * 10000) / 10000,
      scale: Math.round(scale * 1000) / 1000,
      rotation: Math.round(rotation * 10) / 10,
    };
    g.live = shifted;
    setLive({ corners: shifted, guides });
    const cmd = placeEdit(now.current.project, g);
    if (cmd) showEdits([cmd]);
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
    const cmd = project && placeEdit(project, g);
    saving.current = g;
    (cmd ? edit([cmd]) : Promise.resolve())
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
        const { shown, corners, playing, free, k } = now.current;
        if (playing || !k) return false;
        if (free || useEditor.getState().picked) return true;
        return shown && !!corners && (e.nativeEvent.touches.length >= 2 || nearQuad(canvasPoint(e), corners, SLOP_PT / k));
      },
      onMoveShouldSetPanResponder: (e) => now.current.shown && !!now.current.corners && e.nativeEvent.touches.length >= 2,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: begin,
      onPanResponderMove: move,
      onPanResponderRelease: end,
      onPanResponderTerminate: () => end(null),
    }),
  ).current;

  const drawn = shown ? (live?.corners ?? corners) : null;
  const onMain = item?.kind === 'video';
  const screen = drawn?.map(([x, y]): Pt => (onMain ? [x * k, y * k] : [ox + x * k, oy + y * k]));
  return (
    <View style={[StyleSheet.absoluteFill, styles.area]} {...responder.panHandlers}>
      {screen &&
        (onMain ? (
          <View pointerEvents="none" style={[styles.canvas, { left: ox, top: oy, width: cw * k, height: ch * k }]}>
            <Frame corners={screen} />
          </View>
        ) : (
          <Frame corners={screen} />
        ))}
      {live?.guides.x.map((x) => (
        <View key={`x${x}`} pointerEvents="none" style={[styles.guide, { left: ox + x * k - 0.5, top: oy, width: 1, height: ch * k }]} />
      ))}
      {live?.guides.y.map((y) => (
        <View key={`y${y}`} pointerEvents="none" style={[styles.guide, { top: oy + y * k - 0.5, left: ox, height: 1, width: cw * k }]} />
      ))}
    </View>
  );
}

/** A white outline with a handle at each corner, turned as the clip is. */
function Frame({ corners }: { corners: Pt[] }) {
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
      {handles.map((corner, i) => (
        <View key={i} style={[styles.handle, corner]} />
      ))}
    </View>
  );
}

const styles = StyleSheet.create({
  keys: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  step: { width: 44, height: 44, borderRadius: 22, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  toggle: {
    flex: 1,
    height: 44,
    borderRadius: 22,
    backgroundColor: color.raised,
    borderWidth: 1.5,
    borderColor: 'transparent',
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    gap: 8,
  },
  toggleOn: { backgroundColor: '#2997ff26', borderColor: color.accent },
  toggleLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
  off: { opacity: 0.35 },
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
  guide: { position: 'absolute', backgroundColor: color.warn },
});
