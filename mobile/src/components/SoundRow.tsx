import { Check, CloudDownload, Ellipsis, ExternalLink, FileX, Music2, Pause, Play, Plus, Replace, Square } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { ActivityIndicator, Linking, Pressable, StyleSheet, Text, View } from 'react-native';

import { formatDuration } from '../../../src/lib/time';
import type { Sound } from '../../../src/lib/types';
import type { Asset } from '../editor/panels/Media';
import { loadPeaks, usePeaks } from '../editor/panels/Waveform';
import { message, useEngine } from '../engine';
import { useRoom } from '../layout';
import { sayWhy } from '../Messages';
import { LARGE_TEXT, color, font, time } from '../theme';
import { BrandIcon } from './BrandIcons';

/** A row of the list: a sound of the library, or one the project has, played from its file. */
export type SoundItem = Pick<Sound, 'id' | 'title' | 'author' | 'durationUs' | 'license'> & {
  category?: string | null;
  /** What a built-in song feels like. */
  mood?: string | null;
  provider?: string;
  /** Its page at its source, where its licence can be checked. */
  url?: string;
  online?: boolean;
  asset?: Asset;
  missing?: boolean;
  /** Of a team: who added it, or how it stands, in place of the licence and the author. */
  byline?: string;
  /** Why it cannot be played or added here. */
  off?: string | null;
  /** It is a song a computer downloads from YouTube. */
  youtube?: boolean;
};

/** Sounds under this length show it in tenths of a second, as most effects would all say 0:01. */
const SHORT_US = 10e6;
export const lengthOf = (us: number) => (us < SHORT_US ? formatDuration(us) : time(Math.ceil(us / 1e6) * 1e6));

/** A sound with Play, who made it and its length; while it plays, a card with how far it is. */
export function SoundRow({
  row,
  action,
  playing,
  chosen,
  inProject,
  loading,
  progress,
  offline,
  lock,
  finding,
  adding,
  onPlay,
  onAdd,
  onFind,
  onMore,
}: {
  row: SoundItem;
  /** None where there is no video to add it to. */
  action: 'Add' | 'Replace' | null;
  playing: boolean;
  chosen: boolean;
  /** A sound of the library the project has already. */
  inProject: boolean;
  loading: boolean;
  progress: number;
  offline: boolean;
  lock: string | null;
  finding: boolean;
  /** How far its download is, -1 before it says, null while it is not being added. */
  adding: number | null;
  onPlay: () => void;
  onAdd: () => void;
  onFind: () => void;
  onMore?: () => void;
}) {
  const licence = row.license === 'by' ? 'CC BY' : row.license === 'cc0' ? 'CC0' : '';
  const mood = row.mood ? row.mood[0].toUpperCase() + row.mood.slice(1) : '';
  const { off = null } = row;
  const large = useRoom().fontScale >= LARGE_TEXT;
  const byline = row.byline !== undefined ? row.byline : row.missing ? 'Missing' : [mood, licence, row.author].filter(Boolean).join(' · ');
  const length = row.durationUs > 0 ? lengthOf(row.durationUs) : '';
  const Icon = action === 'Add' ? Plus : Replace;
  const { url } = row;
  const play = () => (off ? sayWhy(off) : onPlay());
  return (
    <View style={[styles.row, playing && styles.rowOn, offline && styles.dimmed]} pointerEvents={offline ? 'none' : 'auto'}>
      <View style={styles.top}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`${playing ? 'Stop' : 'Play'} ${row.title}`}
          accessibilityHint={off ?? undefined}
          accessibilityState={{ disabled: row.missing || !!off }}
          disabled={row.missing}
          onPress={play}
          hitSlop={4}
          style={[styles.play, playing && styles.playOn, !!off && styles.off]}>
          {off ? (
            row.youtube ? <Music2 size={16} color="#fff" /> : <CloudDownload size={16} color="#fff" />
          ) : row.missing ? (
            <FileX size={16} color={color.danger} />
          ) : loading ? (
            <ActivityIndicator size="small" color="#fff" />
          ) : playing ? (
            <Pause size={16} color="#fff" />
          ) : (
            <Play size={16} color="#fff" fill="#fff" />
          )}
        </Pressable>
        <Pressable accessibilityElementsHidden importantForAccessibility="no" onPress={play} style={styles.rowText}>
          <Text numberOfLines={large ? 2 : 1} style={[styles.rowTitle, !!off && styles.off]}>
            {row.title}
          </Text>
          {byline !== '' && (
            <View style={styles.by}>
              {row.youtube && (
                <View style={styles.mark}>
                  <BrandIcon name="youtube" size={13} color="#ff0000" />
                </View>
              )}
              <Text numberOfLines={large ? undefined : off ? 2 : 1} style={[styles.byline, row.missing && styles.lost]}>
                {byline}
              </Text>
            </View>
          )}
        </Pressable>
        {inProject && (
          <View accessible accessibilityLabel="In this project">
            <Check size={16} color={color.ok} strokeWidth={2.5} />
          </View>
        )}
        {length !== '' && !row.missing && <Text style={[styles.length, !!off && styles.off]}>{length}</Text>}
        {row.missing && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={`Find ${row.title}`}
            hitSlop={6}
            disabled={finding}
            onPress={onFind}
            style={styles.add}>
            {finding ? <ActivityIndicator size="small" color="#fff" /> : <Text style={styles.addLabel}>Find</Text>}
          </Pressable>
        )}
        {action && !row.missing && !off && (playing || chosen) && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={adding === null ? `${action} ${row.title}` : `Stop adding ${row.title}`}
            accessibilityHint={lock ?? undefined}
            accessibilityState={{ disabled: !!lock, busy: adding !== null }}
            hitSlop={6}
            onPress={onAdd}
            style={[styles.add, !!lock && styles.dimmed]}>
            {adding === null ? (
              <>
                <Icon size={14} color="#fff" />
                <Text style={styles.addLabel}>{action}</Text>
              </>
            ) : adding >= 0 ? (
              <>
                <Square size={10} color="#fff" fill="#fff" />
                <Text style={styles.addLabel}>{Math.round(adding * 100)}%</Text>
              </>
            ) : (
              <ActivityIndicator size="small" color="#fff" />
            )}
          </Pressable>
        )}
        {onMore && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={`More for ${row.title}`}
            hitSlop={10}
            onPress={onMore}
            style={styles.more}>
            <Ellipsis size={18} color={color.muted} />
          </Pressable>
        )}
      </View>
      {playing && <Playback row={row} progress={progress} />}
      {(playing || chosen) && row.online && !!url?.startsWith('https://') && (
        <Pressable
          accessibilityRole="link"
          accessibilityLabel={`${licence}, open ${row.title} at ${row.provider}`}
          hitSlop={{ top: 8, bottom: 8 }}
          onPress={() => Linking.openURL(url).catch((e) => useEngine.setState({ error: message(e) }))}
          style={styles.page}>
          <Text style={styles.pageText}>{`${licence} at ${row.provider}`}</Text>
          <ExternalLink size={12} color={color.accent} />
        </Pressable>
      )}
    </View>
  );
}

const BAR = 3;
const PITCH = 5.4;
const WAVE = 28;

function Playback({ row, progress }: { row: SoundItem; progress: number }) {
  const [width, setWidth] = useState(0);
  const { id, path } = row.asset ?? {};
  const peaks = usePeaks((s) => (path ? s[path]?.fine : undefined));
  useEffect(() => {
    if (id && path) loadPeaks(id, path);
  }, [id, path]);
  const bars = Math.floor((width + PITCH - BAR) / PITCH);
  const level = (i: number) => {
    if (!peaks?.length) return 0;
    const from = Math.floor((i / bars) * peaks.length);
    const to = Math.max(from + 1, Math.floor(((i + 1) / bars) * peaks.length));
    let loudest = 0;
    for (let k = from; k < to && k < peaks.length; k++) loudest = Math.max(loudest, peaks[k]);
    return Math.sqrt(loudest / 255);
  };
  return (
    <View style={styles.playback}>
      <View style={styles.wave} onLayout={(e) => setWidth(e.nativeEvent.layout.width)}>
        {peaks?.length ? (
          <View style={styles.bars}>
            {Array.from({ length: Math.max(0, bars) }, (_, i) => (
              <View
                key={i}
                style={[
                  styles.bar,
                  { height: Math.max(3, level(i) * 24), backgroundColor: (i + 0.5) / bars <= progress ? color.accent : '#ffffff40' },
                ]}
              />
            ))}
          </View>
        ) : (
          <View style={styles.track}>
            <View style={[styles.trackPlayed, { width: `${progress * 100}%` }]} />
          </View>
        )}
        {width > 0 && <View style={[styles.position, { left: Math.min(width - 2, progress * width) }]} />}
      </View>
      <View style={styles.times}>
        <Text style={styles.elapsed}>
          {row.durationUs < SHORT_US ? formatDuration(progress * row.durationUs) : time(progress * row.durationUs)}
        </Text>
        <Text style={styles.total}>{lengthOf(row.durationUs)}</Text>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  row: { borderRadius: 16, paddingVertical: 10, paddingHorizontal: 8, gap: 8 },
  rowOn: { backgroundColor: '#ffffff12' },
  top: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  dimmed: { opacity: 0.35 },
  play: { width: 36, height: 36, borderRadius: 18, backgroundColor: '#ffffff14', alignItems: 'center', justifyContent: 'center' },
  playOn: { backgroundColor: color.accentStrong },
  rowText: { flex: 1, gap: 2 },
  rowTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  by: { flexDirection: 'row', alignItems: 'flex-start', gap: 5 },
  mark: { marginTop: 1 },
  off: { opacity: 0.4 },
  byline: { flexShrink: 1, color: color.muted, fontFamily: font.regular, fontSize: 12 },
  lost: { color: color.danger },
  more: { width: 28, height: 32, alignItems: 'center', justifyContent: 'center' },
  page: { minHeight: 28, flexDirection: 'row', alignItems: 'center', alignSelf: 'flex-start', gap: 4, paddingLeft: 48 },
  pageText: { color: color.accent, fontFamily: font.medium, fontSize: 12 },
  length: { color: color.fg, fontFamily: font.medium, fontSize: 13, fontVariant: ['tabular-nums'] },
  add: {
    height: 32,
    minWidth: 72,
    borderRadius: 16,
    paddingHorizontal: 14,
    backgroundColor: color.accentStrong,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    gap: 4,
  },
  addLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 13, fontVariant: ['tabular-nums'] },
  playback: { gap: 8 },
  wave: { height: WAVE, justifyContent: 'center' },
  bars: { height: WAVE, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  bar: { width: BAR, borderRadius: 1.5 },
  track: { height: 4, borderRadius: 2, backgroundColor: '#ffffff40', overflow: 'hidden' },
  trackPlayed: { height: 4, backgroundColor: color.accent },
  position: { position: 'absolute', top: -2, width: 2, height: 32, borderRadius: 1, backgroundColor: '#fff' },
  times: { flexDirection: 'row', justifyContent: 'space-between' },
  elapsed: { color: color.muted, fontFamily: font.medium, fontSize: 11, fontVariant: ['tabular-nums'] },
  total: { color: color.subtle, fontFamily: font.medium, fontSize: 11, fontVariant: ['tabular-nums'] },
});
