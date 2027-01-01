import { Image } from 'expo-image';
import { useEffect, useRef, useState } from 'react';
import { PanResponder, PixelRatio, StyleSheet, View, type GestureResponderEvent } from 'react-native';
import Svg, { Polyline } from 'react-native-svg';
import { create } from 'zustand';

import { brushPoints, markedCutout, whyNotDone, withStroke } from '../../../src/lib/cutout';
import { flipsOf, recordedFrame } from '../../../src/lib/flip';
import { alongQuad, sidesOf, type Pt } from '../../../src/lib/hit';
import { centreOf } from '../../../src/lib/layerBox';
import { findClip } from '../../../src/lib/project';
import type { CutoutMark, ObjectLook } from '../../../src/lib/types';
import { Preview, call, fail, message, result, seek, sessionEpoch, useEngine } from '../engine';
import { sayDone, sayWhy } from '../Messages';
import { color } from '../theme';
import type { Clip, Project } from '../types';
import { changeClips, undoOffer } from './clipActions';
import { placeCanvas, useLayers } from './layers';
import { angleOf, dist, middle } from './placing';
import { useEditor, useLock } from './state';
import { passEntry, showClips } from './steps';

/** The tool from which an object is cut out, while whose panel is open it can be marked in the preview. */
export const BACKGROUND = 'background';

/** What the brush selects in a frame: the clip's whole picture, darkened outside it. */
type Selected = { picture: string; sure: boolean };

type Marking = {
  epoch: string | undefined;
  clipId: string;
  /** The brush takes parts away instead of adding them. */
  taking: boolean;
  /** The moment of the timeline whose frame shows; null before the first one is read. */
  atUs: number | null;
  /** The mark of that frame, null while it is read. */
  mark: CutoutMark | null;
  selected: Selected | null;
  /** The marks before each stroke made since the brush came to this frame, for Undo. */
  before: CutoutMark[];
  /** The brush was in this frame before, and the clip does not have that mark yet. */
  kept: boolean;
  /** Marks changed since the brush was opened, by their time in the file. */
  changed: Record<number, CutoutMark>;
  busy: boolean;
  problem: string | null;
};

/** A stroke over the clip's picture, and how wide and high the brush is there, in shares of it. */
type Stroke = { line: Pt[]; brush: Pt };

/** `size` is the brush's width on the screen, which stays for the next object. */
export const useObject = create<{ marking: Marking | null; size: number }>(() => ({ marking: null, size: 28 }));

const change = (part: Partial<Marking>) => useObject.setState(({ marking }) => (marking ? { marking: { ...marking, ...part } } : {}));

/** Counts the looks asked for, so only the last one's answer counts. */
let asked = 0;
/** The look at a stroke that runs; the next one stops it, as they wait for one another in the model. Reading a frame is not
 * stopped, as the model it loads would go with it. */
let looking: string | null = null;
/** A stroke made before the frame was read. */
let early: Stroke | null = null;

function stopLook() {
  asked++;
  early = null;
  if (looking) call('cancel', { id: looking }).catch(() => {});
  looking = null;
}

useEngine.subscribe(({ snapshot }) => {
  const { marking } = useObject.getState();
  if (marking && snapshot?.sessionEpoch !== marking.epoch) stopMarking();
});
useEditor.subscribe(({ panel, selection }) => {
  const { marking } = useObject.getState();
  if (marking && (panel !== BACKGROUND || selection?.clipId !== marking.clipId)) leaveMarking();
});

/** Opens the brush over the clip, at `atUs`, the playhead or where the clip shows first. */
export function startMarking(clip: Clip, atUs?: number) {
  const { snapshot, transport } = useEngine.getState();
  if (!snapshot) return;
  if (transport.playing) call('pause').catch(() => {});
  if (atUs !== undefined) seek(atUs);
  showClips([clip]);
  passEntry(snapshot, [clip.id]);
  const nothing = { atUs: null, mark: null, selected: null, before: [], kept: false, changed: {}, busy: true, problem: null };
  useObject.setState({ marking: { epoch: snapshot.sessionEpoch, clipId: clip.id, taking: false, ...nothing } });
}

export function stopMarking() {
  stopLook();
  useObject.setState({ marking: null });
  call('stopLookingAtObjects').catch(() => {});
}

/** Shows what is selected in the frame at `atUs` already: its mark, or what following the object gave it. */
function readFrame(atUs: number) {
  stopLook();
  change({ atUs, mark: null, selected: null, before: [], kept: false, busy: true, problem: null });
  return look(atUs, null);
}

type Seen = { look: ObjectLook; /** Null when nothing is selected. */ picture: string | null };

async function look(atUs: number, mark: CutoutMark | null) {
  const waiting = early;
  stopLook();
  early = waiting;
  const mine = asked;
  const { marking } = useObject.getState();
  if (!marking) return;
  const { clipId, epoch } = marking;
  const current = () => mine === asked && epoch === sessionEpoch() && useObject.getState().marking?.clipId === clipId;
  const ask = (mark: CutoutMark | null) =>
    result<Seen>('lookAtObject', { clipId, tUs: Math.round(atUs), mark, epoch }, (id) => {
      if (!mark) return;
      if (current()) looking = id;
      else call('cancel', { id }).catch(() => {});
    });
  try {
    let found = await ask(mark);
    if (!current()) return;
    const kept = mark ? undefined : useObject.getState().marking?.changed[found.look.mark.atUs];
    if (kept) found = await ask(kept);
    if (!current()) return;
    looking = null;
    const { look, picture } = found;
    change({ ...(kept && { kept: true }), mark: look.mark, selected: picture ? { picture, sure: look.sure } : null, busy: false });
    const stroke = early;
    early = null;
    if (stroke) paint(stroke);
  } catch (e) {
    if (!current()) return;
    looking = early = null;
    change({ busy: false, problem: message(e) });
  }
}

/** Adds what the brush went over to the selection or takes it away; answers whether the stroke counts. */
function paint(stroke: Stroke): boolean {
  const { marking } = useObject.getState();
  if (!marking) return false;
  if (!marking.mark) {
    if (marking.busy) early = stroke;
    return marking.busy;
  }
  const { mark, taking, before } = marking;
  const points = brushPoints(stroke.line, stroke.brush);
  const problem =
    points.length === 0 ? 'Paint inside the clip' : taking && mark.add.length === 0 ? 'Nothing is selected yet. Add the object first' : null;
  if (problem) {
    change({ problem });
    return false;
  }
  apply(withStroke(mark, points, taking, Math.max(NEAR, Math.min(...stroke.brush) / 2)), [...before, mark]);
  return true;
}

/** The least distance at which a stroke takes points of the other kind back, as a share of the picture. */
const NEAR = 0.03;

function apply(mark: CutoutMark, before: CutoutMark[]) {
  const { marking } = useObject.getState();
  if (!marking || marking.atUs === null) return;
  const changed = { ...marking.changed, [mark.atUs]: mark };
  // Back at how the clip has the frame.
  if (before.length === 0 && !marking.kept) delete changed[mark.atUs];
  change({ mark, before, changed, busy: true, problem: null });
  void look(marking.atUs, mark);
}

export function undoStroke() {
  const { marking } = useObject.getState();
  const last = marking?.before.at(-1);
  if (marking && last) apply(last, marking.before.slice(0, -1));
}

export const setTaking = (taking: boolean) => change({ taking });

const clipNow = (clipId: string) => {
  const project = useEngine.getState().snapshot?.project;
  return project && findClip(project, clipId)?.clip;
};

export const fileOf = (project: Project | undefined, { content }: Clip) =>
  content.type === 'media' ? project?.assets.find((a) => a.id === content.assetId)?.path : undefined;

/** Goes on following the object of the clip after Stop or a failure. */
export function followAgain(clip: Clip) {
  const path = fileOf(useEngine.getState().snapshot?.project, clip);
  if (path) call('followObjectAgain', { path }).catch(fail);
}

/** Cuts the object out as it is marked, as one undo step, and has it followed through the clip. */
async function keep({ clipId, changed }: Marking) {
  // Following takes the model the brush had instead of loading it again.
  await call('stopLookingAtObjects');
  await changeClips([clipId], ({ clip }) => ({ type: 'updateClip', clipId, cutout: markedCutout(clip, changed) }));
  const clip = clipNow(clipId);
  if (clip) followAgain(clip);
}

let keeping = false;

/** Until the project has the marks the brush stays, so nothing is lost when the edit is refused. */
export async function finishMarking() {
  const { marking } = useObject.getState();
  if (!marking || keeping) return;
  const why = whyNotDone(marking, clipNow(marking.clipId));
  if (why) return sayWhy(`${why}.`);
  keeping = true;
  try {
    await keep(marking);
    if (useObject.getState().marking?.clipId === marking.clipId) stopMarking();
  } catch (e) {
    fail(e);
  } finally {
    keeping = false;
  }
}

/** Puts the brush away without its Done or Cancel, as Back and another clip do. An object that is marked is cut out, which
 * the message about it can undo. */
export function leaveMarking() {
  const { marking } = useObject.getState();
  if (!marking) return;
  stopMarking();
  const clip = clipNow(marking.clipId);
  if (keeping || marking.epoch !== sessionEpoch() || !clip || whyNotDone(marking, clip)) return;
  keep(marking)
    .then(() => {
      const { snapshot } = useEngine.getState();
      if (!snapshot || snapshot.sessionEpoch !== marking.epoch) return;
      sayDone('The object you marked was cut out.', snapshot, undoOffer(snapshot));
    })
    .catch(fail);
}

const isOver = (clip: Clip, tUs: number) => tUs >= clip.startUs && tUs < clip.startUs + clip.durationUs;

/** What to do next while an object is marked. */
export function useMarkingSays(clip: Clip) {
  const marking = useObject((s) => s.marking);
  const playing = useEngine((s) => s.transport.playing);
  const over = useEngine((s) => isOver(clip, s.transport.tUs));
  if (!marking) return '';
  const { busy, mark, selected, problem } = marking;
  if (playing) return 'Pause the video to go on marking';
  if (!over) return 'Move the playhead back over the clip';
  if (problem) return problem;
  if (busy) return mark ? 'Finding the outline…' : 'Reading the frame…';
  if (selected) return selected.sure ? 'Add what is missing, erase what is extra' : 'Not sure here. Add or erase a part';
  if (mark?.add.length) return 'Nothing was found there. Paint over more of the object';
  if (mark?.remove?.length) return "The object isn't in this frame";
  return 'Paint over the object. Two fingers zoom in';
}

/** How far a pinch zooms into the picture. */
const CLOSEST = 6;
/** Where the finger has to be for another point of a stroke, in points. */
const STEP_PT = 2;
/** The playhead rests this long before its frame is read. */
const REST_MS = 150;
/** How far a screen reader moves the brush, as a share of the picture. */
const MOVE = 0.1;

/** The preview zoomed in: how many times, and where the picture's corner is. */
type View_ = { scale: number; ox: number; oy: number };
type Pinch = { from: [Pt, Pt]; view: View_ };

/** Fingers on the picture: a stroke, a pinch, or what is left of one, which paints nothing. */
type Fingers = { stroke: Pt[] } | { pinch: Pinch } | 'over';

/**
 * Over the preview while an object is marked: what is selected stays bright and the rest darkens. One finger paints, which
 * adds to the selection or takes from it, and two zoom in and move the picture, on the screen only. The clip shows as
 * recorded meanwhile.
 */
export function ObjectBrush({ project, box }: { project: Project; box: { width: number; height: number } }) {
  const lock = useLock();
  const marking = useObject((s) => s.marking);
  const size = useObject((s) => s.size);
  const playing = useEngine((s) => s.transport.playing);
  const scrubbing = useEngine((s) => s.scrubbing);
  const tUs = useEngine((s) => s.transport.tUs);
  const [layers] = useLayers(true);
  const [zoomed, setZoomed] = useState<View_ | null>(null);
  const [line, setLine] = useState<Pt[] | null>(null);
  const [reader, setReader] = useState<Pt>([0.5, 0.5]);
  const whole = placeCanvas(project, box);
  const view = zoomed ?? { scale: 1, ox: whole.ox, oy: whole.oy };
  const k = whole.k * view.scale;
  const clipId = marking?.clipId;
  const clip = clipId ? findClip(project, clipId)?.clip : undefined;
  const corners = (layers.find((l) => l.clipId === clipId)?.frame as Pt[] | undefined) ?? null;
  const over = !!clip && isOver(clip, tUs);
  const resting = !playing && !scrubbing && over;
  const there = marking?.atUs === tUs;

  useEffect(() => {
    if (!clipId) return;
    call('unkeyed', { clipId }).catch(fail);
    return () => void call('unkeyed', { clipId: null }).catch(() => {});
  }, [clipId]);
  useEffect(() => {
    if (!resting || there || !clipId) return;
    const read = setTimeout(() => void readFrame(tUs), REST_MS);
    return () => clearTimeout(read);
  }, [resting, there, tUs, clipId]);
  // The stroke stays until the selection it makes shows.
  useEffect(() => {
    if (!marking?.busy) setLine(null);
  }, [marking?.busy]);
  // Zoomed in, the picture is drawn with as many more pixels, up to those of the project.
  useEffect(() => {
    const pixels = PixelRatio.get();
    const draw = (scale: number) =>
      void call('view', { width: Math.round(box.width * pixels * scale), height: Math.round(box.height * pixels * scale) }).catch(() => {});
    if (view.scale === 1) return;
    const settle = setTimeout(() => draw(view.scale), REST_MS);
    return () => {
      clearTimeout(settle);
      draw(1);
    };
  }, [view.scale, box.width, box.height]);

  /** The picture `scale` times as large with its corner near `ox`, `oy`: it fills the preview where it is large enough and
   * else stays in the middle. */
  const placed = (scale: number, ox: number, oy: number): View_ => {
    const held = (at: number, size: number, room: number) =>
      size >= room ? Math.min(0, Math.max(room - size, at)) : (room - size) / 2;
    const { cw, ch, k } = whole;
    return { scale, ox: held(ox, cw * k * scale, box.width), oy: held(oy, ch * k * scale, box.height) };
  };
  const stroke = (points: Pt[]): Stroke | null => {
    if (!corners || !clip) return null;
    const frame = recordedFrame(corners, flipsOf(clip));
    const [w, h] = sidesOf(frame);
    return {
      line: points.map(([x, y]) => alongQuad(frame, [(x - view.ox) / k, (y - view.oy) / k])),
      brush: [size / (w * k), size / (h * k)],
    };
  };

  const fingers = useRef<Fingers>('over');
  const touchesOf = (e: GestureResponderEvent): Pt[] => {
    const { touches, pageX, pageY, locationX, locationY } = e.nativeEvent;
    const [left, top] = [pageX - locationX, pageY - locationY];
    return touches.map((t) => [t.pageX - left, t.pageY - top]);
  };
  const begin = (touches: Pt[]) => {
    if (touches.length >= 2) {
      fingers.current = { pinch: { from: [touches[0], touches[1]], view } };
      return setLine(null);
    }
    fingers.current = 'over';
    if (lock) return sayWhy(lock);
    if (!resting || !corners) return;
    fingers.current = { stroke: touches };
    setLine(touches);
  };
  const move = (touches: Pt[]) => {
    const held = fingers.current;
    if (touches.length >= 2 && (held === 'over' || !('pinch' in held))) return begin(touches);
    if (held === 'over') return;
    if ('pinch' in held) {
      if (touches.length < 2) return void (fingers.current = 'over');
      const { from, view } = held.pinch;
      const scale = Math.max(1, Math.min(CLOSEST, (view.scale * dist(touches[0], touches[1])) / Math.max(1, dist(...from))));
      const [m0, m, grown] = [middle(...from), middle(touches[0], touches[1]), scale / view.scale];
      const next = placed(scale, m[0] - (m0[0] - view.ox) * grown, m[1] - (m0[1] - view.oy) * grown);
      return setZoomed(scale === 1 ? null : next);
    }
    const last = held.stroke[held.stroke.length - 1];
    if (touches.length !== 1 || dist(last, touches[0]) < STEP_PT) return;
    held.stroke = [...held.stroke, touches[0]];
    setLine(held.stroke);
  };
  const lift = () => {
    const held = fingers.current;
    fingers.current = 'over';
    if (held === 'over' || !('stroke' in held)) return;
    const made = stroke(held.stroke);
    if (!made || !paint(made)) setLine(null);
  };
  const live = useRef({ begin, move, lift });
  live.current = { begin, move, lift };
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e) => live.current.begin(touchesOf(e)),
      onPanResponderMove: (e) => live.current.move(touchesOf(e)),
      onPanResponderRelease: () => live.current.lift(),
      onPanResponderTerminate: () => {
        fingers.current = 'over';
        setLine(null);
      },
    }),
  ).current;

  const within = (v: number) => Math.min(1, Math.max(0, v));
  const step = (dx: number, dy: number) => () => setReader(([x, y]) => [within(x + dx * MOVE), within(y + dy * MOVE)]);
  const actions: Record<string, { label: string; run: () => void }> = {
    activate: {
      label: marking?.taking ? 'Erase here' : 'Add what is here',
      run: () => (lock ? sayWhy(lock) : paint({ line: [reader], brush: [0, 0] })),
    },
    left: { label: 'Move left', run: step(-1, 0) },
    right: { label: 'Move right', run: step(1, 0) },
    up: { label: 'Move up', run: step(0, -1) },
    down: { label: 'Move down', run: step(0, 1) },
  };
  const at = ([x, y]: Pt): Pt => [view.ox + x * k, view.oy + y * k];
  const selected = resting && there ? marking?.selected : null;
  const [x, y] = line?.[line.length - 1] ?? [0, 0];
  return (
    <View
      accessible
      accessibilityRole="button"
      accessibilityLabel="Brush over the object"
      accessibilityValue={{ text: `${Math.round(reader[0] * 100)} % across and ${Math.round(reader[1] * 100)} % down` }}
      accessibilityActions={Object.entries(actions).map(([name, { label }]) => ({ name, label }))}
      onAccessibilityAction={(e) => actions[e.nativeEvent.actionName]?.run()}
      style={styles.area}
      {...responder.panHandlers}>
      {zoomed && (
        <View pointerEvents="none" style={styles.ground}>
          <Preview style={{ position: 'absolute', left: view.ox, top: view.oy, width: whole.cw * k, height: whole.ch * k }} />
        </View>
      )}
      {selected && corners && clip && <Selection picture={selected.picture} corners={corners.map(at)} clip={clip} />}
      {line && (
        <Svg pointerEvents="none" style={StyleSheet.absoluteFill}>
          <Polyline
            points={(line.length > 1 ? line : [line[0], [line[0][0] + 0.1, line[0][1]]]).map((p) => p.join(',')).join(' ')}
            fill="none"
            stroke={marking?.taking ? color.danger : '#fff'}
            strokeOpacity={0.55}
            strokeWidth={size}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </Svg>
      )}
      {line && (
        <View
          pointerEvents="none"
          style={[styles.brush, { left: x - size / 2, top: y - size / 2, width: size, height: size, borderRadius: size / 2 }]}
        />
      )}
    </View>
  );
}

/** The picture that darkens all but the object, over the clip as it lies in the preview. */
function Selection({ picture, corners, clip }: { picture: string; corners: Pt[]; clip: Clip }) {
  const [cx, cy] = centreOf(corners);
  const [width, height] = sidesOf(corners);
  const [across, down] = flipsOf(clip);
  const turn = [{ rotate: `${angleOf(corners[0], corners[1])}deg` }, { scaleX: across ? -1 : 1 }, { scaleY: down ? -1 : 1 }];
  return (
    <View pointerEvents="none" style={{ position: 'absolute', left: cx - width / 2, top: cy - height / 2, width, height, transform: turn }}>
      <Image source={{ uri: picture }} contentFit="fill" style={styles.fill} />
    </View>
  );
}

const styles = StyleSheet.create({
  area: { ...StyleSheet.absoluteFill, overflow: 'hidden' },
  ground: { ...StyleSheet.absoluteFill, backgroundColor: color.bg },
  fill: { flex: 1 },
  brush: { position: 'absolute', borderWidth: 1.5, borderColor: '#fff' },
});
