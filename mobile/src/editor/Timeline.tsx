import { Blend, Film, Gauge, Image as ImageIcon, Music, Plus, Type } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { Image, PanResponder, Pressable, ScrollView, StyleSheet, Text, View, type ScrollViewInstance } from 'react-native';
import { router } from 'expo-router';

import { edit, message, useEngine } from '../engine';
import type { Clip, Project, Track } from '../types';
import { TRANSITIONS } from './panels/Transition';
import { Waveform } from './panels/Waveform';
import { color, font, time } from '../theme';
import {
  MAIN_TRACK,
  TEXT_EDIT,
  clipKind,
  displayTracks,
  openPanel,
  projectDuration,
  select,
  selectCut,
  useEditor,
  useEditorWidth,
  useLock,
  type ClipKind,
} from './state';

export const PX_PER_SECOND = 30;
const TILE = 44;
/** A selected clip narrower than this keeps its picture and gets its trim handles outside it. */
const NARROW = 44;
const HEIGHT: Record<ClipKind, number> = { caption: 22, text: 24, overlay: 30, video: 56, audio: 26 };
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
  onSeek: (tUs: number) => void;
  onScrubbing: (scrubbing: boolean) => void;
};

export function Timeline({ project, thumbs, bottomInset, compact, onSeek, onScrubbing }: Props) {
  const width = useEditorWidth();
  const half = width / 2;
  const scroll = useRef<ScrollViewInstance>(null);
  const lanes = useRef<ScrollViewInstance>(null);
  const visible = useRef(0);
  const centeredFor = useRef('');
  const dragging = useRef(false);
  const selection = useEditor((s) => s.selection);
  const [trimming, setTrimming] = useState(false);
  const durationUs = projectDuration(project);
  const x = (us: number) => half + (us / 1e6) * PX_PER_SECOND;
  const tracks = displayTracks(project);
  const seconds = Array.from({ length: Math.floor(durationUs / 2e6) + 1 }, (_, i) => i * 2);

  useEffect(() => {
    const follow = (tUs: number) => {
      if (!dragging.current) scroll.current?.scrollTo({ x: (tUs / 1e6) * PX_PER_SECOND, animated: false });
    };
    follow(useEngine.getState().transport.tUs);
    return useEngine.subscribe((state, before) => {
      if (state.transport.tUs !== before.transport.tUs) follow(state.transport.tUs);
    });
  }, []);

  const layout = tracks.map((t) => t.id).join();
  /** With more tracks than fit, the timeline opens with the main track in the middle of what shows above the dock. */
  const mainAt = useRef<{ y: number; height: number } | null>(null);
  const centerMain = () => {
    const main = mainAt.current;
    if (compact || !main || !visible.current || centeredFor.current === layout) return;
    centeredFor.current = layout;
    const room = visible.current - bottomInset;
    lanes.current?.scrollTo({ y: Math.max(0, main.y + main.height / 2 - room / 2), animated: false });
  };

  const scrub = (offset: number) => onSeek(Math.round((Math.max(0, offset) / PX_PER_SECOND) * 1e6));

  return (
    <View style={[styles.timeline, compact && styles.compact]} onLayout={(e) => {
        visible.current = e.nativeEvent.layout.height;
        centerMain();
      }}>
      <ScrollView
        ref={lanes}
        scrollEnabled={!trimming}
        alwaysBounceVertical={false}
        showsVerticalScrollIndicator={false}
        contentContainerStyle={[styles.lanes, { paddingBottom: bottomInset }]}>
        <ScrollView
          ref={scroll}
          horizontal
          scrollEnabled={!trimming}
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
                {seconds.map((s) => (
                  <Text key={s} style={[styles.tick, { left: x(s * 1e6) + 4 }]}>
                    {time(s * 1e6)}
                  </Text>
                ))}
              </View>
            )}
            {tracks.map((track) => (
              <View
                key={track.id}
                onLayout={
                  track.id === MAIN_TRACK
                    ? (e) => {
                        mainAt.current = e.nativeEvent.layout;
                        centerMain();
                      }
                    : undefined
                }>
                <Lane
                  track={track}
                  project={project}
                  x={x}
                  thumbs={compact ? [] : thumbs}
                  compact={compact}
                  selectedClip={selection?.trackId === track.id ? selection.clipId : null}
                  onTrimming={setTrimming}
                />
              </View>
            ))}
            {!compact && <Ghost left={x(0)} label="Add sound" onPress={() => router.push('/sounds')} />}
            {!compact && <Ghost left={x(0)} label="Add text" onPress={() => openPanel('text')} />}
          </Pressable>
        </ScrollView>
      </ScrollView>
      <View pointerEvents="none" style={[styles.playhead, { left: half - 1, bottom: bottomInset }]} />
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
  outside,
  onMove,
  onEnd,
}: {
  side: 'left' | 'right';
  left: number;
  outside: boolean;
  onMove: (dxUs: number) => void;
  onEnd: (dxUs: number | null) => void;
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
      accessibilityRole="adjustable"
      accessibilityLabel={side === 'left' ? 'Trim the start' : 'Trim the end'}
      hitSlop={{ left: 12, right: 12, top: 6, bottom: 6 }}
      style={[styles.handle, { left }, outside && (side === 'left' ? styles.handleLeft : styles.handleRight)]}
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
  selectedClip,
  onTrimming,
}: {
  track: Track;
  project: Project;
  x: (us: number) => number;
  thumbs: string[];
  compact?: boolean;
  selectedClip: string | null;
  onTrimming: (on: boolean) => void;
}) {
  const kind = clipKind(track);
  const lock = useLock();
  const picked = useEditor((s) => s.picked);
  const marked = useEditor((s) => s.marked);
  const cut = useEditor((s) => s.cut);
  const [trim, setTrim] = useState<Trim | null>(null);
  const place = (clip: Clip) => (trim?.clipId === clip.id ? trimmed(clip, project, trim) : clip);
  const width = (us: number) => Math.max(4, (us / 1e6) * PX_PER_SECOND - 2);
  const endTrim = (clip: Clip, side: Trim['side'], dxUs: number | null) => {
    setTrim(null);
    onTrimming(false);
    if (dxUs === null) return;
    if (lock) return useEngine.setState({ error: lock });
    const to = trimmed(clip, project, { clipId: clip.id, side, dxUs });
    if (to.startUs === clip.startUs && to.durationUs === clip.durationUs) return;
    edit([{ type: 'trimClip', clipId: clip.id, ...to }]).catch((e) => useEngine.setState({ error: message(e) }));
  };
  const press = (clip: Clip) => {
    if (picked === null) {
      select({ trackId: track.id, clipId: clip.id });
      if (kind === 'text') openPanel(TEXT_EDIT);
      return;
    }
    useEditor.setState({ picked: picked.includes(clip.id) ? picked.filter((id) => id !== clip.id) : [...picked, clip.id] });
  };
  const chosen = track.clips.find((c) => c.id === selectedClip);
  const mainEnd = track.id === MAIN_TRACK ? Math.max(0, ...track.clips.map((c) => c.startUs + c.durationUs)) : 0;
  const name = (clip: Clip) => {
    if (clip.content.type === 'text') return clip.content.text;
    if (clip.content.type !== 'media') return '';
    const assetId = clip.content.assetId;
    const asset = project.assets.find((a) => a.id === assetId);
    return (kind === 'audio' && asset?.credit ? asset.name : asset?.path.split('/').pop()) ?? '';
  };
  return (
    <View
      style={[
        styles.lane,
        { height: kind === 'audio' && chosen ? 52 : (compact ? COMPACT : HEIGHT)[kind] },
        compact && styles.compactLane,
      ]}>
      {track.id === MAIN_TRACK && !compact && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Cover"
          onPress={() => router.push('/cover')}
          style={[styles.cover, { left: x(0) - 52 - 24 }]}>
          <ImageIcon size={16} color={color.muted} />
          <Text style={styles.coverLabel}>Cover</Text>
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
      {track.clips.map((clip) => {
        const at = place(clip);
        return (
          <ClipView
            key={clip.id}
            clip={clip}
            kind={kind}
            project={project}
            label={name(clip)}
            left={x(at.startUs)}
            width={width(at.durationUs)}
            thumbs={kind === 'video' ? thumbs : []}
            selected={clip.id === selectedClip || clip.id === marked || !!picked?.includes(clip.id)}
            handles={clip.id === selectedClip}
            onPress={() => press(clip)}
          />
        );
      })}
      {track.id === MAIN_TRACK &&
        track.clips.slice(1).map((clip) => {
          const on = cut === clip.id || !!clip.transitionIn;
          const Icon = TRANSITIONS.find((t) => t.kind === clip.transitionIn?.kind)?.Icon ?? Blend;
          return (
            <Pressable
              key={`cut-${clip.id}`}
              accessibilityRole="button"
              accessibilityLabel="Transition"
              accessibilityState={{ selected: cut === clip.id }}
              hitSlop={8}
              onPress={() => selectCut(clip.id)}
              style={[styles.cut, { left: x(clip.startUs) - 13 }, compact && { top: 10 }, on ? styles.cutOn : styles.cutOff]}>
              <Icon size={14} color={on ? '#000' : color.fg} />
            </Pressable>
          );
        })}
      {chosen &&
        picked === null &&
        (['left', 'right'] as const).map((side) => {
          const at = place(chosen);
          const outside = width(at.durationUs) < NARROW;
          return (
            <Handle
              key={side}
              side={side}
              outside={outside}
              left={side === 'left' ? x(at.startUs) - (outside ? 10 : 0) : x(at.startUs) + width(at.durationUs) - (outside ? 0 : 10)}
              onMove={(dxUs) => {
                onTrimming(true);
                setTrim({ clipId: chosen.id, side, dxUs });
              }}
              onEnd={(dxUs) => endTrim(chosen, side, dxUs)}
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
  onPress,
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
  onPress: () => void;
}) {
  const speed = clip.content.type === 'media' ? clip.content.speed : 1;
  const tiles = Math.max(1, Math.ceil(w / TILE));
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${kind === 'video' ? 'Video clip' : kind === 'audio' ? 'Sound' : kind === 'caption' ? 'Caption' : kind === 'text' ? 'Text' : 'Overlay'}${label ? `, ${label}` : ''}`}
      accessibilityState={{ selected }}
      onPress={onPress}
      style={[styles.clip, { left, width: w, backgroundColor: FILL[kind], borderRadius: kind === 'video' ? 6 : 5 }]}>
      {kind === 'video' &&
        Array.from({ length: tiles }, (_, i) => {
          const thumb = thumbs[Math.min(thumbs.length - 1, Math.floor((i / tiles) * thumbs.length))];
          return thumb ? <Image key={i} source={{ uri: thumb }} style={styles.tile} /> : null;
        })}
      {kind === 'video' && speed !== 1 && speed > 0 && w > 50 && (
        <View style={styles.badge}>
          <Gauge size={10} color={color.fg} />
          <Text style={styles.badgeLabel}>{`${Math.round(speed * 100) / 100}×`}</Text>
        </View>
      )}
      {(kind === 'audio' || kind === 'overlay') && w > 34 && (
        <View style={[styles.clipBody, handles && styles.clipBodyOn]}>
          <View style={styles.clipTitle}>
            <ClipIcon kind={kind} project={project} clip={clip} />
            {label !== '' && (
              <Text numberOfLines={1} style={styles.clipName}>
                {label}
              </Text>
            )}
          </View>
          {kind === 'audio' && handles && <Waveform project={project} clip={clip} width={w - 24} pxPerSecond={PX_PER_SECOND} />}
        </View>
      )}
      {kind !== 'audio' && kind !== 'overlay' && (kind !== 'video' || !thumbs.length) && w > 34 && label !== '' && (
        <Text numberOfLines={1} style={[styles.clipLabel, handles && w >= NARROW && styles.clipLabelOn]}>
          {label}
        </Text>
      )}
      {selected && (
        <View
          pointerEvents="none"
          style={[
            StyleSheet.absoluteFill,
            handles && w >= NARROW ? styles.selected : styles.picked,
            { borderRadius: kind === 'video' ? 6 : 5 },
          ]}
        />
      )}
    </Pressable>
  );
}

function ClipIcon({ kind, project, clip }: { kind: ClipKind; project: Project; clip: Clip }) {
  if (kind === 'audio') return <Music size={11} color={color.fg} />;
  const assetId = clip.content.type === 'media' ? clip.content.assetId : null;
  const video = project.assets.find((a) => a.id === assetId)?.kind === 'video';
  return video ? <Film size={11} color={color.fg} /> : <ImageIcon size={11} color={color.fg} />;
}

function Ghost({ left, label, onPress }: { left: number; label: string; onPress: () => void }) {
  return (
    <View style={[styles.lane, { height: 24 }]}>
      <Pressable accessibilityRole="button" onPress={onPress} style={[styles.ghost, { left }]}>
        <Plus size={11} color={color.muted} />
        <Text style={styles.ghostLabel}>{label}</Text>
      </Pressable>
    </View>
  );
}

const styles = StyleSheet.create({
  timeline: { flex: 1, backgroundColor: color.well, paddingTop: 10 },
  compact: { flex: 0, height: 128 },
  compactLane: { marginBottom: 5 },
  lanes: { flexGrow: 1 },
  content: { flex: 1 },
  ruler: { height: 16, marginBottom: 6 },
  tick: { position: 'absolute', color: '#6e6e75', fontFamily: font.regular, fontSize: 11 },
  lane: { marginBottom: 6 },
  clip: { position: 'absolute', top: 0, bottom: 0, overflow: 'hidden', flexDirection: 'row', alignItems: 'center', paddingHorizontal: 0 },
  selected: { borderColor: color.fg, borderTopWidth: 2, borderBottomWidth: 2, borderLeftWidth: 10, borderRightWidth: 10 },
  picked: { borderColor: color.fg, borderWidth: 2 },
  handle: { position: 'absolute', top: 0, bottom: 0, width: 10 },
  handleLeft: { backgroundColor: color.fg, borderTopLeftRadius: 5, borderBottomLeftRadius: 5 },
  handleRight: { backgroundColor: color.fg, borderTopRightRadius: 5, borderBottomRightRadius: 5 },
  cut: {
    position: 'absolute',
    top: 16,
    width: 24,
    height: 24,
    borderRadius: 6,
    borderWidth: 1,
    borderColor: '#000',
    alignItems: 'center',
    justifyContent: 'center',
  },
  cutOn: { backgroundColor: color.fg },
  cutOff: { backgroundColor: '#000000b3', borderColor: '#ffffff33' },
  badge: {
    position: 'absolute',
    top: 4,
    left: 4,
    height: 18,
    borderRadius: 9,
    paddingHorizontal: 6,
    gap: 3,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: '#000000b3',
  },
  badgeLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 10 },
  clipLabelOn: { paddingLeft: 16 },
  clipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11, paddingHorizontal: 6 },
  clipBody: { flex: 1, paddingHorizontal: 6, gap: 3 },
  clipBodyOn: { paddingHorizontal: 12 },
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
  tile: { width: TILE, height: 56 },
  ghost: {
    position: 'absolute',
    top: 0,
    bottom: 0,
    width: 200,
    borderRadius: 5,
    borderWidth: 1,
    borderStyle: 'dashed',
    borderColor: '#ffffff24',
    flexDirection: 'row',
    alignItems: 'center',
    gap: 6,
    paddingHorizontal: 8,
  },
  ghostLabel: { color: color.muted, fontFamily: font.regular, fontSize: 11 },
  playhead: { position: 'absolute', top: 4, width: 2, borderRadius: 1, backgroundColor: color.fg },
});
