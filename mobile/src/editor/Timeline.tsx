import { EyeOff, Lock, Music2, Plus, VolumeX } from 'lucide-react-native';
import * as Haptics from 'expo-haptics';
import { useCallback, useEffect, useEffectEvent, useLayoutEffect, useMemo, useRef, useState, type ComponentRef, type ReactNode } from 'react';
import {
  Animated,
  PanResponder,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type GestureResponderEvent,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
  type ScrollViewInstance,
} from 'react-native';
import { router } from 'expo-router';
import Svg, { Line } from 'react-native-svg';
import { create } from 'zustand';

import {
  blockLead,
  blockLength,
  blockSpan,
  blockStart,
  packs,
  snap,
  trimEdge,
  trimEdit,
  trimLimits,
  trimResult,
  type Trimmed,
} from '../../../src/lib/moves';
import { MIN_ZOOM, clipEdges, contentEnd, findClip } from '../../../src/lib/project';
import { formatDuration, lastFrame, nearestFrame, tickStep } from '../../../src/lib/time';
import { showActionSheet } from '../ActionSheet';
import { call, edit, holdPlayhead, message, playhead, sessionEpoch, useEngine } from '../engine';
import { Shift } from '../intro/motion';
import { sayWhy } from '../Messages';
import { useDrawsNext } from '../intro';
import type { Clip, Project, Track } from '../types';
import { FIXED_TEXT, color, font, timecode, type } from '../theme';
import { editedCaptions, useCaptionUi } from './captions';
import { ChapterBand } from './ChapterBand';
import { CoverTile } from './CoverTile';
import { RecordingClip } from './panels/Voiceover';
import {
  AI_EDITING,
  DEFAULT_ZOOM,
  MAIN_TRACK,
  TEXT_EDIT,
  clipKind,
  displayTracks,
  isCaptionTrack,
  mainClips,
  openPanel,
  projectDuration,
  select,
  useEditor,
  useEditorWidth,
  useLock,
  type ClipKind,
} from './state';
import { endEdits, showEdits } from './previewEdits';
import { COMPACT, ClipView, HEIGHT } from './timeline/ClipView';
import { mainDrop, moveEdits, targetAt, type Move, type Row, type Rows } from './timeline/drop';
import { SNAP_PX, useMove, useTrim, type LiftHandlers } from './timeline/gestures';
import { Lane, type TrimHandlers } from './timeline/Lane';
import { drawnWidth } from './timeline/pieces';

/** The closest zoom, in points per second, as on the desktop. */
const MAX_ZOOM = 600;
/** How far the timeline scrolls before what is drawn moves along, and how much is drawn past each side of the screen. */
const VIEW_STEP = 200;
/** How near the timeline's side the finger scrolls it on while it moves or trims a clip. */
const EDGE_PX = 44;
/** How far it moves towards that side first, so a handle beside it can be pressed without the timeline running off. */
const EDGE_MOVED = 3;
/** The room beside the whole video when it is fitted to the screen. */
const FIT_ROOM = 16;
const DOUBLE_TAP_MS = 300;
/** The room kept around a selected clip's track when the lanes scroll to it. */
const REVEAL_MARGIN = 8;
/** Android drops a smooth scroll back to where the lanes still stand while an earlier one is on its way, as when a new
 * title is selected right after its track came, so there they jump. */
const GLIDES = Platform.OS === 'ios';
const TOP_PAD = 10;
/** The room over the clips of a strip. */
const STRIP_TOP = 8;
const RULER = 25;
/** The room of the chapters' band under the ruler. */
const CHAPTERS = 24;
const GHOST = 28;
const GHOST_LABEL_BOTTOM = 22;
/** The side of a track's flag. */
const FLAG = 22;
const LANE_GAP = 6;
const COMPACT_GAP = 5;
const CAPTION_GAP = 8;
/** Parts a ruler's step is divided into by dots, by the step in seconds. */
const DIVISIONS: Record<number, number> = { 0.1: 2, 0.2: 2, 1: 4, 2: 4, 15: 3, 30: 3, 60: 4, 120: 4, 1200: 4 };

export const NOTHING_YET = 'Add a video or photo first.';

type Props = {
  project: Project;
  bottomInset: number;
  /** The short timeline beside the preview with the phone held sideways: no ruler or empty lanes. */
  compact?: boolean;
  /** Only the main track, this tall, in a strip of its own over an open panel. */
  strip?: number;
  /** The assets whose files are gone; their clips say so, and tapping one calls `onMissing`. */
  missing: string[];
  onMissing: () => void;
  onSeek: (tUs: number) => void;
  onScrubbing: (scrubbing: boolean) => void;
  /** The main track alone, as tall as this, without the cover, the + and the empty lanes. */
  tall?: number;
  /** Room over the main track for the captions that wait, in place of the ones there are. */
  above?: number;
  /** Draws over the lanes what is not in the project. */
  over?: (place: Over) => ReactNode;
};

/** Where to draw over the lanes: the place of a time, the part near the screen, and the main track's lane. */
export type Over = { x: (us: number) => number; view: [number, number]; zoom: number; main: Row; above: number };

/** Where a finger left the lanes with no panel open: they go back there after a panel, which may also take the whole
 * timeline away. */
let lanesLeft: { place: string; tracks: string; y: number } | null = null;

const useLanesShown = create<{ bottom: number }>(() => ({ bottom: Infinity }));

const gapUnder = (kind: ClipKind, compact?: boolean) => (compact ? COMPACT_GAP : kind === 'caption' ? CAPTION_GAP : LANE_GAP);

const edgeOf = (side: 'left' | 'right', { startUs, durationUs }: Trimmed) => (side === 'left' ? startUs : startUs + durationUs);

/** Where each track's lane sits, and where the lanes end. */
function lanesOf(
  tracks: Track[],
  compact: boolean | undefined,
  chapters: boolean,
  tall = 0,
): { rows: Rows; bottom: number } {
  const rows: Rows = new Map();
  let top = compact ? 0 : RULER + (chapters ? CHAPTERS : 0);
  for (const track of tracks) {
    const kind = clipKind(track);
    const height = (kind === 'video' && tall) || (compact ? COMPACT : HEIGHT)[kind];
    rows.set(track.id, { top, height });
    top += height + gapUnder(kind, compact);
  }
  return { rows, bottom: top };
}

/** How long Android takes to lay the timeline out anew. */
const GROWN_MS = 120;

function offerUnlock(track: Track) {
  const name = isCaptionTrack(track) ? 'Captions' : track.name || 'This track';
  showActionSheet(
    { title: `${name} is locked, so its clips stay as they are.`, options: ['Unlock track', 'Cancel'], cancelButtonIndex: 1, userInterfaceStyle: 'dark' },
    (i) => {
      if (i !== 0) return;
      if (useEngine.getState().snapshot?.openRunLabel) return sayWhy(AI_EDITING);
      edit([{ type: 'updateTrack', trackId: track.id, locked: false }]).catch((e) => useEngine.setState({ error: message(e) }));
    },
  );
}

export function Timeline({ project, bottomInset, compact: low, strip, missing, onMissing, onSeek, onScrubbing, tall, above = 0, over }: Props) {
  const compact = low || !!strip;
  const width = useEditorWidth();
  const half = width / 2;
  const root = useRef<ComponentRef<typeof View>>(null);
  const scroll = useRef<ScrollViewInstance>(null);
  const lanes = useRef<ScrollViewInstance>(null);
  const visible = useRef(0);
  const scrolled = useRef(0);
  const [lanesY] = useState(() => new Animated.Value(0));
  const [from] = useState(() => ({ x: (playhead() / 1e6) * useEditor.getState().zoom, y: 0 }));
  const placedFor = useRef('');
  const dragging = useRef(false);
  const zoom = useEditor((s) => s.zoom);
  const selection = useEditor((s) => s.selection);
  const captionsPanel = useEditor((s) => s.panel === 'captions');
  const translation = useCaptionUi((s) => s.translation);
  const lock = useLock();
  const [pinching, setPinching] = useState(false);
  const moving = useMove((s) => !!s.move);
  const trimming = useTrim((s) => !!s.trim);
  const trimmedTo = useTrim((s) => (s.trim?.side === 'right' ? s.trim.result.startUs + s.trim.result.durationUs : 0));
  const durationUs = projectDuration(project);
  const soundUs = contentEnd(project);
  const x = (us: number) => half + (us / 1e6) * zoom;
  const contentWidth = x(Math.max(durationUs, trimmedTo)) + half;
  const tracks = useMemo(() => displayTracks(project).filter((t) => (strip ? t.id === MAIN_TRACK : !above || !isCaptionTrack(t))), [project, above, strip]);
  const chapters = !compact && !!project.chapters?.length;
  /** How far the main track stands moved down: the lane of the captions that come takes that room over without a movement. */
  const stood = useRef(0);
  if (above) stood.current = above;
  else if (!tracks.some(isCaptionTrack)) stood.current = 0;
  const moved = stood.current;
  const { rows, bottom } = useMemo(() => lanesOf(tracks, compact, chapters, strip ?? tall), [tracks, compact, chapters, strip, tall]);
  const step = useEngine((s) => Math.floor(((s.transport.tUs / 1e6) * zoom) / VIEW_STEP));
  const view = useMemo<[number, number]>(() => [(step - 1) * VIEW_STEP, (step + 2) * VIEW_STEP + width], [step, width]);
  const hasSound = project.tracks.some((t) => t.kind === 'audio' && t.clips.length > 0);
  const lanesHeight = bottom + above + (compact || tall ? 0 : (hasSound ? 1 : 2) * (GHOST + LANE_GAP));
  const empty = durationUs === 0;
  const song = useDrawsNext();
  const live = useRef({ project, rows, durationUs, soundUs, half, zoom, onSeek, onMissing, onScrubbing, missing });
  live.current = { project, rows, durationUs, soundUs, half, zoom, onSeek, onMissing, onScrubbing, missing };
  const finger = useRef({ x: NaN, dx: 0, dy: 0, left: 0, width: 0 });
  const edgeScroll = useRef<ReturnType<typeof setInterval> | null>(null);
  const laneGap = compact ? COMPACT_GAP : LANE_GAP;

  /** Calls `tick` with the next time under the playhead, within `reach`, while the finger, moved towards a side of the
   * timeline, stays near it. */
  const followEdges = (tick: (tUs: number) => void, reach: () => [number, number]) => {
    finger.current = { x: NaN, dx: 0, dy: 0, left: 0, width: 0 };
    root.current?.measureInWindow((left, _, w) => Object.assign(finger.current, { left, width: w }));
    edgeScroll.current = setInterval(() => {
      const { x: at, dx, left, width: w } = finger.current;
      const v = at - left < EDGE_PX ? at - left - EDGE_PX : at - left > w - EDGE_PX ? at - left - w + EDGE_PX : 0;
      if (dx * v <= 0 || Math.abs(dx) < EDGE_MOVED) return;
      const [from, to] = reach();
      const next = playhead() + (v / 3 / live.current.zoom) * 1e6;
      const tUs = Math.round(v > 0 ? Math.max(playhead(), Math.min(to, next)) : Math.min(playhead(), Math.max(from, next)));
      if (tUs !== playhead()) tick(tUs);
    }, 16);
  };
  const stopEdges = () => {
    if (edgeScroll.current) clearInterval(edgeScroll.current);
    edgeScroll.current = null;
  };
  /** The time the finger moved a clip or an edge by, the timeline scrolling on under it included. */
  const movedUs = (dx: number, t0: number) => (dx / live.current.zoom) * 1e6 + playhead() - t0;
  const reachUs = () => (SNAP_PX / live.current.zoom) * 1e6;
  const frameUs = () => Math.ceil(1e6 / live.current.project.canvas.fps);
  /** The edges a moved clip or a trimmed side of `track` stops at: every other clip's and the playhead, captions only for captions. */
  const edgesFor = (track: Track, moving: string[]) => {
    const edges = [0, playhead()];
    for (const t of live.current.project.tracks)
      if (isCaptionTrack(track) || !isCaptionTrack(t))
        for (const c of t.clips) if (!moving.includes(c.id)) edges.push(c.startUs, c.startUs + c.durationUs);
    return edges;
  };
  const near = (us: number, candidates: number[]) => (useEditor.getState().snapping ? snap(us, candidates, reachUs()) : null);
  const pauseFirst = () => {
    if (useEngine.getState().transport.playing) call('pause').catch(() => {});
  };
  const refused = () => {
    if (!useEngine.getState().snapshot?.openRunLabel) return false;
    sayWhy(AI_EDITING);
    return true;
  };

  const lift = (clipId: string, y: number) => {
    const { project, rows } = live.current;
    const found = findClip(project, clipId);
    const row = found && rows.get(found.track.id);
    if (!found || !row || useTrim.getState().trim || refused()) return false;
    const { clip, track } = found;
    if (track.locked) {
      offerUnlock(track);
      return false;
    }
    let picked = useEditor.getState().picked;
    if (picked && !picked.includes(clip.id)) useEditor.setState({ picked: (picked = [...picked, clip.id]) });
    const chosen = (c: Clip) => !!picked?.includes(c.id);
    const block = picked ? (track.id === MAIN_TRACK ? mainClips(project) : track.clips).filter(chosen) : [];
    const group = picked ? project.tracks.flatMap((t) => (t.id === MAIN_TRACK || t.id === track.id ? [] : t.clips.filter(chosen))) : [];
    const together = block.length + group.length > 1;
    const ids = together ? [...new Set([clip.id, ...block.map((c) => c.id), ...group.map((c) => c.id)])] : [clip.id];
    pauseFirst();
    useMove.setState({
      move: {
        clip,
        track,
        trackId: track.id,
        ids,
        group: together ? group : null,
        block: together ? block : null,
        candidates: edgesFor(track, ids),
        t0: playhead(),
        y0: row.top + y,
        dxUs: 0,
        dy: 0,
        target: undefined,
        snapUs: null,
      },
    });
    followEdges(
      (tUs) => {
        live.current.onSeek(tUs);
        dragTo(finger.current.dx, finger.current.dy);
      },
      () => [0, live.current.durationUs],
    );
    return true;
  };

  const dragTo = (dx: number, dy: number) => {
    const m = useMove.getState().move;
    if (!m) return;
    const { project, rows } = live.current;
    Object.assign(finger.current, { dx, dy });
    const target = targetAt(project, rows, laneGap, m, m.y0 + dy);
    let dxUs = movedUs(dx, m.t0);
    const packed = m.block && target === undefined && m.trackId === MAIN_TRACK;
    const [from, length] = !m.block
      ? [m.clip.startUs, m.clip.durationUs]
      : packed
        ? [blockLead(m.block, m.clip), blockLength(m.block)]
        : [m.block[0].startUs, blockSpan(m.block)];
    const [a, b] = [near(from + dxUs, m.candidates), near(from + dxUs + length, m.candidates)];
    let snapUs: number | null = null;
    if (a !== null && (b === null || Math.abs(a - from - dxUs) <= Math.abs(b - from - dxUs - length))) [dxUs, snapUs] = [a - from, a];
    else if (b !== null) [dxUs, snapUs] = [b - length - from, b];
    const floor = packed ? -from : -Math.min(from, ...(m.group ?? []).map((c) => c.startUs));
    if (dxUs < floor) [dxUs, snapUs] = [floor, null];
    if ((snapUs !== null && snapUs !== m.snapUs) || JSON.stringify(target) !== JSON.stringify(m.target))
      Haptics.selectionAsync().catch(() => {});
    useMove.setState({ move: { ...m, dxUs: Math.round(dxUs), dy, target, snapUs } });
  };

  const letGo = () => {
    stopEdges();
    const m = useMove.getState().move;
    useMove.setState({ move: null });
    return m;
  };

  const drop = () => {
    const m = letGo();
    if (!m || refused()) return;
    const cmds = moveEdits(live.current.project, m);
    const keep = () => {
      const project = useEngine.getState().snapshot?.project;
      const track = project && findClip(project, m.clip.id)?.track;
      if (track && useEditor.getState().picked === null) select({ trackId: track.id, clipId: m.clip.id });
    };
    if (!cmds) return keep();
    edit(cmds)
      .then(keep)
      .catch((e) => useEngine.setState({ error: message(e) }));
  };

  const trimFrom = (clipId: string, side: 'left' | 'right') => {
    const found = findClip(live.current.project, clipId);
    if (!found || useTrim.getState().trim || useMove.getState().move || refused()) return false;
    const { clip, track } = found;
    pauseFirst();
    onScrubbing(true);
    useTrim.setState({
      trim: {
        clip,
        track,
        side,
        limits: trimLimits(live.current.project, track, clip),
        candidates: edgesFor(track, [clipId]),
        t0: playhead(),
        snapUs: null,
        result: { startUs: clip.startUs, durationUs: clip.durationUs },
      },
    });
    followEdges(
      (tUs) => {
        useEngine.setState((s) => ({ transport: { ...s.transport, tUs } }));
        trimBy(finger.current.dx);
      },
      () => {
        const t = useTrim.getState().trim;
        if (!t) return [0, live.current.durationUs];
        const [first, last] = [-Infinity, Infinity].map((by) => edgeOf(side, trimResult(clip, t.limits, side, by, frameUs())));
        const still = t.t0 - edgeOf(side, clip) - (finger.current.dx / live.current.zoom) * 1e6;
        const end = Math.max(live.current.durationUs, t.result.startUs + t.result.durationUs);
        return [Math.max(0, first + still), Math.min(end, last + still)];
      },
    );
    return true;
  };

  const trimBy = (dx: number) => {
    const t = useTrim.getState().trim;
    if (!t) return;
    finger.current.dx = dx;
    const { clip, side, limits } = t;
    const { fps } = live.current.project.canvas;
    const edge = edgeOf(side, clip);
    let dxUs = movedUs(dx, t.t0);
    const at = near(edge + dxUs, t.candidates);
    if (at !== null) dxUs = at - edge;
    const result = trimResult(clip, limits, side, Math.round(dxUs), frameUs());
    if (result.startUs === t.result.startUs && result.durationUs === t.result.durationUs) return;
    const snapUs = at !== null && Math.abs(edgeOf(side, result) - at) <= 1 ? at : null;
    if (snapUs !== null && snapUs !== t.snapUs) Haptics.selectionAsync().catch(() => {});
    useTrim.setState({ trim: { ...t, snapUs, result } });
    showEdits([trimEdit(clip, result)], trimEdge(clip, limits, side, t.track.id === MAIN_TRACK, result, fps));
  };

  const endTrim = (keep: boolean) => {
    stopEdges();
    const t = useTrim.getState().trim;
    if (!t) return;
    const epoch = sessionEpoch();
    const settled = () => {
      useTrim.setState({ trim: null });
      const project = useEngine.getState().snapshot?.project;
      if (!project) return;
      const last = lastFrame(projectDuration(project), project.canvas.fps);
      const tUs = Math.max(0, Math.min(sessionEpoch() === epoch ? t.t0 : playhead(), last));
      useEngine.setState((s) => ({ transport: { ...s.transport, tUs } }));
      holdPlayhead();
      endEdits();
      live.current.onScrubbing(false);
    };
    const { clip, result } = t;
    if (!keep || (result.startUs === clip.startUs && result.durationUs === clip.durationUs) || refused()) return settled();
    edit([trimEdit(clip, result)])
      .catch((e) => useEngine.setState({ error: message(e) }))
      .finally(settled);
  };

  const trimStep = (clipId: string, side: 'left' | 'right', dir: 1 | -1) => {
    const found = findClip(live.current.project, clipId);
    if (!found || refused()) return;
    const { clip, track } = found;
    const frame = frameUs();
    const result = trimResult(clip, trimLimits(live.current.project, track, clip), side, dir * frame, frame);
    if (result.startUs === clip.startUs && result.durationUs === clip.durationUs) return;
    edit([trimEdit(clip, result)], `trim:${clipId}:${side}`).catch((e) => useEngine.setState({ error: message(e) }));
  };

  const tap = (clipId: string) => {
    const { project, missing, onMissing } = live.current;
    const found = findClip(project, clipId);
    if (!found) return;
    if (found.track.locked) return offerUnlock(found.track);
    const { picked } = useEditor.getState();
    if (picked) return useEditor.setState({ picked: picked.includes(clipId) ? picked.filter((id) => id !== clipId) : [...picked, clipId] });
    const { content } = found.clip;
    if (content.type === 'media' && missing.includes(content.assetId)) onMissing();
    select({ trackId: found.track.id, clipId });
    if (clipKind(found.track) === 'text') openPanel(TEXT_EDIT);
  };

  const now = useRef({ lift, dragTo, drop, letGo, trimFrom, trimBy, endTrim, trimStep, tap });
  now.current = { lift, dragTo, drop, letGo, trimFrom, trimBy, endTrim, trimStep, tap };
  const handlers = useMemo<LiftHandlers & TrimHandlers>(
    () => ({
      onTap: (id) => now.current.tap(id),
      onLift: (id, y) => now.current.lift(id, y),
      onDrag: (dx, dy, pageX) => {
        finger.current.x = pageX;
        now.current.dragTo(dx, dy);
      },
      onDrop: () => now.current.drop(),
      onCancel: () => void now.current.letGo(),
      onTrim: (id, side) => now.current.trimFrom(id, side),
      onTrimMove: (dx, pageX) => {
        finger.current.x = pageX;
        now.current.trimBy(dx);
      },
      onTrimEnd: (keep) => now.current.endTrim(keep),
      onTrimStep: (id, side, dir) => now.current.trimStep(id, side, dir),
    }),
    [],
  );

  useEffect(
    () => () => {
      now.current.letGo();
      now.current.endTrim(false);
      // The end of a scroll never comes once a panel took the lanes away while they still ran.
      if (dragging.current) live.current.onScrubbing(false);
      dragging.current = false;
    },
    [],
  );
  useEffect(() => {
    if (!lock) return;
    now.current.letGo();
    now.current.endTrim(false);
  }, [lock]);

  const follow = useCallback((tUs: number) => {
    if (!dragging.current) scroll.current?.scrollTo({ x: (tUs / 1e6) * live.current.zoom, animated: false });
  }, []);
  useEffect(
    () =>
      useEngine.subscribe((state, before) => {
        if (state.transport.tUs !== before.transport.tUs) follow(state.transport.tUs);
      }),
    [follow],
  );
  useLayoutEffect(() => follow(playhead()), [zoom, half, follow]);
  useEffect(() => {
    if (Platform.OS !== 'android') return;
    // Android stops a scroll at the end the content had before it grew for a wider timeline, and tells no one once it has.
    const grown = setTimeout(() => !useTrim.getState().trim && !useMove.getState().move && follow(playhead()), GROWN_MS);
    return () => clearTimeout(grown);
  }, [half, follow]);
  useEffect(() => {
    if (useTrim.getState().trim || useEngine.getState().transport.playing) return;
    const last = Math.max(0, lastFrame(durationUs, live.current.project.canvas.fps));
    if (playhead() > durationUs) live.current.onSeek(last);
  }, [durationUs]);

  /** The zoom at which the whole video shows around the playhead where it stands. */
  const fitting = () => {
    const { half, durationUs } = live.current;
    const longest = Math.max(playhead(), durationUs - playhead(), 1e6) / 1e6;
    return Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, (half - FIT_ROOM) / longest));
  };
  const zoomTo = (to: number) => {
    const { half, soundUs } = live.current;
    const least = Math.max(MIN_ZOOM, Math.min(DEFAULT_ZOOM, (half - FIT_ROOM) / Math.max(1, soundUs / 1e6)));
    useEditor.setState({ zoom: Math.max(least, Math.min(MAX_ZOOM, to)) });
  };
  const fit = () => zoomTo(Math.abs(fitting() / zoom - 1) < 0.02 ? DEFAULT_ZOOM : fitting());
  const zoomNow = useRef(zoomTo);
  zoomNow.current = zoomTo;
  const pinch = useRef<{ apart: number; zoom: number; frame: number; next: number } | null>(null);
  const pinchResponder = useRef(
    (() => {
      const two = (e: GestureResponderEvent) => e.nativeEvent.touches.length === 2 && !useMove.getState().move && !useTrim.getState().trim;
      const apart = ({ nativeEvent: { touches } }: GestureResponderEvent) =>
        Math.max(1, Math.hypot(touches[0].pageX - touches[1].pageX, touches[0].pageY - touches[1].pageY));
      const end = () => {
        if (pinch.current) cancelAnimationFrame(pinch.current.frame);
        pinch.current = null;
        setPinching(false);
      };
      return PanResponder.create({
        onStartShouldSetPanResponderCapture: two,
        onMoveShouldSetPanResponderCapture: two,
        onPanResponderTerminationRequest: () => false,
        onPanResponderGrant: (e) => {
          if (dragging.current) live.current.onScrubbing(false);
          dragging.current = false;
          setPinching(true);
          pinch.current = { apart: apart(e), zoom: live.current.zoom, frame: 0, next: live.current.zoom };
        },
        onPanResponderMove: (e) => {
          const p = pinch.current;
          if (!p || e.nativeEvent.touches.length !== 2) return;
          p.next = p.zoom * (apart(e) / p.apart);
          p.frame ||= requestAnimationFrame(() => {
            p.frame = 0;
            zoomNow.current(p.next);
          });
        },
        onPanResponderRelease: end,
        onPanResponderTerminate: end,
      });
    })(),
  ).current;

  const trackIds = tracks.map((t) => t.id).join();
  const layout = `${trackIds} ${bottomInset}`;
  const room = () => visible.current - (strip ? 0 : compact ? TOP_PAD : 1) - bottomInset;
  /**
   * With more tracks than fit, the timeline opens with the main track and the sound under it right above the dock. A
   * panel scrolls the main track into the room it leaves, and once it closes the lanes go back to where a finger left
   * them. A selected clip's track is scrolled into view instead, with the main track when both fit.
   */
  const place = () => {
    const main = rows.get(MAIN_TRACK);
    const { selection, panel } = useEditor.getState();
    const captions = panel === 'captions' ? editedCaptions(project, useCaptionUi.getState().translation) : null;
    const chosen = selection?.trackId ?? captions?.id;
    const row = chosen ? rows.get(chosen) : undefined;
    if (!visible.current) return;
    if (row) return reveal(row, main);
    const key = `${layout} ${visible.current}`;
    if (!main || placedFor.current === key) return;
    placedFor.current = key;
    if (panel) return reveal(main);
    const [from, to] = span(main);
    const was = lanesLeft?.place === placeName() ? lanesLeft : null;
    const stays = was && (was.tracks === trackIds || (from >= was.y && to <= was.y + room()));
    scrolled.current = stays ? was.y : opening(main);
    lanes.current?.scrollTo({ y: scrolled.current, animated: false });
  };
  /** The open project, upright or sideways, where the lanes have other heights. */
  const placeName = () => `${sessionEpoch()} ${compact} ${!!strip}`;
  /** The room a lane takes on the screen, the ruler that stays over the lanes included. */
  const span = (r: Row) => [Math.max(0, r.top - (compact ? 0 : RULER) - REVEAL_MARGIN), r.top + r.height + REVEAL_MARGIN];
  const opening = (main: Row) => {
    const [from, to] = span(main);
    if (to <= room()) return 0;
    const sound = rows.get(tracks.find((t) => t.kind === 'audio')?.id ?? '');
    const end = sound ? span(sound)[1] : to;
    return Math.max(0, (end - from <= room() ? end : to) - room());
  };
  const reveal = (row: Row, main?: Row) => {
    const [top, space] = [scrolled.current, room()];
    const [from, to] = span(row);
    if (from >= top && to <= top + space) return;
    const framedOverTools = compact && !strip && to - from > space;
    let y = framedOverTools ? row.top + TOP_PAD / 2 : from < top || to - from > space ? from : to - space;
    if (main && main !== row) {
      const [lo, hi] = [Math.min(from, span(main)[0]), Math.max(to, span(main)[1])];
      if (hi - lo <= space) y = Math.min(lo, Math.max(hi - space, top));
    }
    if (Math.max(to, main ? span(main)[1] : 0) <= space) y = 0;
    scrolled.current = Math.max(0, y);
    lanes.current?.scrollTo({ y: scrolled.current, animated: GLIDES });
  };
  const placeNow = useEffectEvent(place);
  useEffect(() => placeNow(), [selection?.trackId, selection?.clipId, layout, captionsPanel, translation]);
  const showLanes = () => {
    if (!compact && visible.current) useLanesShown.setState({ bottom: scrolled.current + room() });
  };
  const showLanesNow = useEffectEvent(showLanes);
  useEffect(() => showLanesNow(), [bottomInset]);

  /** The system moves the lanes back without a word once more of them fit, and the ruler over them has to follow. */
  const keepInside = () => {
    const most = Math.max(0, lanesHeight + (strip ? STRIP_TOP : 0) - room());
    if (scrolled.current <= most) return;
    scrolled.current = most;
    lanesY.setValue(most);
    lanes.current?.scrollTo({ y: most, animated: false });
  };

  /** The finger let the lanes go. */
  const rest = (e: NativeSyntheticEvent<NativeScrollEvent>) => {
    if (!useEditor.getState().panel) lanesLeft = { place: placeName(), tracks: trackIds, y: Math.max(0, e.nativeEvent.contentOffset.y) };
  };

  const scrub = (offset: number) => onSeek(Math.round((Math.max(0, offset) / zoom) * 1e6));
  /** The scroll came to rest: the playhead goes on to an edge near it, else to the frame it is on. */
  const settle = () => {
    if (!dragging.current) return;
    dragging.current = false;
    const { fps } = project.canvas;
    const at = near(playhead(), clipEdges(project));
    const to = at ?? Math.max(0, Math.min(nearestFrame(playhead(), fps), lastFrame(durationUs, fps)));
    if (at !== null && at !== playhead()) Haptics.selectionAsync().catch(() => {});
    if (to !== playhead()) onSeek(to);
    onScrubbing(false);
  };

  const still = !trimming && !moving && !pinching;
  const mainRow = rows.get(MAIN_TRACK);
  const lastMain = mainClips(project).reduce<Clip | null>((last, c) => (last && last.startUs > c.startUs ? last : c), null);
  const mainEnd = x(lastMain ? lastMain.startUs + lastMain.durationUs : 0);
  /** Clear of the trim handle of a selected last clip. */
  const plusLeft = mainEnd + (lastMain && lastMain.id === selection?.clipId ? 28 : 3);
  const drawn = (at: number, wide: number) => at + wide > view[0] && at < view[1];
  return (
    <View
      ref={root}
      {...pinchResponder.panHandlers}
      style={[styles.timeline, compact && styles.compact, !!strip && styles.strip]}
      onLayout={(e) => {
        visible.current = e.nativeEvent.layout.height;
        place();
        keepInside();
        showLanes();
      }}>
      <Animated.ScrollView
        ref={lanes}
        scrollEventThrottle={1}
        onScroll={Animated.event([{ nativeEvent: { contentOffset: { y: lanesY } } }], {
          useNativeDriver: true,
          listener: (e: NativeSyntheticEvent<NativeScrollEvent>) => {
            scrolled.current = e.nativeEvent.contentOffset.y;
            showLanes();
          },
        })}
        onScrollEndDrag={rest}
        onMomentumScrollEnd={rest}
        scrollEnabled={still}
        alwaysBounceVertical={false}
        showsVerticalScrollIndicator={false}
        contentContainerStyle={[styles.lanes, { paddingBottom: bottomInset }]}>
        <ScrollView
          ref={scroll}
          horizontal
          contentOffset={from}
          scrollEnabled={still}
          showsHorizontalScrollIndicator={false}
          scrollEventThrottle={16}
          contentContainerStyle={[{ width: contentWidth }, compact && styles.compactLanes, !!strip && styles.stripLanes]}
          onScrollBeginDrag={() => {
            dragging.current = true;
            onScrubbing(true);
          }}
          onScroll={(e) => dragging.current && scrub(e.nativeEvent.contentOffset.x)}
          onScrollEndDrag={(e) => {
            if (e.nativeEvent.velocity?.x === 0) settle();
          }}
          onMomentumScrollEnd={settle}>
          <Pressable
            accessible={false}
            onPress={() => useEditor.getState().picked === null && select(null)}
            style={[styles.content, { minHeight: lanesHeight }]}>
            {chapters && (
              <View style={styles.chapters}>
                <ChapterBand x={x} durationUs={durationUs} />
              </View>
            )}
            {tracks.map((track) => (
              <Shift
                key={track.id}
                by={track.id === MAIN_TRACK ? moved : 0}
                style={[styles.lane, rows.get(track.id), track.id === MAIN_TRACK && !above && moved > 0 && { marginTop: -moved }]}>
                <Lane
                  track={track}
                  project={project}
                  zoom={zoom}
                  origin={half}
                  view={view}
                  compact={compact}
                  strip={strip}
                  tall={tall}
                  missing={missing}
                  selectedClip={selection?.trackId === track.id ? selection.clipId : null}
                  handlers={handlers}
                  trimming={handlers}
                />
              </Shift>
            ))}
            {soundUs > durationUs && durationUs > 0 && x(durationUs) < view[1] && (
              <View
                pointerEvents="none"
                style={[
                  styles.pastEnd,
                  { left: x(durationUs), width: Math.max(0, view[1] - x(durationUs)), top: compact ? 0 : RULER - 6 },
                ]}>
                <Svg width={2} height="100%">
                  <Line x1={1} y1={0} x2={1} y2="100%" stroke={color.muted} strokeWidth={1} strokeDasharray="4 3" />
                </Svg>
              </View>
            )}
            {mainRow && over?.({ x, view, zoom, main: mainRow, above })}
            {mainRow && !tall && !strip && drawn(half - COVER, COVER) && (
              <CoverTile
                project={project}
                size={compact ? COMPACT.video : COVER_SIDE}
                why={empty ? NOTHING_YET : null}
                style={[styles.cover, { left: half - COVER, top: mainRow.top + (compact ? 0 : 2) }]}
              />
            )}
            {!compact && !tall && mainRow && !moving && !trimming && drawn(mainEnd, 40) && (
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Add media at the end"
                hitSlop={4}
                onPress={() => router.push({ pathname: '/add-media', params: { at: 'end' } })}
                style={[styles.addMedia, { left: plusLeft, top: mainRow.top + 10 }]}>
                <Plus size={20} color="#000" />
              </Pressable>
            )}
            {!compact && !tall && !hasSound && (
              <Ghost
                top={bottom}
                left={half}
                right={x(durationUs)}
                view={view}
                label={song && !empty ? 'Add a song. It gets quieter when you talk.' : 'Add sound'}
                song={song && !empty}
                onPress={() => router.push('/sounds')}
              />
            )}
            {!compact && !tall && (
              <Ghost
                top={bottom + (hasSound ? 0 : GHOST + LANE_GAP)}
                left={half}
                right={x(durationUs)}
                view={view}
                label="Add text"
                onPress={() => {
                  select(null);
                  openPanel('text');
                }}
              />
            )}
            {!compact && (
              <Animated.View pointerEvents="box-none" style={[styles.rulerPlace, { transform: [{ translateY: lanesY }] }]}>
                <Ruler zoom={zoom} origin={half} view={view} height={chapters ? RULER / 2 : RULER} onZoom={zoomTo} onFit={fit} />
              </Animated.View>
            )}
            <MoveLayer project={project} x={x} zoom={zoom} rows={rows} view={view} laneGap={laneGap} compact={compact} />
            <TrimLayer x={x} rows={rows} contentWidth={contentWidth} />
          </Pressable>
        </ScrollView>
        {tracks.map((track) => {
          const row = rows.get(track.id);
          return row && (track.hidden || track.muted || track.locked) && <TrackFlag key={track.id} track={track} row={row} compact={compact} over={strip ? STRIP_TOP : compact ? TOP_PAD : 0} />;
        })}
      </Animated.ScrollView>
      <View pointerEvents="none" style={[styles.playhead, compact && styles.playheadCompact, !!strip && styles.playheadStrip, { left: half - 1, bottom: bottomInset }]} />
      {!compact && <View pointerEvents="none" style={[styles.playheadGrip, { left: half - 6 }]} />}
      <RecordingClip playhead={half} bottom={bottomInset} pxPerSecond={zoom} strip={!!strip} />
    </View>
  );
}

/** Time labels with dots between them, as near each other as the zoom leaves room for; a double tap fits the whole video. */
function Ruler({
  zoom,
  origin,
  view,
  height,
  onZoom,
  onFit,
}: {
  zoom: number;
  origin: number;
  view: [number, number];
  /** How much of it takes a finger: the chapters under it reach into its lower half. */
  height: number;
  onZoom: (zoom: number) => void;
  onFit: () => void;
}) {
  const tapped = useRef(0);
  const step = tickStep(zoom);
  const parts = DIVISIONS[step] ?? 5;
  const gap = (step / parts) * zoom;
  const first = Math.max(0, Math.floor((view[0] - origin) / gap));
  const last = Math.ceil((view[1] - origin) / gap);
  const marks = [];
  for (let i = first; i <= last; i++) {
    const at = origin + i * gap;
    marks.push(
      i % parts === 0 ? (
        <Text key={i} maxFontSizeMultiplier={1} style={[type.ruler, styles.tick, { left: at - TICK_LABEL / 2 }]}>
          {timecode(Math.round((i / parts) * step * 1e6), step < 1)}
        </Text>
      ) : (
        <View key={i} style={[styles.dot, { left: at - 1 }]} />
      ),
    );
  }
  return (
    <Pressable
      accessibilityRole="adjustable"
      accessibilityLabel="Timeline zoom"
      accessibilityValue={{ text: `${zoom < 1 ? zoom.toFixed(1) : Math.round(zoom)} points per second` }}
      accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }, { name: 'activate', label: 'Fit the whole video' }]}
      onAccessibilityAction={({ nativeEvent: { actionName } }) =>
        actionName === 'activate' ? onFit() : onZoom(actionName === 'increment' ? zoom * 1.3 : zoom / 1.3)
      }
      onPress={() => {
        const at = Date.now();
        const twice = at - tapped.current < DOUBLE_TAP_MS;
        tapped.current = twice ? 0 : at;
        if (twice) onFit();
        else if (useEditor.getState().picked === null) select(null);
      }}
      style={[styles.ruler, { left: view[0], width: view[1] - view[0], height }]}>
      <View pointerEvents="none" style={{ left: -view[0] }}>
        {marks}
      </View>
    </Pressable>
  );
}

/** Says at the lane's visible left edge that its track is hidden, muted or locked; pressing it shows, plays or unlocks the track again. It
 * hides while the dock or a panel covers part of it. */
function TrackFlag({ track, row, compact, over }: { track: Track; row: Row; compact?: boolean; /** The room over the lanes. */ over: number }) {
  const lock = useLock();
  const top = over + row.top + (row.height - FLAG) / 2;
  const clear = useLanesShown((s) => compact || top + FLAG <= s.bottom);
  const flags = [
    track.hidden && { Icon: EyeOff, label: `Show ${track.name}`, change: { hidden: false } },
    track.muted && { Icon: VolumeX, label: `Unmute ${track.name}`, change: { muted: false } },
    track.locked && { Icon: Lock, label: `Unlock ${track.name}`, change: { locked: false } },
  ].filter((flag) => !!flag);
  if (!clear) return null;
  return (
    <View pointerEvents="box-none" style={[styles.flags, { top }]}>
      {flags.map(({ Icon, label, change }) => (
        <Pressable
          key={label}
          accessibilityRole="button"
          accessibilityLabel={label}
          accessibilityHint={lock ?? undefined}
          accessibilityState={{ disabled: !!lock }}
          hitSlop={{ top: 6, bottom: 6, left: 6, right: 6 }}
          onPress={() =>
            lock
              ? sayWhy(lock)
              : edit([{ type: 'updateTrack', trackId: track.id, ...change }]).catch((e) => useEngine.setState({ error: message(e) }))
          }
          style={[styles.flag, lock && styles.dimmed]}>
          <Icon size={13} color={color.fg} />
        </Pressable>
      ))}
    </View>
  );
}

/**
 * The lifted clips following the finger over the lanes, the line they snap to, and an `accent` mark where they go in:
 * a cut on the main track, or a bar where a new track opens.
 */
function MoveLayer({
  project,
  x,
  zoom,
  rows,
  view,
  laneGap,
  compact,
}: {
  project: Project;
  x: (us: number) => number;
  zoom: number;
  rows: Rows;
  view: [number, number];
  laneGap: number;
  compact?: boolean;
}) {
  const m = useMove((s) => s.move);
  if (!m) return null;
  const main = mainDrop(project, m);
  const mainRow = rows.get(MAIN_TRACK);
  const cutUs = main && (main.others[main.at]?.startUs ?? Math.max(0, ...main.others.map((c) => c.startUs + c.durationUs)));
  const packed = packs(m);
  const shiftUs = packed && main ? main.slotUs - m.block[0].startUs : m.dxUs;
  const own = packed
    ? m.block.map((clip, i) => ({ clip, startUs: blockStart(m) + blockLength(m.block.slice(0, i)) }))
    : (m.block ?? [m.clip]).map((clip) => ({ clip, startUs: Math.max(0, clip.startUs + m.dxUs) }));
  const ghosts = [
    ...own.map((ghost) => ({ ...ghost, track: m.track, dy: packed ? 0 : m.dy })),
    ...(m.group ?? []).flatMap((clip) => {
      const track = findClip(project, clip.id)?.track;
      return track ? [{ clip, startUs: clip.startUs + shiftUs, track, dy: 0 }] : [];
    }),
  ];
  const lead = m.block?.[0] ?? m.clip;
  const spanUs = m.block ? blockSpan(m.block) : m.clip.durationUs;
  return (
    <View pointerEvents="none" style={StyleSheet.absoluteFill}>
      {m.snapUs !== null && <View style={[styles.snapLine, { left: x(m.snapUs) }]} />}
      {main && mainRow && cutUs !== null && (
        <View style={[styles.slot, { left: x(cutUs) - 2, top: mainRow.top, height: mainRow.height }]} />
      )}
      {barTop(m, rows, project, laneGap).map((top) => (
        <View
          key={top}
          style={[styles.newTrack, { left: x(Math.max(0, lead.startUs + m.dxUs)), width: drawnWidth((spanUs / 1e6) * zoom), top }]}
        />
      ))}
      {ghosts.map(({ clip, startUs, track, dy }) => {
        const row = rows.get(track.id);
        const left = x(startUs);
        const width = drawnWidth((clip.durationUs / 1e6) * zoom);
        const [from, to] = [Math.min(width, Math.max(0, view[0] - left)), Math.min(width, view[1] - left)];
        if (!row || to <= from) return null;
        return (
          <View key={clip.id} style={[styles.floating, { top: row.top + dy, height: row.height }]}>
            <ClipView
              clip={clip}
              kind={clipKind(track)}
              project={project}
              left={left}
              width={width}
              from={from}
              to={to}
              zoom={zoom}
              compact={compact}
              selected
            />
          </View>
        );
      })}
    </View>
  );
}

/** Where the bar of a new track shows: the line between two lanes, above every picture and text, or below the sound. */
function barTop({ target, track }: Move, rows: Rows, project: Project, gap: number): number[] {
  if (target && typeof target === 'object') {
    const upper = rows.get(target.below);
    return upper ? [upper.top + upper.height + 1] : [];
  }
  if (target !== null) return [];
  const own = displayTracks(project).filter((t) => (t.kind === 'audio') === (track.kind === 'audio'));
  const edge = rows.get((track.kind === 'audio' ? own.at(-1) : own[0])?.id ?? '');
  if (!edge) return [];
  return [track.kind === 'audio' ? edge.top + edge.height : edge.top - gap + 1];
}

/** The line a trimmed side snaps to and how long the trim leaves the clip, over the side under the finger. */
function TrimLayer({ x, rows, contentWidth }: { x: (us: number) => number; rows: Rows; contentWidth: number }) {
  const trim = useTrim((s) => s.trim);
  const row = trim && rows.get(trim.track.id);
  if (!trim || !row) return null;
  const { side, result, snapUs } = trim;
  const at = side === 'left' ? { left: x(result.startUs) } : { right: contentWidth - x(result.startUs + result.durationUs) };
  return (
    <View pointerEvents="none" style={StyleSheet.absoluteFill}>
      {snapUs !== null && <View style={[styles.snapLine, { left: x(snapUs) }]} />}
      <View style={[styles.length, at, { top: Math.max(1, row.top - 23) }]}>
        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.lengthLabel}>
          {formatDuration(result.durationUs)}
        </Text>
      </View>
    </View>
  );
}

function Ghost({
  top,
  left,
  right,
  view: [start, end],
  label,
  song,
  onPress,
}: {
  top: number;
  left: number;
  right: number;
  view: [number, number];
  label: string;
  /** It is the next move, so it stands out in the colour of sound. */
  song?: boolean;
  onPress: () => void;
}) {
  const zoom = useEditor((s) => s.zoom);
  const from = Math.max(left - 1, start);
  const to = Math.min(Math.max(right, left + 160), end);
  const scrolled = useEngine((s) => Math.round((s.transport.tUs / 1e6) * zoom));
  const clear = useLanesShown((s) => top + GHOST_LABEL_BOTTOM <= s.bottom);
  if (to <= from) return null;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      hitSlop={{ top: 3, bottom: 3 }}
      onPress={onPress}
      style={[styles.ghost, song && styles.ghostSong, { top, left: from, width: to - from }]}>
      <View style={[styles.ghostLabel, { left: Math.max(8, scrolled + 8 - from) }, !clear && styles.hidden]}>
        {song ? <Music2 size={14} color={SONG_ICON} /> : <Plus size={12} color={color.muted} />}
        <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.ghostText, song && styles.ghostSongText]}>
          {label}
        </Text>
      </View>
    </Pressable>
  );
}

const SONG_ICON = '#a9e3c2';
const TICK_LABEL = 60;
const COVER_SIDE = 52;
/** The Cover tile and the room between it and the first clip. */
const COVER = COVER_SIDE + 24;

const styles = StyleSheet.create({
  timeline: { flex: 1, backgroundColor: color.well, borderTopWidth: 1, borderTopColor: color.hairline },
  compact: { flex: 0, height: 128, borderTopWidth: 0 },
  /** Inside what scrolls, so the frame of a selected clip shows over it. */
  compactLanes: { paddingTop: TOP_PAD },
  strip: { flex: 1, height: undefined },
  stripLanes: { paddingTop: STRIP_TOP },
  lanes: { flexGrow: 1 },
  content: { flex: 1 },
  rulerPlace: { position: 'absolute', top: 0, left: 0, right: 0, height: RULER, backgroundColor: color.well },
  ruler: { position: 'absolute', top: 0 },
  chapters: { position: 'absolute', top: RULER, left: 0, right: 0 },
  tick: { position: 'absolute', top: 5, width: TICK_LABEL, textAlign: 'center' },
  dot: { position: 'absolute', top: 10, width: 2, height: 2, borderRadius: 1, backgroundColor: color.subtle },
  lane: { position: 'absolute', left: 0, right: 0 },
  floating: { position: 'absolute', left: 0, right: 0 },
  snapLine: { position: 'absolute', top: 0, bottom: 0, width: 1, backgroundColor: color.warn, boxShadow: '0px 0px 0px 1px #0000008c' },
  slot: { position: 'absolute', width: 4, borderRadius: 2, backgroundColor: color.accent },
  newTrack: { position: 'absolute', height: 3, borderRadius: 1.5, backgroundColor: color.accent },
  pastEnd: { position: 'absolute', bottom: 0, backgroundColor: '#0000004d' },
  length: {
    position: 'absolute',
    height: 20,
    borderRadius: 6,
    paddingHorizontal: 6,
    justifyContent: 'center',
    backgroundColor: '#000000cc',
  },
  lengthLabel: { ...StyleSheet.flatten(type.measure), color: color.fg },
  flags: { position: 'absolute', left: 6, flexDirection: 'row', gap: 4 },
  flag: {
    width: FLAG,
    height: FLAG,
    borderRadius: 11,
    backgroundColor: color.raised,
    borderWidth: 1,
    borderColor: color.rim,
    alignItems: 'center',
    justifyContent: 'center',
  },
  addMedia: {
    position: 'absolute',
    width: 36,
    height: 36,
    borderRadius: 8,
    backgroundColor: color.fg,
    alignItems: 'center',
    justifyContent: 'center',
  },
  cover: { position: 'absolute' },
  dimmed: { opacity: 0.4 },
  ghost: {
    position: 'absolute',
    height: GHOST,
    borderRadius: 6,
    borderWidth: 1,
    borderStyle: 'dashed',
    borderColor: '#ffffff2a',
  },
  ghostLabel: { position: 'absolute', top: 0, bottom: 0, flexDirection: 'row', alignItems: 'center', gap: 4 },
  ghostText: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  ghostSong: { borderColor: '#4cc38ab0', backgroundColor: '#12302a80' },
  ghostSongText: { color: color.soundFg, fontSize: 12 },
  hidden: { opacity: 0 },
  playhead: { position: 'absolute', top: 19, width: 2, backgroundColor: color.playhead, boxShadow: '0px 0px 3px #00000099' },
  playheadCompact: { top: 4 },
  playheadStrip: { top: 0 },
  playheadGrip: { position: 'absolute', top: 15, width: 12, height: 8, borderRadius: 3, backgroundColor: color.playhead },
});
