import * as Haptics from 'expo-haptics';
import { ChevronLeft, ChevronRight, Diamond } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { PanResponder, Pressable, StyleSheet, Text, View, type GestureResponderEvent } from 'react-native';
import { useShallow } from 'zustand/react/shallow';

import type { Ease, Keyframe, Transform } from '../../../../src/lib/types';
import { call, edit, message, useEngine } from '../../engine';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { useLock, type Item } from '../state';
import type { ItemTool } from '../tools';
import { ToolPanel } from '../ToolPanel';

type Pt = [number, number];
type Guides = { x: number[]; y: number[] };

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

export const transformOf = (clip: Clip): Transform | null => ('transform' in clip.content ? clip.content.transform : null);

/** Where the playhead is inside the clip, held to its length. */
const offsetIn = (clip: Clip, tUs: number) => Math.round(Math.max(0, Math.min(clip.durationUs, tUs - clip.startUs)));

/** Keyframes closer than half a frame to the playhead are at the playhead, as on the desktop. */
const tolerance = (project: Project) => 1e6 / project.canvas.fps / 2;

const keyframeAt = (clip: Clip, offsetUs: number, tol: number) => clip.keyframes.findIndex((k) => Math.abs(k.tUs - offsetUs) <= tol);

function eased(ease: Ease, p: number) {
  if (ease === 'smooth') return p * p * (3 - 2 * p);
  if (ease === 'easeIn') return p * p * p;
  if (ease === 'easeOut') return 1 - (1 - p) ** 3;
  return p;
}

const NO_CROP = { left: 0, top: 0, right: 0, bottom: 0 };

function lerp(a: Transform, b: Transform, f: number): Transform {
  const m = (x: number, y: number) => x + (y - x) * f;
  const t = {
    ...a,
    x: m(a.x, b.x),
    y: m(a.y, b.y),
    scale: m(a.scale, b.scale),
    rotation: m(a.rotation, b.rotation),
    opacity: m(a.opacity, b.opacity),
  };
  if (!a.crop && !b.crop) return t;
  const [ca, cb] = [a.crop ?? NO_CROP, b.crop ?? NO_CROP];
  return {
    ...t,
    crop: { left: m(ca.left, cb.left), top: m(ca.top, cb.top), right: m(ca.right, cb.right), bottom: m(ca.bottom, cb.bottom) },
  };
}

/** The transform the renderer uses `offsetUs` into the clip, as the desktop's `transformAt`. */
function transformAt(clip: Clip, offsetUs: number): Transform | null {
  const ks = clip.keyframes;
  if (ks.length === 0) return transformOf(clip);
  if (offsetUs <= ks[0].tUs) return ks[0].transform;
  const last = ks[ks.length - 1];
  if (offsetUs >= last.tUs) return last.transform;
  const i = ks.findIndex((k) => k.tUs > offsetUs);
  const [a, b] = [ks[i - 1], ks[i]];
  return lerp(a.transform, b.transform, eased(a.ease, (offsetUs - a.tUs) / (b.tUs - a.tUs)));
}

/** Replaces the keyframe at `offsetUs` or adds one that takes the curve of the one before it. */
function upsert(clip: Clip, offsetUs: number, transform: Transform, tol: number): Keyframe[] {
  const i = keyframeAt(clip, offsetUs, tol);
  if (i >= 0) return clip.keyframes.map((k, j) => (j === i ? { ...k, transform } : k));
  const before = clip.keyframes.findLast((k) => k.tUs < offsetUs) ?? clip.keyframes[0];
  return [...clip.keyframes, { tUs: offsetUs, transform, ease: before?.ease ?? 'linear' }].sort((a, b) => a.tUs - b.tUs);
}

const findClip = (project: Project, id: string) => project.tracks.flatMap((t) => t.clips).find((c) => c.id === id);

/**
 * Changes the clip's transform at `tUs` as the desktop does: a clip without keyframes changes its one transform, one
 * with keyframes gets the keyframe there. Built from the latest project, so edits sent quickly never undo each other.
 */
function setTransform(clipId: string, tUs: number, patch: Partial<Transform>, key: string) {
  const project = useEngine.getState().snapshot?.project;
  const clip = project && findClip(project, clipId);
  const current = clip && transformAt(clip, offsetIn(clip, tUs));
  if (!project || !clip || !current) return Promise.resolve(null);
  const transform = { ...current, ...patch };
  const offset = offsetIn(clip, tUs);
  return edit(
    [
      clip.keyframes.length === 0
        ? { type: 'updateClip', clipId, transform }
        : { type: 'setKeyframes', clipId, keyframes: upsert(clip, offset, transform, tolerance(project)) },
    ],
    key,
  );
}

const seek = (tUs: number) => {
  useEngine.setState((s) => ({ transport: { ...s.transport, tUs } }));
  call('seek', { tUs }).catch(() => {});
};

/** Adds a keyframe at the playhead with the picture as it is there, or removes the one there. */
function toggleKeyframe(clipId: string) {
  const project = useEngine.getState().snapshot?.project;
  const clip = project && findClip(project, clipId);
  if (!project || !clip) return;
  const tol = tolerance(project);
  const offset = offsetIn(clip, useEngine.getState().transport.tUs);
  const i = keyframeAt(clip, offset, tol);
  const add = () => [{ type: 'setKeyframes', clipId, keyframes: upsert(clip, offset, transformAt(clip, offset)!, tol) }];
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
  const tol = tolerance(project);
  const [at, prev, next, inside, scale] = useEngine(
    useShallow((s) => {
      const t = s.transport.tUs - clip.startUs;
      return [
        keyframeAt(clip, t, tol),
        clip.keyframes.findLastIndex((k) => k.tUs < t - tol),
        clip.keyframes.findIndex((k) => k.tUs > t + tol),
        t >= 0 && t <= clip.durationUs,
        Math.round((transformAt(clip, offsetIn(clip, s.transport.tUs))?.scale ?? 1) * 100) / 100,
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
const MOVED_PT = 3;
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

/** The latest place a gesture asked for, saved for the clip and time the gesture began on. */
type Pending = { clipId: string; tUs: number; key: string; transform: Transform };

type Gesture = {
  clipId: string;
  tUs: number;
  key: string;
  base: Transform;
  corners: Pt[];
  touches: Pt[];
  moved: boolean;
  now: Transform;
  live: Pt[];
  snapped: boolean;
};

let gestures = 0;

/**
 * The selected clip's frame over the preview, and its gestures: one finger inside it moves it, two fingers anywhere
 * scale and turn it about its centre and move it, snapping to the frame's edges and middle as the desktop's selection
 * box does. One gesture is one undo step; on a clip with keyframes it changes the keyframe at the playhead.
 */
export function LayerGestures({ project, item, box }: { project: Project; item: Item | null; box: { width: number; height: number } }) {
  const lock = useLock();
  const tUs = useEngine((s) => (s.transport.playing ? null : s.transport.tUs));
  const revision = useEngine((s) => s.snapshot?.revision);
  const clip = item && item.kind !== 'caption' && item.kind !== 'audio' && transformOf(item.clip) ? item.clip : null;
  const shown = !!clip && tUs !== null && tUs >= clip.startUs && tUs < clip.startUs + clip.durationUs;
  const [corners, setCorners] = useState<Pt[] | null>(null);
  const [live, setLive] = useState<{ corners: Pt[]; guides: Guides } | null>(null);
  const { width: cw, height: ch } = project.canvas;
  const k = Math.min(box.width / cw, box.height / ch);
  const [ox, oy] = [(box.width - cw * k) / 2, (box.height - ch * k) / 2];

  const clipId = clip?.id;
  useEffect(() => {
    if (!shown || !clipId) return setCorners(null);
    let stale = false;
    call<Pt[] | null>('bounds', { clipId, tUs })
      .then((c) => !stale && setCorners(c))
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [clipId, shown, tUs, revision]);

  const now = useRef({ shown, corners, clip, lock, k, ox, oy, cw, ch });
  now.current = { shown, corners, clip, lock, k, ox, oy, cw, ch };
  const gesture = useRef<Gesture | null>(null);
  const queue = useRef<{ busy: boolean; pending: Pending[]; drained: (() => void)[] }>({ busy: false, pending: [], drained: [] });

  const send = () => {
    const q = queue.current;
    if (q.busy) return;
    const next = q.pending.shift();
    if (!next) return q.drained.splice(0).forEach((f) => f());
    const { x, y, scale, rotation } = next.transform;
    q.busy = true;
    setTransform(next.clipId, next.tUs, { x, y, scale, rotation }, next.key)
      .catch(fail)
      .finally(() => {
        q.busy = false;
        send();
      });
  };
  const drained = () =>
    new Promise<void>((resolve) => (queue.current.busy || queue.current.pending.length ? queue.current.drained.push(resolve) : resolve()));

  const touchesOf = (e: GestureResponderEvent) => e.nativeEvent.touches.map((t): Pt => [t.pageX, t.pageY]);

  const begin = (e: GestureResponderEvent) => {
    const { clip, corners, lock } = now.current;
    const project = useEngine.getState().snapshot?.project;
    const latest = clip && project && findClip(project, clip.id);
    const t = useEngine.getState().transport.tUs;
    const base = latest && transformAt(latest, offsetIn(latest, t));
    if (lock) useEngine.setState({ error: lock });
    if (lock || !latest || !base || !corners) return (gesture.current = null);
    gesture.current = {
      clipId: latest.id,
      tUs: t,
      key: `preview:${latest.id}:${++gestures}`,
      base,
      corners,
      touches: touchesOf(e),
      moved: false,
      now: base,
      live: corners,
      snapped: false,
    };
  };

  const move = (e: GestureResponderEvent) => {
    const g = gesture.current;
    if (!g) return;
    const { k, cw, ch } = now.current;
    const touches = touchesOf(e);
    if (touches.length !== g.touches.length) {
      Object.assign(g, { base: g.now, corners: g.live, touches });
      return;
    }
    if (!g.moved && !touches.some((p, i) => dist(p, g.touches[i]) > MOVED_PT)) return;
    g.moved = true;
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
    const pending = queue.current.pending;
    const latest: Pending = { clipId: g.clipId, tUs: g.tUs, key: g.key, transform: g.now };
    if (pending.at(-1)?.key === g.key) pending[pending.length - 1] = latest;
    else pending.push(latest);
    send();
  };

  const end = () => {
    const g = gesture.current;
    gesture.current = null;
    if (!g?.moved) return setLive(null);
    setLive((l) => l && { ...l, guides: { x: [], y: [] } });
    drained()
      .then(() => call<Pt[] | null>('bounds', { clipId: g.clipId, tUs: g.tUs }))
      .then((c) => setCorners(c))
      .catch(() => {})
      .finally(() => setLive(null));
  };

  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: (e) => {
        const { shown, corners, k, ox, oy } = now.current;
        if (!shown || !corners) return false;
        if (e.nativeEvent.touches.length >= 2) return true;
        const p: Pt = [(e.nativeEvent.locationX - ox) / k, (e.nativeEvent.locationY - oy) / k];
        return nearQuad(p, corners, SLOP_PT / k);
      },
      onMoveShouldSetPanResponder: (e) => now.current.shown && !!now.current.corners && e.nativeEvent.touches.length >= 2,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: begin,
      onPanResponderMove: move,
      onPanResponderRelease: end,
      onPanResponderTerminate: end,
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
