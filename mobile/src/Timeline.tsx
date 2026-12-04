import { Image as ImageIcon, Music, Plus, Type } from 'lucide-react-native';
import { useEffect, useRef } from 'react';
import { Image, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions, type ScrollViewInstance } from 'react-native';

import type { Project } from './types';
import { color, font, time } from './theme';

export const PX_PER_SECOND = 30;
const TILE = 44;

type Props = {
  project: Project | null;
  tUs: number;
  playing: boolean;
  thumbs: string[];
  bottomInset: number;
  onSeek: (tUs: number) => void;
  onScrubbing: (scrubbing: boolean) => void;
  onAdd?: () => void;
};

export function Timeline({ project, tUs, playing, thumbs, bottomInset, onSeek, onScrubbing, onAdd }: Props) {
  const { width } = useWindowDimensions();
  const half = width / 2;
  const scroll = useRef<ScrollViewInstance>(null);
  const dragging = useRef(false);
  const durationUs = project ? Math.max(0, ...project.tracks.flatMap((t) => t.clips.map((c) => c.startUs + c.durationUs))) : 0;
  const x = (us: number) => half + (us / 1e6) * PX_PER_SECOND;
  const contentWidth = x(durationUs) + half;

  useEffect(() => {
    if (!dragging.current) scroll.current?.scrollTo({ x: (tUs / 1e6) * PX_PER_SECOND, animated: false });
  }, [tUs]);

  const scrub = (offset: number) => onSeek(Math.round((Math.max(0, offset) / PX_PER_SECOND) * 1e6));
  const captions = project?.tracks.filter((t) => t.kind === 'text').flatMap((t) => t.clips) ?? [];
  const videos = project?.tracks.find((t) => t.kind === 'video')?.clips ?? [];
  const seconds = Array.from({ length: Math.floor(durationUs / 2e6) + 1 }, (_, i) => i * 2);

  return (
    <View style={styles.timeline}>
      <ScrollView
        ref={scroll}
        horizontal
        showsHorizontalScrollIndicator={false}
        scrollEventThrottle={16}
        contentContainerStyle={{ width: contentWidth, paddingBottom: bottomInset }}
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
        <View>
          <View style={styles.ruler}>
            {seconds.map((s) => (
              <Text key={s} style={[styles.tick, { left: x(s * 1e6) - 4 }]}>
                {time(s * 1e6)}
              </Text>
            ))}
          </View>
          <View style={styles.lane22}>
            {captions.map((clip) => (
              <View key={clip.id} style={[styles.clip, styles.caption, { left: x(clip.startUs), width: (clip.durationUs / 1e6) * PX_PER_SECOND - 3 }]}>
                {(clip.durationUs / 1e6) * PX_PER_SECOND > 34 && (
                  <Text numberOfLines={1} style={styles.clipLabel}>
                    {clip.content.text}
                  </Text>
                )}
              </View>
            ))}
          </View>
          <View style={styles.videoLane}>
            {project && (
              <View style={[styles.cover, { left: x(0) - 52 - 24 }]}>
                <ImageIcon size={16} color={color.muted} />
                <Text style={styles.coverLabel}>Cover</Text>
              </View>
            )}
            {videos.map((clip) => {
              const w = (clip.durationUs / 1e6) * PX_PER_SECOND;
              const tiles = Math.max(1, Math.ceil(w / TILE));
              return (
                <View key={clip.id} style={[styles.videoClip, { left: x(clip.startUs), width: w - 2 }]}>
                  {Array.from({ length: tiles }, (_, i) => {
                    const thumb = thumbs[Math.min(thumbs.length - 1, Math.floor((i / tiles) * thumbs.length))];
                    return thumb ? (
                      <Image key={i} source={{ uri: thumb }} style={styles.tile} />
                    ) : (
                      <View key={i} style={[styles.tile, { backgroundColor: color.video }]} />
                    );
                  })}
                </View>
              );
            })}
            {onAdd && (
              <Pressable accessibilityLabel="Choose a video" onPress={onAdd} style={[styles.add, { left: half - 18 }]}>
                <Plus size={20} color="#000" />
              </Pressable>
            )}
          </View>
          {project && (
            <>
              <Ghost left={x(0)} icon={<Music size={11} color={color.muted} />} label="Add sound" />
              <Ghost left={x(0)} icon={<Type size={11} color={color.muted} />} label="Add text" />
            </>
          )}
        </View>
      </ScrollView>
      <View pointerEvents="none" style={[styles.playhead, { left: half - 1, bottom: bottomInset, opacity: project ? 1 : 0.4 }]} />
    </View>
  );
}

function Ghost({ left, icon, label }: { left: number; icon: React.ReactNode; label: string }) {
  return (
    <View style={styles.lane24}>
      <View style={[styles.ghost, { left }]}>
        {icon}
        <Text style={styles.ghostLabel}>{label}</Text>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  timeline: { flex: 1, backgroundColor: color.well, paddingTop: 10 },
  ruler: { height: 16, marginBottom: 6 },
  tick: { position: 'absolute', color: '#6e6e75', fontFamily: font.regular, fontSize: 11 },
  lane22: { height: 22, marginBottom: 6 },
  lane24: { height: 24, marginBottom: 6 },
  videoLane: { height: 56, marginBottom: 6, justifyContent: 'center' },
  clip: { position: 'absolute', top: 0, bottom: 0, borderRadius: 5, paddingHorizontal: 6, justifyContent: 'center' },
  caption: { backgroundColor: color.captions },
  clipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
  cover: {
    position: 'absolute',
    width: 52,
    height: 52,
    borderRadius: 8,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
    gap: 2,
  },
  coverLabel: { color: color.muted, fontFamily: font.regular, fontSize: 10 },
  videoClip: { position: 'absolute', top: 0, bottom: 0, flexDirection: 'row', borderRadius: 6, overflow: 'hidden' },
  tile: { width: TILE, height: 56 },
  add: {
    position: 'absolute',
    width: 36,
    height: 36,
    borderRadius: 8,
    backgroundColor: color.fg,
    alignItems: 'center',
    justifyContent: 'center',
  },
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
  playhead: { position: 'absolute', top: 4, bottom: 0, width: 2, borderRadius: 1, backgroundColor: color.fg },
});
