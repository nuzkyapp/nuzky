import { FileX, Film, Image as ImageIcon, Music2, Plus } from 'lucide-react-native';
import * as Haptics from 'expo-haptics';
import { useEffect, useEffectEvent, useRef, useState, type ComponentRef, type ReactNode } from 'react';
import {
  Image,
  PanResponder,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type LayoutRectangle,
  type PanResponderGestureState,
  type ScrollViewInstance,
} from 'react-native';
import { router } from 'expo-router';
import { create } from 'zustand';

import { call, edit, message, useEngine } from '../engine';
import type { Clip, EditCmd, Project, Track } from '../types';
import { TRANSITIONS } from './panels/Transition';
import { RecordingClip } from './panels/Voiceover';
import { Waveform } from './panels/Waveform';
import { FIXED_TEXT, color, font, timecode, type } from '../theme';
import { ChapterBand } from './ChapterBand';
import {
  AI_EDITING,
  MAIN_TRACK,
  TEXT_EDIT,
  clipKind,
  displayTracks,
  isCaptionTrack,
  mainClips,
  openPanel,
  projectDuration,
  select,
  selectCut,
  useEditor,
  useEditorWidth,
  useLock,
  type ClipKind,
} from './state';

export const PX_PER_SECOND = 64;
/** How long a finger rests on a clip before it lifts to move, as iOS lifts a row to reorder it. */
const LIFT_MS = 350;
/** How near a moved clip's edge comes to another edge or the playhead before it snaps there. */
const SNAP_PX = 10;
/** How near the line between two tracks the finger puts a clip on a new track there. */
const GAP_PX = 7;
/** How near the timeline's side the finger scrolls it on while it moves a clip. */
const EDGE_PX = 44;
/** How wide a finger's target a short clip gets, reaching into the empty room beside it. */
const MIN_HIT = 44;
/** The room kept around a selected clip's track when the lanes scroll to it. */
const REVEAL_MARGIN = 8;
const TOP_PAD = 10;
const RULER = 25;
const MISSING_FILL = '#3a1513';
const HANDLE = 10;
const GHOST = 28;
const GHOST_LABEL_BOTTOM = 22;
const HEIGHT: Record<ClipKind, number> = { caption: 22, text: 24, overlay: 30, video: 56, audio: 30 };
const COMPACT: Record<ClipKind, number> = { caption: 20, text: 20, overlay: 24, video: 44, audio: 20 };
const FILL: Record<ClipKind, string> = {
  caption: color.captions,
  text: color.text,
  overlay: '#43468e',
  video: color.video,
  audio: color.sound,
};

type Props = {
  project: Project;
  thumbs: string[];
  bottomInset: number;
  /** The short timeline beside the preview with the phone held sideways: no ruler, cover or empty lanes. */
  compact?: boolean;
  /** The assets whose files are gone; their clips say so, and tapping one calls `onMissing`. */
  missing: string[];
  onMissing: () => void;
  onSeek: (tUs: number) => void;
  onScrubbing: (scrubbing: boolean) => void;
};

/**
 * Where a moved clip goes: `undefined` its own track, `null` a new track, a track's id that track, `below` a new track
 * right below that one, as the desktop's drag.
 */
type Target = string | null | { below: string } | undefined;

/** A clip lifted by a long press and moved with the finger, with the clips that move along. */
type Move = {
  clip: Clip;
  track: Track;
  /** Every clip that moves, the lifted one first. */
  ids: string[];
  /** Picked clips off the main track that move by the same time; they stay on their tracks. */
  group: Clip[];
  /** Picked main-track clips in their order, the lifted one among them, which go in together where the first lands. */
  block: Clip[] | null;
  candidates: number[];
  /** The playhead when the clip lifted; the timeline scrolling on under the finger adds the time it scrolled. */
  t0: number;
  /** Where the finger touched, in the lanes' content. */
  y0: number;
  dxUs: number;
  dy: number;
  target: Target;
  snapUs: number | null;
};

const useMove = create<{ move: Move | null }>(() => ({ move: null }));

const useLanesShown = create<{ bottom: number }>(() => ({ bottom: Infinity }));

export function Timeline({ project, thumbs, bottomInset, compact, missing, onMissing, onSeek, onScrubbing }: Props) {
  const width = useEditorWidth();
  const half = width / 2;
  const root = useRef<ComponentRef<typeof View>>(null);
  const scroll = useRef<ScrollViewInstance>(null);
  const lanes = useRef<ScrollViewInstance>(null);
  const visible = useRef(0);
  const scrolled = useRef(0);
  const centeredFor = useRef('');
  const dragging = useRef(false);
  const rows = useRef(new Map<string, LayoutRectangle>());
  const selection = useEditor((s) => s.selection);
  const captionsPanel = useEditor((s) => s.panel === 'captions');
  const [trimming, setTrimming] = useState(false);
  const moving = useMove((s) => !!s.move);
  const durationUs = projectDuration(project);
  const x = (us: number) => half + (us / 1e6) * PX_PER_SECOND;
  const tracks = displayTracks(project);
  const halves = Array.from({ length: Math.floor(durationUs / 5e5) + 1 }, (_, i) => i / 2);
  const hasSound = project.tracks.some((t) => t.kind === 'audio' && t.clips.length > 0);
  const live = useRef({ project, tracks, durationUs, onSeek });
  live.current = { project, tracks, durationUs, onSeek };
  const finger = useRef({ x: 0, dx: 0, dy: 0, left: 0, width: 0 });
  const edgeScroll = useRef<ReturnType<typeof setInterval> | null>(null);
  const laneGap = compact ? 5 : 6;

  const lift = (clip: Clip, track: Track, y: number) => {
    if (useEngine.getState().snapshot?.openRunLabel) {
      useEngine.setState({ error: AI_EDITING });
      return false;
    }
    const row = rows.current.get(track.id);
    if (!row) return false;
    let picked = useEditor.getState().picked;
    if (picked && !picked.includes(clip.id)) useEditor.setState({ picked: (picked = [...picked, clip.id]) });
    const grouped = !!picked && picked.length > 1;
    const group = grouped
      ? project.tracks.flatMap((t) => (t.id === MAIN_TRACK ? [] : t.clips.filter((c) => c.id !== clip.id && picked!.includes(c.id))))
      : [];
    const block = grouped && track.id === MAIN_TRACK ? mainClips(project).filter((c) => picked!.includes(c.id)) : null;
    const ids = [...new Set([clip.id, ...(block ?? []).map((c) => c.id), ...group.map((c) => c.id)])];
    const { tUs, playing } = useEngine.getState().transport;
    if (playing) call('pause');
    const candidates = [0, tUs];
    for (const t of project.tracks)
      if (isCaptionTrack(track) || !isCaptionTrack(t))
        for (const c of t.clips) if (!ids.includes(c.id)) candidates.push(c.startUs, c.startUs + c.durationUs);
    finger.current = { x: NaN, dx: 0, dy: 0, left: 0, width: 0 };
    root.current?.measureInWindow((left, _, w) => Object.assign(finger.current, { left, width: w }));
    Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Medium);
    useMove.setState({
      move: { clip, track, ids, group, block, candidates, t0: tUs, y0: row.y + y, dxUs: 0, dy: 0, target: undefined, snapUs: null },
    });
    edgeScroll.current = setInterval(() => {
      const { x: at, left, width: w } = finger.current;
      const v = at - left < EDGE_PX ? at - left - EDGE_PX : at - left > w - EDGE_PX ? at - left - w + EDGE_PX : 0;
      const now = useEngine.getState().transport.tUs;
      const next = Math.round(Math.max(0, Math.min(live.current.durationUs, now + (v / 3 / PX_PER_SECOND) * 1e6)));
      if (next === now) return;
      live.current.onSeek(next);
      step(finger.current.dx, finger.current.dy);
    }, 16);
    return true;
  };

  const step = (dx: number, dy: number) => {
    const m = useMove.getState().move;
    if (!m) return;
    Object.assign(finger.current, { dx, dy });
    let dxUs = (dx / PX_PER_SECOND) * 1e6 + useEngine.getState().transport.tUs - m.t0;
    const [from, length] = m.block ? [blockLead(m.block, m.clip), blockLength(m.block)] : [m.clip.startUs, m.clip.durationUs];
    const threshold = (SNAP_PX / PX_PER_SECOND) * 1e6;
    const a = snap(from + dxUs, m.candidates, threshold);
    const b = snap(from + dxUs + length, m.candidates, threshold);
    let snapUs: number | null = null;
    if (a !== null && (b === null || Math.abs(a - from - dxUs) <= Math.abs(b - from - dxUs - length))) [dxUs, snapUs] = [a - from, a];
    else if (b !== null) [dxUs, snapUs] = [b - length - from, b];
    const floor = m.block ? -blockLead(m.block, m.clip) : -Math.min(m.clip.startUs, ...m.group.map((c) => c.startUs));
    if (dxUs < floor) [dxUs, snapUs] = [floor, null];
    const target = m.block || m.group.length ? undefined : targetAt(m, m.y0 + dy);
    if ((snapUs !== null && snapUs !== m.snapUs) || JSON.stringify(target) !== JSON.stringify(m.target)) Haptics.selectionAsync();
    useMove.setState({ move: { ...m, dxUs: Math.round(dxUs), dy, target, snapUs } });
  };

  /** The track under the finger at `y` that the clip can go on, the line between two of them, or above or below them all. */
  const targetAt = (m: Move, y: number): Target => {
    const fits = (t: Track) => t.kind === m.track.kind && isCaptionTrack(t) === isCaptionTrack(m.track);
    const placed = live.current.tracks.flatMap((t) => {
      const row = rows.current.get(t.id);
      return row ? [{ track: t, top: row.y, bottom: row.y + row.height }] : [];
    });
    const alone = m.track.clips.length === 1;
    if (m.track.kind !== 'audio')
      for (let i = 0; i + 1 < placed.length; i++) {
        const [upper, lower] = [placed[i], placed[i + 1]];
        if (!fits(upper.track) || !fits(lower.track) || Math.abs(y - upper.bottom + laneGap / 2) > GAP_PX) continue;
        if (!(alone && (upper.track.id === m.track.id || lower.track.id === m.track.id))) return { below: upper.track.id };
      }
    const hit = placed.find((p) => y >= p.top && y < p.bottom);
    if (hit && fits(hit.track)) return hit.track.id === m.track.id ? undefined : hit.track.id;
    const own = placed.filter((p) => fits(p.track));
    if (m.track.kind !== 'audio' && own.length && y < own[0].top) return null;
    if (m.track.kind === 'audio' && own.length && y >= own[own.length - 1].bottom) return null;
    return undefined;
  };

  const stop = () => {
    if (edgeScroll.current) clearInterval(edgeScroll.current);
    edgeScroll.current = null;
    const m = useMove.getState().move;
    useMove.setState({ move: null });
    return m;
  };

  const drop = () => {
    const m = stop();
    if (!m) return;
    const { project } = live.current;
    const cmds = moveCmds(project, m);
    const keep = () => {
      if (useEditor.getState().picked !== null) return;
      const track = useEngine.getState().snapshot?.project.tracks.find((t) => t.clips.some((c) => c.id === m.clip.id));
      if (track) select({ trackId: track.id, clipId: m.clip.id });
    };
    if (!cmds) return keep();
    edit(cmds)
      .then(keep)
      .catch((e) => useEngine.setState({ error: message(e) }));
  };

  useEffect(() => () => void stop(), []);

  useEffect(() => {
    const follow = (tUs: number) => {
      if (!dragging.current) scroll.current?.scrollTo({ x: (tUs / 1e6) * PX_PER_SECOND, animated: false });
    };
    follow(useEngine.getState().transport.tUs);
    return useEngine.subscribe((state, before) => {
      if (state.transport.tUs !== before.transport.tUs) follow(state.transport.tUs);
    });
  }, []);

  const layout = `${tracks.map((t) => t.id).join()} ${bottomInset}`;
  const room = () => visible.current - (compact ? TOP_PAD : 1) - bottomInset;
  /**
   * With more tracks than fit, the timeline opens with the main track in the middle of what shows above the dock; a
   * selected clip's track is scrolled into that room instead, with the main track when both fit.
   */
  const place = () => {
    const main = rows.current.get(MAIN_TRACK);
    const { selection, panel } = useEditor.getState();
    const captions = panel === 'captions' ? live.current.tracks.find((t) => isCaptionTrack(t) && t.clips.length > 0) : undefined;
    const chosen = selection?.trackId ?? captions?.id;
    const row = chosen ? rows.current.get(chosen) : undefined;
    if (!visible.current) return;
    if (row) return reveal(row, main);
    const key = `${layout} ${visible.current}`;
    if (!main || centeredFor.current === key) return;
    centeredFor.current = key;
    const fits = main.y + main.height - laneGap + REVEAL_MARGIN <= room();
    lanes.current?.scrollTo({ y: fits ? 0 : Math.max(0, main.y + main.height / 2 - room() / 2), animated: false });
  };
  const reveal = (row: LayoutRectangle, main?: LayoutRectangle) => {
    const [top, space] = [scrolled.current, room()];
    const span = (r: LayoutRectangle) => [r.y - REVEAL_MARGIN, r.y + r.height - laneGap + REVEAL_MARGIN];
    const [from, to] = span(row);
    if (to - from > space || (from >= top && to <= top + space)) return;
    let y = from < top ? from : to - space;
    if (main && main !== row) {
      const [lo, hi] = [Math.min(from, span(main)[0]), Math.max(to, span(main)[1])];
      if (hi - lo <= space) y = Math.min(lo, Math.max(hi - space, top));
    }
    if (Math.max(to, main ? span(main)[1] : 0) <= space) y = 0;
    scrolled.current = Math.max(0, y);
    lanes.current?.scrollTo({ y: scrolled.current, animated: true });
  };
  const placeNow = useEffectEvent(place);
  useEffect(() => placeNow(), [selection?.trackId, selection?.clipId, bottomInset, captionsPanel]);
  const showLanes = () => {
    if (!compact && visible.current) useLanesShown.setState({ bottom: scrolled.current + room() });
  };
  const showLanesNow = useEffectEvent(showLanes);
  useEffect(() => showLanesNow(), [bottomInset]);

  const scrub = (offset: number) => onSeek(Math.round((Math.max(0, offset) / PX_PER_SECOND) * 1e6));

  return (
    <View
      ref={root}
      style={[styles.timeline, compact && styles.compact]}
      onLayout={(e) => {
        visible.current = e.nativeEvent.layout.height;
        place();
        showLanes();
      }}>
      <ScrollView
        ref={lanes}
        scrollEventThrottle={32}
        onScroll={(e) => {
          scrolled.current = e.nativeEvent.contentOffset.y;
          showLanes();
        }}
        scrollEnabled={!trimming && !moving}
        alwaysBounceVertical={false}
        showsVerticalScrollIndicator={false}
        contentContainerStyle={[styles.lanes, { paddingBottom: bottomInset }]}>
        <ScrollView
          ref={scroll}
          horizontal
          scrollEnabled={!trimming && !moving}
          showsHorizontalScrollIndicator={false}
          scrollEventThrottle={16}
          contentContainerStyle={{ width: x(durationUs) + half }}
          onScrollBeginDrag={() => {
            dragging.current = true;
            onScrubbing(true);
          }}
          onScroll={(e) => dragging.current && scrub(e.nativeEvent.contentOffset.x)}
          onScrollEndDrag={(e) => {
            if (e.nativeEvent.velocity?.x === 0) {
              dragging.current = false;
              onScrubbing(false);
            }
          }}
          onMomentumScrollEnd={() => {
            dragging.current = false;
            onScrubbing(false);
          }}>
          <Pressable accessible={false} onPress={() => select(null)} style={styles.content}>
            {!compact && (
              <View style={styles.ruler}>
                {halves.map((s) =>
                  s % 2 === 0 ? (
                    <Text key={s} maxFontSizeMultiplier={1} style={[type.ruler, styles.tick, { left: x(s * 1e6) - TICK_LABEL / 2 }]}>
                      {timecode(s * 1e6, false)}
                    </Text>
                  ) : (
                    <View key={s} style={[styles.dot, { left: x(s * 1e6) - 1 }]} />
                  ),
                )}
              </View>
            )}
            {!compact && !!project.chapters?.length && <ChapterBand x={x} durationUs={durationUs} />}
            {tracks.map((track) => (
              <View
                key={track.id}
                onLayout={(e) => {
                  rows.current.set(track.id, e.nativeEvent.layout);
                  if (track.id === MAIN_TRACK || track.id === useEditor.getState().selection?.trackId) place();
                }}>
                <Lane
                  track={track}
                  project={project}
                  x={x}
                  thumbs={compact ? [] : thumbs}
                  compact={compact}
                  missing={missing}
                  onMissing={onMissing}
                  selectedClip={selection?.trackId === track.id ? selection.clipId : null}
                  onTrimming={setTrimming}
                  onLift={(clip, y) => lift(clip, track, y)}
                  onDrag={(dx, dy, pageX) => {
                    finger.current.x = pageX;
                    step(dx, dy);
                  }}
                  onDrop={drop}
                  onCancel={stop}
                />
              </View>
            ))}
            {!compact && !hasSound && <Ghost x={x} durationUs={durationUs} label="Add sound" onPress={() => router.push('/sounds')} />}
            {!compact && <Ghost x={x} durationUs={durationUs} label="Add text" onPress={() => openPanel('text')} />}
            <MoveLayer project={project} x={x} rows={rows.current} laneGap={laneGap} thumbs={compact ? [] : thumbs} />
          </Pressable>
        </ScrollView>
      </ScrollView>
      <View pointerEvents="none" style={[styles.playhead, compact && styles.playheadCompact, { left: half - 1, bottom: bottomInset }]} />
      {!compact && <View pointerEvents="none" style={[styles.grip, { left: half - 6 }]} />}
      <RecordingClip playhead={half} bottom={bottomInset} pxPerSecond={PX_PER_SECOND} />
    </View>
  );
}

type Trim = { clipId: string; side: 'left' | 'right'; dxUs: number };

/** Where a trim leaves the clip, clamped as the engine clamps it: within its file and at least a frame long. */
function trimmed(clip: Clip, project: Project, trim: Trim) {
  const content = clip.content.type === 'media' ? clip.content : null;
  const asset = content && project.assets.find((a) => a.id === content.assetId);
  const speed = content?.speed ?? 0;
  const timed = !!content && speed > 0 && asset?.kind !== 'image';
  const minUs = 1e6 / project.canvas.fps;
  if (trim.side === 'right') {
    const maxUs = timed ? (asset!.durationUs - content!.sourceInUs) / speed : Infinity;
    return {
      startUs: clip.startUs,
      durationUs: Math.round(Math.max(minUs, Math.min(clip.durationUs + trim.dxUs, maxUs))),
      sourceInUs: null,
    };
  }
  const lower = Math.max(timed ? -content!.sourceInUs / speed : -Infinity, -clip.startUs);
  const delta = Math.round(Math.min(Math.max(trim.dxUs, lower), clip.durationUs - minUs));
  return {
    startUs: clip.startUs + delta,
    durationUs: clip.durationUs - delta,
    sourceInUs: timed ? Math.max(0, content!.sourceInUs + Math.round(delta * speed)) : null,
  };
}

/** A side of the selected clip: dragging it trims the clip, as one edit when the finger lets go. */
function Handle({
  side,
  left,
  atUs,
  onMove,
  onEnd,
  onStep,
}: {
  side: 'left' | 'right';
  left: number;
  /** Where on the timeline the side is, for a screen reader, whose swipes move it a frame with `onStep`. */
  atUs: number;
  onMove: (dxUs: number) => void;
  onEnd: (dxUs: number | null) => void;
  onStep: (direction: 1 | -1) => void;
}) {
  const props = useRef({ onMove, onEnd });
  props.current = { onMove, onEnd };
  const sidewaysLock = useRef<boolean | null>(null);
  const sideways = (g: { dx: number; dy: number }) => sidewaysLock.current ?? Math.abs(g.dx) >= Math.abs(g.dy);
  const dx = (g: { dx: number }) => (g.dx / PX_PER_SECOND) * 1e6;
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: () => {
        sidewaysLock.current = null;
        props.current.onMove(0);
      },
      onPanResponderMove: (_, g) => {
        if (sidewaysLock.current === null && Math.hypot(g.dx, g.dy) >= 8) sidewaysLock.current = sideways(g);
        props.current.onMove(sideways(g) ? dx(g) : 0);
      },
      onPanResponderRelease: (_, g) => props.current.onEnd(sideways(g) && Math.abs(g.dx) >= 2 ? dx(g) : null),
      onPanResponderTerminate: () => props.current.onEnd(null),
    }),
  ).current;
  return (
    <View
      accessible
      accessibilityRole="adjustable"
      accessibilityLabel={side === 'left' ? 'Trim the start' : 'Trim the end'}
      accessibilityValue={{ text: timecode(atUs) }}
      accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }]}
      onAccessibilityAction={(e) => onStep(e.nativeEvent.actionName === 'increment' ? 1 : -1)}
      hitSlop={{ left: 12, right: 12, top: 6, bottom: 6 }}
      style={[styles.handle, { left }]}
      {...responder.panHandlers}
    />
  );
}

function Lane({
  track,
  project,
  x,
  thumbs,
  compact,
  missing,
  onMissing,
  selectedClip,
  onTrimming,
  onLift,
  onDrag,
  onDrop,
  onCancel,
}: {
  track: Track;
  project: Project;
  x: (us: number) => number;
  thumbs: string[];
  compact?: boolean;
  missing: string[];
  onMissing: () => void;
  selectedClip: string | null;
  onTrimming: (on: boolean) => void;
} & Omit<LiftHandlers, 'onLift' | 'onTap'> & { onLift: (clip: Clip, y: number) => boolean }) {
  const kind = clipKind(track);
  const lock = useLock();
  const picked = useEditor((s) => s.picked);
  const marked = useEditor((s) => s.marked);
  const cut = useEditor((s) => s.cut);
  const captionsOpen = useEditor((s) => s.panel === 'captions' && kind === 'caption');
  const quiet = useEditor((s) => !!s.selection || (s.panel !== null && s.panel !== 'transition'));
  const nearest = useEngine((s) => (track.id === MAIN_TRACK ? nearestCut(track.clips, s.transport.tUs) : null));
  const lifted = useMove((s) => s.move?.ids);
  const [trim, setTrim] = useState<Trim | null>(null);
  const place = (clip: Clip) => (trim?.clipId === clip.id ? trimmed(clip, project, trim) : clip);
  const width = (us: number) => Math.max(4, (us / 1e6) * PX_PER_SECOND - 2);
  const endTrim = (clip: Clip, side: Trim['side'], dxUs: number | null, key?: string) => {
    setTrim(null);
    onTrimming(false);
    if (dxUs === null) return;
    if (lock) return useEngine.setState({ error: lock });
    const to = trimmed(clip, project, { clipId: clip.id, side, dxUs });
    if (to.startUs === clip.startUs && to.durationUs === clip.durationUs) return;
    edit([{ type: 'trimClip', clipId: clip.id, ...to }], key).catch((e) => useEngine.setState({ error: message(e) }));
  };
  const lost = (clip: Clip) => clip.content.type === 'media' && missing.includes(clip.content.assetId);
  const press = (clip: Clip) => {
    if (picked === null) {
      if (lost(clip)) onMissing();
      select({ trackId: track.id, clipId: clip.id });
      if (kind === 'text') openPanel(TEXT_EDIT);
      return;
    }
    useEditor.setState({ picked: picked.includes(clip.id) ? picked.filter((id) => id !== clip.id) : [...picked, clip.id] });
  };
  const chosen = track.clips.find((c) => c.id === selectedClip);
  const mainEnd = track.id === MAIN_TRACK ? Math.max(0, ...track.clips.map((c) => c.startUs + c.durationUs)) : 0;
  return (
    <View
      style={[
        styles.lane,
        { height: (compact ? COMPACT : HEIGHT)[kind] },
        kind === 'caption' && !compact && styles.captionLane,
        compact && styles.compactLane,
      ]}>
      {track.id === MAIN_TRACK && !compact && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Cover"
          onPress={() => router.push('/cover')}
          style={[styles.cover, { left: x(0) - 52 - 24 }]}>
          <ImageIcon size={16} color={color.muted} />
          <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.coverLabel}>
            Cover
          </Text>
        </Pressable>
      )}
      {track.id === MAIN_TRACK && !compact && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Add media"
          onPress={() => router.push('/add-media')}
          style={[styles.addMedia, { left: x(mainEnd) + 3 }]}>
          <Plus size={20} color="#000" />
        </Pressable>
      )}
      {track.clips.map((clip, i) => {
        const at = place(clip);
        const w = width(at.durationUs);
        const before = i > 0 ? x(at.startUs) - x(track.clips[i - 1].startUs + track.clips[i - 1].durationUs) : Infinity;
        const after = i + 1 < track.clips.length ? x(track.clips[i + 1].startUs) - x(at.startUs) - w : Infinity;
        const slop = Math.max(0, (MIN_HIT - w) / 2);
        return (
          <ClipView
            key={clip.id}
            clip={clip}
            kind={kind}
            project={project}
            label={clipName(project, kind, clip)}
            left={x(at.startUs)}
            width={w}
            hitSlop={slop > 0 ? { left: Math.min(slop, Math.max(0, before)), right: Math.min(slop, Math.max(0, after)) } : undefined}
            missing={lost(clip)}
            thumbs={kind === 'video' && !lost(clip) ? thumbs : []}
            selected={clip.id === selectedClip || clip.id === marked || !!picked?.includes(clip.id) || captionsOpen}
            handles={clip.id === selectedClip && picked === null}
            compact={compact}
            lifted={!!lifted?.includes(clip.id)}
            onTap={() => press(clip)}
            onLift={(y) => onLift(clip, y)}
            onDrag={onDrag}
            onDrop={onDrop}
            onCancel={onCancel}
          />
        );
      })}
      {track.id === MAIN_TRACK &&
        track.clips.slice(1).map((clip) => {
          const on = cut === clip.id || !!clip.transitionIn;
          if (cut !== clip.id && (quiet || (!on && clip.id !== nearest))) return null;
          const Icon = TRANSITIONS.find((t) => t.kind === clip.transitionIn?.kind)?.Icon;
          return (
            <Pressable
              key={`cut-${clip.id}`}
              accessibilityRole="button"
              accessibilityLabel="Transition"
              accessibilityState={{ selected: cut === clip.id }}
              hitSlop={14}
              onPress={() => selectCut(clip.id)}
              style={[
                styles.cut,
                { left: x(clip.startUs) - 9 },
                compact ? { top: (COMPACT.video - 16) / 2 } : null,
                cut === clip.id && styles.cutChosen,
              ]}>
              {Icon && clip.transitionIn ? <Icon size={11} color="#000" strokeWidth={2.5} /> : <View style={styles.cutMark} />}
            </Pressable>
          );
        })}
      {chosen && picked === null && !lifted && (
        <SelectionFrame
          left={x(place(chosen).startUs) - HANDLE}
          width={width(place(chosen).durationUs) + 2 * HANDLE}
          height={(compact ? COMPACT : HEIGHT)[kind]}
        />
      )}
      {chosen &&
        picked === null &&
        !lifted &&
        (['left', 'right'] as const).map((side) => {
          const at = place(chosen);
          return (
            <Handle
              key={side}
              side={side}
              left={side === 'left' ? x(at.startUs) - HANDLE : x(at.startUs) + width(at.durationUs)}
              atUs={side === 'left' ? at.startUs : at.startUs + at.durationUs}
              onMove={(dxUs) => {
                onTrimming(true);
                setTrim({ clipId: chosen.id, side, dxUs });
              }}
              onEnd={(dxUs) => endTrim(chosen, side, dxUs)}
              onStep={(direction) => endTrim(chosen, side, (direction * 1e6) / project.canvas.fps, `trim:${side}:${chosen.id}`)}
            />
          );
        })}
    </View>
  );
}

function ClipView({
  clip,
  kind,
  project,
  label,
  left,
  width: w,
  thumbs,
  selected,
  handles,
  compact,
  lifted,
  missing,
  hitSlop,
  ...gesture
}: {
  clip: Clip;
  kind: ClipKind;
  project: Project;
  label: string;
  left: number;
  width: number;
  thumbs: string[];
  selected: boolean;
  handles: boolean;
  compact?: boolean;
  lifted?: boolean;
  /** Its file is gone: drawn as missing with its name, in place of its picture. */
  missing?: boolean;
  hitSlop?: { left: number; right: number };
} & Partial<LiftHandlers>) {
  const speed = clip.content.type === 'media' ? clip.content.speed : 1;
  const pitch = Math.max(16, Math.round(HEIGHT.video * (project.canvas.width / project.canvas.height)));
  const tiles = Math.max(1, Math.ceil(w / pitch));
  const totalUs = Math.max(1, ...mainClips(project).map((c) => c.startUs + c.durationUs));
  const thumbAt = (i: number) => {
    const tUs = clip.startUs + ((i * pitch + pitch / 2) / PX_PER_SECOND) * 1e6;
    return thumbs[Math.max(0, Math.min(thumbs.length - 1, Math.floor((tUs / totalUs) * thumbs.length)))];
  };
  const chip =
    kind === 'video'
      ? [label.replace(/\.[^./]+$/, ''), speed !== 1 && speed > 0 ? `${Math.round(speed * 100) / 100}×` : ''].filter(Boolean).join(' · ')
      : '';
  const panHandlers = useLift(gesture);
  return (
    <View
      accessible
      accessibilityRole="button"
      accessibilityLabel={`${kind === 'video' ? 'Video clip' : kind === 'audio' ? 'Sound' : kind === 'caption' ? 'Caption' : kind === 'text' ? 'Text' : 'Overlay'}${label ? `, ${label}` : ''}${missing ? ', missing' : ''}`}
      accessibilityState={{ selected }}
      onAccessibilityTap={gesture.onTap}
      hitSlop={hitSlop}
      {...panHandlers}
      style={[
        styles.clip,
        { left, width: w, backgroundColor: missing ? MISSING_FILL : FILL[kind], borderRadius: kind === 'caption' ? 5 : 6 },
        lifted && styles.lifted,
      ]}>
      {kind === 'video' &&
        thumbs.length > 0 &&
        Array.from({ length: tiles }, (_, i) => <Image key={i} source={{ uri: thumbAt(i) }} style={[styles.tile, { width: pitch - 1 }]} />)}
      {kind === 'audio' && !missing && (
        <Waveform project={project} clip={clip} width={w} height={(compact ? COMPACT : HEIGHT).audio} pxPerSecond={PX_PER_SECOND} />
      )}
      {kind === 'video' && !missing && chip !== '' && w > 24 && (
        <Sticky left={left} width={w} inset={4} style={styles.chipPlace}>
          <View style={[styles.nameChip, { maxWidth: w - 8 }]}>
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.nameChipLabel}>
              {chip}
            </Text>
          </View>
        </Sticky>
      )}
      {missing && w > 16 && (
        <View style={[styles.clipTitle, styles.missing]}>
          <FileX size={12} color={color.danger} />
          {w > 34 && (
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.clipName}>
              {label}
            </Text>
          )}
        </View>
      )}
      {!missing && kind === 'audio' && w > 24 && (
        <Sticky left={left} width={w} inset={6} style={styles.soundPlace}>
          <View style={[styles.clipTitle, styles.soundLabel, { maxWidth: w - 12 }]}>
            <Music2 size={11} color="#fff" />
            {label !== '' && (
              <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.soundName}>
                {label}
              </Text>
            )}
          </View>
        </Sticky>
      )}
      {!missing && kind === 'overlay' && w > 34 && (
        <View style={styles.clipBody}>
          <View style={styles.clipTitle}>
            <ClipIcon kind={kind} project={project} clip={clip} />
            {label !== '' && (
              <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.clipName}>
                {label}
              </Text>
            )}
          </View>
        </View>
      )}
      {!missing && (kind === 'caption' || kind === 'text') && w > 14 && label !== '' && (
        <Text
          numberOfLines={1}
          maxFontSizeMultiplier={FIXED_TEXT}
          ellipsizeMode={kind === 'caption' ? 'clip' : 'tail'}
          style={styles.clipLabel}>
          {label}
        </Text>
      )}
      {selected && !handles && (
        <View
          pointerEvents="none"
          style={[
            StyleSheet.absoluteFill,
            styles.picked,
            { borderRadius: kind === 'caption' ? 5 : 6, borderWidth: kind === 'caption' ? 1.5 : 2 },
          ]}
        />
      )}
      {handles &&
        clip.keyframes.map((k) => (
          <View
            key={k.tUs}
            pointerEvents="none"
            style={[styles.keyframe, { left: Math.max(4, Math.min(w - 12, (k.tUs / clip.durationUs) * w - 4)) }]}
          />
        ))}
    </View>
  );
}

type LiftHandlers = {
  onTap: () => void;
  /** The finger rested on the clip `y` below its top; false when it cannot move, which keeps the timeline scrolling. */
  onLift: (y: number) => boolean;
  onDrag: (dx: number, dy: number, pageX: number) => void;
  onDrop: () => void;
  onCancel: () => void;
};

/** A tap, or a long press that lifts the clip and then moves it with the finger; moving before the lift scrolls. */
function useLift(handlers: Partial<LiftHandlers>) {
  const props = useRef(handlers);
  props.current = handlers;
  const state = useRef<{ timer: ReturnType<typeof setTimeout> | null; lifted: boolean }>({ timer: null, lifted: false });
  const settle = () => {
    if (state.current.timer) clearTimeout(state.current.timer);
    const lifted = state.current.lifted;
    state.current = { timer: null, lifted: false };
    return lifted;
  };
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => !!props.current.onTap,
      onPanResponderTerminationRequest: () => !state.current.lifted,
      onPanResponderGrant: (e) => {
        const y = e.nativeEvent.locationY;
        state.current.timer = setTimeout(() => {
          state.current.timer = null;
          state.current.lifted = props.current.onLift?.(y) ?? false;
        }, LIFT_MS);
      },
      onPanResponderMove: (e, g) => {
        if (state.current.lifted) props.current.onDrag?.(g.dx, g.dy, e.nativeEvent.pageX);
        else if (state.current.timer && Math.hypot(g.dx, g.dy) > 8) settle();
      },
      onPanResponderRelease: (_, g: PanResponderGestureState) => {
        const waiting = !!state.current.timer;
        if (settle()) props.current.onDrop?.();
        else if (waiting && Math.hypot(g.dx, g.dy) <= 8) props.current.onTap?.();
      },
      onPanResponderTerminate: () => {
        if (settle()) props.current.onCancel?.();
      },
    }),
  ).current;
  return responder.panHandlers;
}

/** The name a motion graphic's scene gives itself, as the desktop's timeline shows it. */
const graphicName = (scene: unknown) => {
  const name = scene && typeof scene === 'object' && 'name' in scene ? scene.name : undefined;
  return typeof name === 'string' && name.trim() ? name : 'Graphic';
};

const clipName = (project: Project, kind: ClipKind, clip: Clip) => {
  if (clip.content.type === 'text') return clip.content.text;
  if (clip.content.type === 'graphic') return graphicName(clip.content.scene);
  if (clip.content.type !== 'media') return '';
  const assetId = clip.content.assetId;
  const asset = project.assets.find((a) => a.id === assetId);
  if (kind === 'audio' && asset?.credit) return [asset.credit.title, asset.credit.author].filter(Boolean).join(' · ');
  return asset?.path.split('/').pop() ?? '';
};

/** The main-track clip whose cut before it is nearest `tUs`, so a cut between short clips still offers its transition there. */
function nearestCut(clips: Clip[], tUs: number) {
  let best: Clip | null = null;
  for (const c of clips.slice(1)) if (!best || Math.abs(c.startUs - tUs) < Math.abs(best.startUs - tUs)) best = c;
  return best?.id ?? null;
}

function snap(value: number, candidates: number[], threshold: number): number | null {
  let best: number | null = null;
  for (const c of candidates)
    if (Math.abs(c - value) <= threshold && (best === null || Math.abs(c - value) < Math.abs(best - value))) best = c;
  return best;
}

/** Where the engine puts a clip moved to the magnetic main track: before the first other clip whose middle is later. */
const mainInsertIndex = (others: Clip[], startUs: number) => {
  const i = others.findIndex((c) => c.startUs + c.durationUs / 2 > startUs);
  return i < 0 ? others.length : i;
};

/** Where main-track clips moved to `startUs` go in: before `others[at]`, the clips that stay, and not before `fromUs`. */
function mainSlot(main: Clip[], moving: string[], startUs: number, fromUs = 0) {
  const others = main.filter((c) => !moving.includes(c.id));
  let at = mainInsertIndex(others, startUs);
  let slotUs = others.slice(0, at).reduce((t, c) => t + c.durationUs, 0);
  for (; slotUs < fromUs && at < others.length; at++) slotUs += others[at].durationUs;
  return { others, at };
}

const blockLength = (block: Clip[]) => block.reduce((t, c) => t + c.durationUs, 0);
/** Where the picked main-track clips would start put back to back around the lifted one, which stays in place. */
const blockLead = (block: Clip[], lifted: Clip) =>
  lifted.startUs -
  blockLength(
    block.slice(
      0,
      Math.max(
        0,
        block.findIndex((c) => c.id === lifted.id),
      ),
    ),
  );
const blockStart = (m: Move & { block: Clip[] }) => Math.max(0, blockLead(m.block, m.clip) + m.dxUs);
/** How early the picked main-track clips may go in so the picked clips that follow them stop at the start no sooner. */
const blockFloor = (m: Move & { block: Clip[] }) => (m.group.length ? m.block[0].startUs - Math.min(...m.group.map((c) => c.startUs)) : 0);

/**
 * The edits that put the main-track clips `ids` together, in their order, before the main-track clip `before` (at the
 * end without one), and move the clips `along` by the time the first of them moves, as the desktop does. Each move
 * shortens the transition before it for the moment, so the transitions are set again once the clips are in place.
 */
function moveBlock(project: Project, ids: string[], before: string | null, along: string[]): EditCmd[] | null {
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
    cmds.push({ type: 'moveClip', clipId: clip.id, trackId: MAIN_TRACK, startUs });
    const next = order.filter((c) => c.id !== clip.id);
    next.splice(before === null ? next.length : next.findIndex((c) => c.id === before), 0, clip);
    let t = 0;
    order = next.map((c) => ({ ...c, startUs: (t += c.durationUs) - c.durationUs }));
  }
  for (const c of order.slice(1)) if (c.transitionIn) cmds.push({ type: 'setTransition', clipId: c.id, transition: c.transitionIn });
  if (along.length > 0 && shiftUs !== 0) cmds.push({ type: 'moveClips', clipIds: along, offsetUs: shiftUs });
  return cmds;
}

/** The main-track clips `m` puts in, the slot they go in and the cut that marks it, or null when it does not go on the main track. */
function mainDrop(project: Project, m: Move) {
  const main = mainClips(project);
  if (m.block) {
    const block = { ...m, block: m.block };
    return {
      ids: m.block.map((c) => c.id),
      ...mainSlot(
        main,
        m.block.map((c) => c.id),
        blockStart(block),
        blockFloor(block),
      ),
    };
  }
  if (m.group.length || (m.target !== MAIN_TRACK && !(m.target === undefined && m.track.id === MAIN_TRACK))) return null;
  return { ids: [m.clip.id], ...mainSlot(main, [m.clip.id], Math.max(0, m.clip.startUs + m.dxUs)) };
}

/** The edits a drop of `m` makes as one undo step, as the desktop's drag; null when nothing would change. */
function moveCmds(project: Project, m: Move): EditCmd[] | null {
  const startUs = Math.max(0, m.clip.startUs + m.dxUs);
  const main = mainDrop(project, m);
  if (m.block && main)
    return moveBlock(
      project,
      main.ids,
      main.others[main.at]?.id ?? null,
      m.group.map((c) => c.id),
    );
  if (m.group.length) {
    if (startUs === m.clip.startUs) return null;
    return [{ type: 'moveClips', clipIds: [m.clip.id, ...m.group.map((c) => c.id)], offsetUs: startUs - m.clip.startUs }];
  }
  if (m.target && typeof m.target === 'object')
    return [{ type: 'moveClip', clipId: m.clip.id, trackId: m.target.below, startUs, newTrack: 'below' }];
  const trackId = m.target === undefined ? m.track.id : m.target;
  if (trackId === m.track.id && (main ? main.at === m.track.clips.findIndex((c) => c.id === m.clip.id) : startUs === m.clip.startUs))
    return null;
  return [{ type: 'moveClip', clipId: m.clip.id, trackId, startUs }];
}

/**
 * The lifted clips following the finger over the lanes, the line they snap to, and an `accent` mark where they go in:
 * a cut on the main track, or a bar where a new track opens.
 */
function MoveLayer({
  project,
  x,
  rows,
  laneGap,
  thumbs,
}: {
  project: Project;
  x: (us: number) => number;
  rows: Map<string, LayoutRectangle>;
  laneGap: number;
  thumbs: string[];
}) {
  const m = useMove((s) => s.move);
  if (!m) return null;
  const startUs = Math.max(0, m.clip.startUs + m.dxUs);
  const px = (us: number) => Math.max(4, (us / 1e6) * PX_PER_SECOND - 2);
  const main = mainDrop(project, m);
  const mainRow = rows.get(MAIN_TRACK);
  const cutUs = main && (main.others[main.at]?.startUs ?? Math.max(0, ...main.others.map((c) => c.startUs + c.durationUs)));
  const trackOf = (clip: Clip) => project.tracks.find((t) => t.clips.some((c) => c.id === clip.id)) ?? m.track;
  const ghosts = m.block
    ? m.block.map((clip, i) => ({
        clip,
        startUs: blockStart({ ...m, block: m.block! }) + blockLength(m.block!.slice(0, i)),
        follow: false,
      }))
    : [{ clip: m.clip, startUs, follow: !m.group.length }];
  ghosts.push(...m.group.map((clip) => ({ clip, startUs: clip.startUs + m.dxUs, follow: false })));
  let bar: number | null = null;
  if (m.target === null) {
    const fits = displayTracks(project).filter((t) => t.kind === m.track.kind && isCaptionTrack(t) === isCaptionTrack(m.track));
    const audio = m.track.kind === 'audio';
    const edge = rows.get((audio ? fits.at(-1) : fits[0])?.id ?? '');
    if (edge) bar = audio ? edge.y + edge.height - laneGap : edge.y - laneGap + 1;
  } else if (m.target && typeof m.target === 'object') {
    const upper = rows.get(m.target.below);
    if (upper) bar = upper.y + upper.height - laneGap + 1;
  }
  return (
    <View pointerEvents="none" style={StyleSheet.absoluteFill}>
      {m.snapUs !== null && <View style={[styles.snapLine, { left: x(m.snapUs) }]} />}
      {main && mainRow && cutUs !== null && (
        <View style={[styles.slot, { left: x(cutUs) - 2, top: mainRow.y, height: mainRow.height - laneGap }]} />
      )}
      {bar !== null && <View style={[styles.newTrack, { left: x(startUs), width: px(m.clip.durationUs), top: bar }]} />}
      {ghosts.map(({ clip, startUs, follow }) => {
        const track = trackOf(clip);
        const row = rows.get(track.id);
        const kind = clipKind(track);
        if (!row) return null;
        return (
          <View key={clip.id} style={[styles.floating, { top: row.y + (follow ? m.dy : 0), height: row.height - laneGap }]}>
            <ClipView
              clip={clip}
              kind={kind}
              project={project}
              label={clipName(project, kind, clip)}
              left={x(startUs)}
              width={px(clip.durationUs)}
              thumbs={kind === 'video' ? thumbs : []}
              selected
              handles={false}
            />
          </View>
        );
      })}
    </View>
  );
}

function ClipIcon({ kind, project, clip }: { kind: ClipKind; project: Project; clip: Clip }) {
  if (kind === 'audio') return <Music2 size={11} color={color.fg} />;
  const assetId = clip.content.type === 'media' ? clip.content.assetId : null;
  const video = project.assets.find((a) => a.id === assetId)?.kind === 'video';
  return video ? <Film size={11} color={color.fg} /> : <ImageIcon size={11} color={color.fg} />;
}

function Ghost({ x, durationUs, label, onPress }: { x: (us: number) => number; durationUs: number; label: string; onPress: () => void }) {
  const scrolled = useEngine((s) => Math.round((s.transport.tUs / 1e6) * PX_PER_SECOND));
  const [top, setTop] = useState<number | null>(null);
  const clear = useLanesShown((s) => top !== null && top + GHOST_LABEL_BOTTOM <= s.bottom);
  const start = x(0) - 1;
  return (
    <View style={[styles.lane, { height: GHOST }]} onLayout={(e) => setTop(e.nativeEvent.layout.y)}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={label}
        onPress={onPress}
        style={[styles.ghost, { left: start, width: Math.max(x(durationUs) - start, 160) }]}>
        <View style={[styles.ghostLabel, { left: Math.max(8, scrolled + 8 - start) }, !clear && styles.hidden]}>
          <Plus size={12} color={color.muted} />
          <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.ghostText}>
            {label}
          </Text>
        </View>
      </Pressable>
    </View>
  );
}

function Sticky({
  left,
  width,
  inset,
  style,
  children,
}: {
  left: number;
  width: number;
  inset: number;
  style: object;
  children: ReactNode;
}) {
  const [own, setOwn] = useState(0);
  const offset = useEngine((s) =>
    Math.max(inset, Math.min(width - own - inset, Math.round((s.transport.tUs / 1e6) * PX_PER_SECOND) + inset - left)),
  );
  return (
    <View pointerEvents="none" onLayout={(e) => setOwn(e.nativeEvent.layout.width)} style={[styles.sticky, style, { left: offset }]}>
      {children}
    </View>
  );
}

function SelectionFrame({ left, width, height }: { left: number; width: number; height: number }) {
  return (
    <View pointerEvents="none" style={[styles.frame, { left, width, height: height + 4 }]}>
      <View style={[styles.grip16, { top: (height - 16) / 2, left: (HANDLE - 2) / 2 - HANDLE }]} />
      <View style={[styles.grip16, { top: (height - 16) / 2, right: (HANDLE - 2) / 2 - HANDLE }]} />
    </View>
  );
}

const TICK_LABEL = 44;

const styles = StyleSheet.create({
  timeline: { flex: 1, backgroundColor: color.well, borderTopWidth: 1, borderTopColor: color.hairline },
  compact: { flex: 0, height: 128, paddingTop: TOP_PAD, borderTopWidth: 0 },
  compactLane: { marginBottom: 5 },
  lanes: { flexGrow: 1 },
  content: { flex: 1 },
  ruler: { height: RULER },
  tick: { position: 'absolute', top: 5, width: TICK_LABEL, textAlign: 'center' },
  dot: { position: 'absolute', top: 10, width: 2, height: 2, borderRadius: 1, backgroundColor: color.subtle },
  lane: { marginBottom: 6 },
  captionLane: { marginBottom: 8 },
  clip: { position: 'absolute', top: 0, bottom: 0, overflow: 'hidden', flexDirection: 'row', alignItems: 'center', paddingHorizontal: 0 },
  picked: { borderColor: '#ffffff', borderWidth: 2 },
  lifted: { opacity: 0.35 },
  floating: { position: 'absolute', left: 0, right: 0 },
  snapLine: { position: 'absolute', top: 0, bottom: 0, width: 1, backgroundColor: color.accent },
  slot: { position: 'absolute', width: 4, borderRadius: 2, backgroundColor: color.accent },
  newTrack: { position: 'absolute', height: 3, borderRadius: 1.5, backgroundColor: color.accent },
  keyframe: {
    position: 'absolute',
    bottom: 5,
    width: 8,
    height: 8,
    backgroundColor: color.accent,
    borderWidth: 1,
    borderColor: '#000',
    transform: [{ rotate: '45deg' }],
  },
  handle: { position: 'absolute', top: 0, bottom: 0, width: HANDLE },
  frame: {
    position: 'absolute',
    top: -2,
    borderColor: '#ffffff',
    borderTopWidth: 2,
    borderBottomWidth: 2,
    borderLeftWidth: HANDLE,
    borderRightWidth: HANDLE,
    borderRadius: 7,
  },
  grip16: { position: 'absolute', width: 2, height: 16, borderRadius: 1, backgroundColor: color.well },
  cut: {
    position: 'absolute',
    top: (HEIGHT.video - 16) / 2,
    width: 16,
    height: 16,
    borderRadius: 4,
    backgroundColor: '#ffffff',
    boxShadow: '0px 0px 4px #00000099',
    alignItems: 'center',
    justifyContent: 'center',
  },
  cutChosen: { outlineWidth: 2, outlineColor: color.accent, outlineOffset: 1 },
  cutMark: { width: 2, height: 8, borderRadius: 1, backgroundColor: color.well },
  sticky: { position: 'absolute' },
  chipPlace: { top: 4 },
  soundPlace: { top: 0, bottom: 0, justifyContent: 'center' },
  nameChip: {
    height: 16,
    borderRadius: 4,
    paddingHorizontal: 5,
    justifyContent: 'center',
    backgroundColor: '#000000a0',
  },
  nameChipLabel: { color: '#ffffff', fontFamily: font.semibold, fontSize: 10 },
  soundLabel: { gap: 4 },
  soundName: { flexShrink: 1, color: '#ffffff', fontFamily: font.semibold, fontSize: 10 },
  clipLabel: { color: '#ffffff', fontFamily: font.medium, fontSize: 11, paddingHorizontal: 8 },
  missing: { paddingHorizontal: 6 },
  clipBody: { flex: 1, paddingHorizontal: 6, gap: 3 },
  clipTitle: { flexDirection: 'row', alignItems: 'center', gap: 5 },
  clipName: { flexShrink: 1, color: color.fg, fontFamily: font.medium, fontSize: 11 },
  addMedia: {
    position: 'absolute',
    top: 10,
    width: 36,
    height: 36,
    borderRadius: 8,
    backgroundColor: color.fg,
    alignItems: 'center',
    justifyContent: 'center',
  },
  cover: {
    position: 'absolute',
    top: 2,
    width: 52,
    height: 52,
    borderRadius: 8,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
    gap: 2,
  },
  coverLabel: { color: color.muted, fontFamily: font.regular, fontSize: 10 },
  tile: { height: HEIGHT.video, marginRight: 1 },
  ghost: {
    position: 'absolute',
    top: 0,
    bottom: 0,
    borderRadius: 6,
    borderWidth: 1,
    borderStyle: 'dashed',
    borderColor: '#ffffff2a',
  },
  ghostLabel: { position: 'absolute', top: 0, bottom: 0, flexDirection: 'row', alignItems: 'center', gap: 4 },
  ghostText: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  hidden: { opacity: 0 },
  playhead: { position: 'absolute', top: 19, width: 2, backgroundColor: '#ffffff', boxShadow: '0px 0px 3px #00000099' },
  playheadCompact: { top: 4 },
  grip: { position: 'absolute', top: 15, width: 12, height: 8, borderRadius: 3, backgroundColor: '#ffffff' },
});
