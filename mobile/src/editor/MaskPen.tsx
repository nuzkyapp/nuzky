import * as Haptics from 'expo-haptics';
import { useEffect, useRef, useState } from 'react';
import { PanResponder, StyleSheet, View, type GestureResponderEvent } from 'react-native';
import Svg, { Circle, G, Polygon, Polyline } from 'react-native-svg';
import { create } from 'zustand';

import { flipTransform, flipsOf } from '../../../src/lib/flip';
import { alongQuad, type Pt } from '../../../src/lib/hit';
import { masksOf, transformAtPlayhead } from '../../../src/lib/keyframes';
import { LIMITS } from '../../../src/lib/limits';
import { addMask, drawnMask, redrawMask, whyNotDrawn } from '../../../src/lib/mask';
import { findClip } from '../../../src/lib/project';
import { call, fail, playhead, sessionEpoch, useEngine } from '../engine';
import { say, sayDone, sayWhy } from '../Messages';
import { color } from '../theme';
import type { Clip, Project } from '../types';
import { changeClips, undoOffer } from './clipActions';
import { placeCanvas, useLayers } from './layers';
import { Loupe } from './Loupe';
import { MOVED_PT, dist } from './placing';
import { openPanel, select, useEditor, useLock } from './state';
import { passEntry, showClips } from './steps';

/** The mask tool, while whose panel is open the fingers on the preview move, size and turn the chosen mask. */
export const MASK = 'mask';

/** How far from a point a finger still takes it: half of the smallest target a finger hits. */
export const POINT_PT = 22;
/** A tap nearer than this to a point there is puts no other one. */
const APART_PT = 8;

type Drawing = {
  epoch: string | undefined;
  clipId: string;
  /** The mask whose shape it replaces; null draws another one. */
  index: number | null;
  /** Where the points are, in shares of the clip's upright picture. */
  points: Pt[];
};

export const useMasks = create<{ chosen: { clipId: string; index: number }; drawing: Drawing | null }>(() => ({
  chosen: { clipId: '', index: 0 },
  drawing: null,
}));

/** Which of the clip's `count` masks the panel and the fingers change: the first until another one is chosen. */
export const useChosenMask = (clipId: string | undefined, count: number) =>
  useMasks(({ chosen }) => Math.min(chosen.clipId === clipId ? chosen.index : 0, count - 1));

export const chooseMask = (clipId: string, index: number) => useMasks.setState({ chosen: { clipId, index } });

/** The clip's masks as the preview shows them, on a flipped clip mirrored with its picture. */
export const masksAt = (clip: Clip, tUs: number) => masksOf(flipTransform(transformAtPlayhead(clip, tUs), flipsOf(clip)));

useEngine.subscribe(({ snapshot }) => {
  const { drawing } = useMasks.getState();
  if (!drawing || snapshot?.sessionEpoch === drawing.epoch) return;
  useMasks.setState({ drawing: null });
  if (useEditor.getState().panel === MASK) openPanel(null);
});
useEditor.subscribe(({ panel, selection }) => {
  const { drawing } = useMasks.getState();
  if (drawing && (panel !== MASK || selection?.clipId !== drawing.clipId)) leaveDrawing();
});

/** Opens the pen over the clip, at the playhead or where the clip shows first. */
export function startDrawing(clip: Clip, index: number | null) {
  const { snapshot, transport } = useEngine.getState();
  if (!snapshot) return;
  if (transport.playing) call('pause').catch(() => {});
  showClips([clip]);
  passEntry(snapshot, [clip.id]);
  useMasks.setState({ drawing: { epoch: snapshot.sessionEpoch, clipId: clip.id, index, points: [] } });
}

export const cancelDrawing = () => useMasks.setState({ drawing: null });

const redraw = (change: (points: Pt[]) => Pt[]) =>
  useMasks.setState(({ drawing }) => (drawing ? { drawing: { ...drawing, points: change(drawing.points) } } : {}));

export const undoPoint = () => redraw((points) => points.slice(0, -1));

/** Makes the mask of a finished shape, as one undo step. */
async function keep({ clipId, index, points }: Drawing) {
  const drawn = drawnMask(points);
  if (!drawn) return;
  await changeClips([clipId], ({ clip }) => {
    const masks = masksAt(clip, playhead());
    const held = index === null ? undefined : masks[index];
    chooseMask(clipId, held ? index! : masks.length);
    return held ? redrawMask(clip, index!, held, drawn) : addMask(clip, drawn);
  });
}

let keeping = false;

/** Closes the shape. Until the project has it the drawing stays, so nothing is lost when the edit is refused. */
export async function finishDrawing() {
  const { drawing } = useMasks.getState();
  if (!drawing || keeping) return;
  const why = whyNotDrawn(drawing);
  if (why) return sayWhy(`${why}.`);
  keeping = true;
  try {
    await keep(drawing);
    if (useMasks.getState().drawing === drawing) cancelDrawing();
  } catch (e) {
    fail(e);
  } finally {
    keeping = false;
  }
}

/** Opens the pen again over a shape the project refused, so it is not lost, unless the user went on to something else. */
function reopen(drawing: Drawing) {
  const project = useEngine.getState().snapshot?.project;
  const found = project && findClip(project, drawing.clipId);
  const { panel, selection } = useEditor.getState();
  if (!found || drawing.epoch !== sessionEpoch() || useMasks.getState().drawing || panel || selection) return;
  select({ trackId: found.track.id, clipId: drawing.clipId });
  openPanel(MASK);
  useMasks.setState({ drawing });
}

/** Puts the pen away without its Done or Cancel, as Back and another clip do. A shape that is ready becomes a mask, which
 * the message about it can undo. Answers whether there was a pen. */
export function leaveDrawing() {
  const { drawing } = useMasks.getState();
  if (!drawing) return false;
  cancelDrawing();
  const project = useEngine.getState().snapshot?.project;
  if (keeping || whyNotDrawn(drawing) || drawing.epoch !== sessionEpoch() || !project) return true;
  if (!findClip(project, drawing.clipId)) {
    say('The shape you were drawing was not kept: its clip is not on this timeline.');
    return true;
  }
  keep(drawing)
    .then(() => {
      const { snapshot } = useEngine.getState();
      if (!snapshot || snapshot.sessionEpoch !== drawing.epoch) return;
      sayDone('The shape you drew was kept as a mask.', snapshot, undoOffer(snapshot));
    })
    .catch((e) => {
      fail(e);
      reopen(drawing);
    });
  return true;
}

/** What to do next while a mask is drawn. */
export function useDrawingSays(clip: Clip) {
  const drawing = useMasks((s) => s.drawing);
  const playing = useEngine((s) => s.transport.playing);
  const over = useEngine(({ transport: { tUs } }) => tUs >= clip.startUs && tUs < clip.startUs + clip.durationUs);
  if (!drawing) return '';
  const count = drawing.points.length;
  if (playing) return 'Pause the video to go on drawing';
  if (!over) return 'Move the playhead back over the clip';
  if (count === 0) return 'Tap around the part you want. Hold to aim';
  if (count < 3) return 'Tap to add the next point';
  const why = whyNotDrawn(drawing);
  if (why) return why;
  if (count >= LIMITS.maxMaskPoints) return `That is all ${count} points a shape can have. Tap Done`;
  return 'Tap the first point to close the shape';
}

/** A finger that came down at `tap`: the point it holds, or null for a new one, where that was and where it is now. */
type Held = { index: number | null; tap: Pt; from: Pt; at: Pt; moved: boolean };

/**
 * Over the preview while a mask is drawn: a tap puts a point, one on the first point closes the shape, and a finger that
 * stays moves the point it put or took, seen in the loupe. The clip shows whole meanwhile.
 */
export function MaskPen({ project, box }: { project: Project; box: { width: number; height: number } }) {
  const lock = useLock();
  const drawing = useMasks((s) => s.drawing);
  const playing = useEngine((s) => s.transport.playing);
  const [layers] = useLayers(true);
  const [held, setHeld] = useState<Held | null>(null);
  const place = placeCanvas(project, box);
  const { k, ox, oy } = place;
  const clipId = drawing?.clipId;
  const frame = (layers.find((l) => l.clipId === clipId)?.frame as Pt[] | undefined) ?? null;

  useEffect(() => {
    if (!clipId) return;
    call('unkeyed', { clipId, steady: true }).catch(fail);
    return () => void call('unkeyed', { clipId: null }).catch(() => {});
  }, [clipId]);

  const points = drawing?.points ?? [];
  const ready = !!frame && !!drawing && !whyNotDrawn(drawing);
  const toScreen = ([x, y]: Pt): Pt => [ox + x * k, oy + y * k];
  const onCanvas = ([u, v]: Pt): Pt => {
    const [a, b, , d] = frame!;
    return [a[0] + u * (b[0] - a[0]) + v * (d[0] - a[0]), a[1] + u * (b[1] - a[1]) + v * (d[1] - a[1])];
  };
  const drawn = frame ? points.map((p) => toScreen(onCanvas(p))) : [];

  const state = { lock, playing, frame, drawn, ready, k, ox, oy, box, count: points.length };
  const now = useRef(state);
  now.current = state;
  const finger = useRef<Held | null>(null);
  const hold = (next: Held | null) => {
    finger.current = next;
    setHeld(next);
  };
  const at = (e: GestureResponderEvent): Pt => [e.nativeEvent.locationX, e.nativeEvent.locationY];
  const shareOf = ([x, y]: Pt): Pt => {
    const { frame, k, ox, oy } = now.current;
    return alongQuad(frame!, [(x - ox) / k, (y - oy) / k]);
  };
  const begin = (p: Pt) => {
    const { lock, playing, frame, drawn } = now.current;
    if (lock) return sayWhy(lock);
    if (playing || !frame) return;
    const far = drawn.map((q) => dist(p, q));
    const nearest = far.indexOf(Math.min(...far));
    const index = nearest >= 0 && far[nearest] <= POINT_PT ? nearest : null;
    const from = index === null ? p : drawn[index];
    hold({ index, tap: p, from, at: from, moved: false });
  };
  const lift = () => {
    const h = finger.current;
    const { frame, drawn, ready, count } = now.current;
    hold(null);
    if (!h || !frame) return;
    if (h.index !== null && h.moved) return redraw((all) => all.map((q, i) => (i === h.index ? shareOf(h.at) : q)));
    if (h.index === 0 && ready) {
      Haptics.selectionAsync().catch(() => {});
      return void finishDrawing();
    }
    const put = h.index === null ? h.at : h.tap;
    if (drawn.some((q) => dist(put, q) < APART_PT)) return;
    if (count >= LIMITS.maxMaskPoints) return sayWhy(`A shape has at most ${LIMITS.maxMaskPoints} points.`);
    Haptics.selectionAsync().catch(() => {});
    redraw((all) => [...all, shareOf(put)]);
  };
  const live = useRef({ begin, lift });
  live.current = { begin, lift };
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e) => live.current.begin(at(e)),
      onPanResponderMove: (e, g) => {
        const h = finger.current;
        if (!h) return;
        // A second finger is no point: nothing is put once one comes.
        if (e.nativeEvent.touches.length > 1) return hold(null);
        const moved = h.moved || Math.hypot(g.dx, g.dy) > MOVED_PT;
        const { box } = now.current;
        const within = (v: number, size: number) => Math.max(0, Math.min(size, v));
        if (moved) hold({ ...h, moved, at: [within(h.from[0] + g.dx, box.width), within(h.from[1] + g.dy, box.height)] });
      },
      onPanResponderRelease: () => live.current.lift(),
      onPanResponderTerminate: () => hold(null),
    }),
  ).current;

  const moving = held && (held.index === null || held.moved) ? held : null;
  const moved = drawn.map((p, i) => (i === moving?.index ? moving.at : p));
  const shown = moving?.index === null ? [...moved, moving.at] : moved;
  const shape = (along: (p: Pt) => Pt) => <DrawnShape points={shown.map(along)} ready={ready} />;
  return (
    <View
      accessible
      accessibilityLabel={`Drawing a mask, ${points.length} ${points.length === 1 ? 'point' : 'points'}`}
      accessibilityHint="Points are put by touch on the video. To place a mask without drawing, cancel and choose another shape"
      style={StyleSheet.absoluteFill}
      {...responder.panHandlers}>
      {!playing && (
        <Svg pointerEvents="none" style={StyleSheet.absoluteFill}>
          {shape((p) => p)}
        </Svg>
      )}
      {held && <Loupe at={held.at} box={box} place={place} draw={shape} />}
    </View>
  );
}

const along = (points: Pt[]) => points.map((p) => p.join(',')).join(' ');

/** The points drawn so far and the lines between them; the first one is large and blue once a tap on it closes the shape. */
function DrawnShape({ points, ready }: { points: Pt[]; ready: boolean }) {
  return (
    <G>
      {ready && <Polygon points={along(points)} fill="#fff" fillOpacity={0.12} />}
      <Polyline points={along(points)} fill="none" stroke="#000" strokeOpacity={0.55} strokeWidth={3.5} />
      <Polyline points={along(points)} fill="none" stroke="#fff" strokeWidth={1.5} />
      <PointDots points={points} />
      {ready && <Circle cx={points[0][0]} cy={points[0][1]} r={9} fill="#fff" stroke="#000" strokeOpacity={0.7} strokeWidth={1.5} />}
      {ready && <Circle cx={points[0][0]} cy={points[0][1]} r={5} fill={color.accentStrong} />}
    </G>
  );
}

/** The points of a shape, smaller than the finger that takes them. */
export const PointDots = ({ points }: { points: Pt[] }) =>
  points.map(([x, y], i) => <Circle key={i} cx={x} cy={y} r={5} fill="#fff" stroke="#000" strokeOpacity={0.6} strokeWidth={1.5} />);
