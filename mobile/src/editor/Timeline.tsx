import { router } from 'expo-router';
import { Image as ImageIcon, Music, Type } from 'lucide-react-native';
import { useEffect, useRef } from 'react';
import { Image, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions, type ScrollViewInstance } from 'react-native';

import type { Clip, Project, Track } from '../types';
import { color, font, time } from '../theme';
import { MAIN_TRACK, TEXT_EDIT, clipKind, displayTracks, openPanel, projectDuration, select, useEditor, type ClipKind } from './state';

export const PX_PER_SECOND = 30;
const TILE = 44;
const HEIGHT: Record<ClipKind, number> = { caption: 22, text: 24, overlay: 30, video: 56, audio: 26 };
const FILL: Record<ClipKind, string> = {
  caption: color.captions,
  text: color.text,
  overlay: '#43468e',
  video: color.video,
  audio: color.sound,
};

type Props = {
  project: Project;
  tUs: number;
  thumbs: string[];
  bottomInset: number;
  onSeek: (tUs: number) => void;
  onScrubbing: (scrubbing: boolean) => void;
};

export function Timeline({ project, tUs, thumbs, bottomInset, onSeek, onScrubbing }: Props) {
  const { width } = useWindowDimensions();
  const half = width / 2;
  const scroll = useRef<ScrollViewInstance>(null);
  const dragging = useRef(false);
  const selection = useEditor((s) => s.selection);
  const durationUs = projectDuration(project);
  const x = (us: number) => half + (us / 1e6) * PX_PER_SECOND;
  const tracks = displayTracks(project);
  const seconds = Array.from({ length: Math.floor(durationUs / 2e6) + 1 }, (_, i) => i * 2);
  const hasAudio = tracks.some((t) => t.kind === 'audio');
  const hasText = tracks.some((t) => t.kind === 'text' && clipKind(t) === 'text');

  useEffect(() => {
    if (!dragging.current) scroll.current?.scrollTo({ x: (tUs / 1e6) * PX_PER_SECOND, animated: false });
  }, [tUs]);

  const scrub = (offset: number) => onSeek(Math.round((Math.max(0, offset) / PX_PER_SECOND) * 1e6));

  return (
    <View style={styles.timeline}>
      <ScrollView
        ref={scroll}
        horizontal
        showsHorizontalScrollIndicator={false}
        scrollEventThrottle={16}
        contentContainerStyle={{ width: x(durationUs) + half, paddingBottom: bottomInset }}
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
          <View style={styles.ruler}>
            {seconds.map((s) => (
              <Text key={s} style={[styles.tick, { left: x(s * 1e6) - 4 }]}>
                {time(s * 1e6)}
              </Text>
            ))}
          </View>
          {tracks.map((track) => (
            <Lane
              key={track.id}
              track={track}
              project={project}
              x={x}
              thumbs={thumbs}
              selectedClip={selection?.trackId === track.id ? selection.clipId : null}
            />
          ))}
          {!hasAudio && <Ghost left={x(0)} icon={<Music size={11} color={color.muted} />} label="Add sound" />}
          {!hasText && <Ghost left={x(0)} icon={<Type size={11} color={color.muted} />} label="Add text" />}
        </Pressable>
      </ScrollView>
      <View pointerEvents="none" style={[styles.playhead, { left: half - 1, bottom: bottomInset }]} />
    </View>
  );
}

function Lane({
  track,
  project,
  x,
  thumbs,
  selectedClip,
}: {
  track: Track;
  project: Project;
  x: (us: number) => number;
  thumbs: string[];
  selectedClip: string | null;
}) {
  const kind = clipKind(track);
  const name = (clip: Clip) => {
    if (clip.content.type === 'text') return clip.content.text;
    if (clip.content.type !== 'media') return '';
    const assetId = clip.content.assetId;
    return (
      project.assets
        .find((a) => a.id === assetId)
        ?.path.split('/')
        .pop() ?? ''
    );
  };
  return (
    <View style={[styles.lane, { height: HEIGHT[kind] }]}>
      {track.id === MAIN_TRACK && (
        <Pressable accessibilityRole="button" accessibilityLabel="Cover" onPress={() => router.push('/cover')} style={[styles.cover, { left: x(0) - 52 - 24 }]}>
          <ImageIcon size={16} color={color.muted} />
          <Text style={styles.coverLabel}>Cover</Text>
        </Pressable>
      )}
      {track.clips.map((clip) => (
        <ClipView
          key={clip.id}
          clip={clip}
          kind={kind}
          label={name(clip)}
          left={x(clip.startUs)}
          thumbs={kind === 'video' ? thumbs : []}
          selected={clip.id === selectedClip}
          onPress={() => {
            select({ trackId: track.id, clipId: clip.id });
            if (kind === 'text') openPanel(TEXT_EDIT);
          }}
        />
      ))}
    </View>
  );
}

function ClipView({
  clip,
  kind,
  label,
  left,
  thumbs,
  selected,
  onPress,
}: {
  clip: Clip;
  kind: ClipKind;
  label: string;
  left: number;
  thumbs: string[];
  selected: boolean;
  onPress: () => void;
}) {
  const w = Math.max(4, (clip.durationUs / 1e6) * PX_PER_SECOND - 2);
  const tiles = Math.max(1, Math.ceil(w / TILE));
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${kind === 'video' ? 'Video clip' : kind === 'audio' ? 'Sound' : kind === 'caption' ? 'Caption' : kind === 'text' ? 'Text' : 'Overlay'}${label ? `, ${label}` : ''}`}
      accessibilityState={{ selected }}
      onPress={onPress}
      style={[
        styles.clip,
        { left, width: w, backgroundColor: FILL[kind], borderRadius: kind === 'video' ? 6 : 5 },
        selected && styles.selected,
      ]}>
      {kind === 'video' &&
        Array.from({ length: tiles }, (_, i) => {
          const thumb = thumbs[Math.min(thumbs.length - 1, Math.floor((i / tiles) * thumbs.length))];
          return thumb ? <Image key={i} source={{ uri: thumb }} style={styles.tile} /> : null;
        })}
      {kind !== 'video' && w > 34 && label !== '' && (
        <Text numberOfLines={1} style={styles.clipLabel}>
          {label}
        </Text>
      )}
    </Pressable>
  );
}

function Ghost({ left, icon, label }: { left: number; icon: React.ReactNode; label: string }) {
  return (
    <View style={[styles.lane, { height: 24 }]}>
      <View style={[styles.ghost, { left }]}>
        {icon}
        <Text style={styles.ghostLabel}>{label}</Text>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  timeline: { flex: 1, backgroundColor: color.well, paddingTop: 10 },
  content: { flex: 1 },
  ruler: { height: 16, marginBottom: 6 },
  tick: { position: 'absolute', color: '#6e6e75', fontFamily: font.regular, fontSize: 11 },
  lane: { marginBottom: 6 },
  clip: { position: 'absolute', top: 0, bottom: 0, overflow: 'hidden', flexDirection: 'row', alignItems: 'center', paddingHorizontal: 0 },
  selected: { borderColor: color.fg, borderTopWidth: 2, borderBottomWidth: 2, borderLeftWidth: 10, borderRightWidth: 10 },
  clipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11, paddingHorizontal: 6 },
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
