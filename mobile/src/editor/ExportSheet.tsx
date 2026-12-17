import { Camera, MessageCircle, Music2, Share, X, SquarePlay } from 'lucide-react-native';
import { useRef } from 'react';
import { Image, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Glass } from '../Glass';
import type { Job, Project } from '../types';
import type { Target } from './ExportDone';
import { QUALITIES, useExportEstimate, type Quality } from './exportQuality';
import { color, font, gallery, liquidGlass, time } from '../theme';

export const RESOLUTIONS = [
  { label: '720p', side: 720 },
  { label: '1080p', side: 1080 },
  { label: '4K', side: 2160 },
];
export const FRAME_RATES = [24, 30, 60];

type Props = {
  project: Project;
  durationUs: number;
  thumb?: string;
  side: number;
  fps: number;
  quality: Quality;
  job: Job | null;
  saving: boolean;
  bottom: number;
  onSide: (side: number) => void;
  onFps: (fps: number) => void;
  onQuality: (quality: Quality) => void;
  onExport: (post?: Target) => void;
  onCancel: () => void;
  onClose: () => void;
};

export function outputSize(project: Project, side: number): [number, number] {
  const { width, height } = project.canvas;
  const k = side / Math.min(width, height);
  const even = (v: number) => Math.round(v * k) & ~1;
  return [even(width), even(height)];
}

export function format(project: Project): string {
  const { width, height } = project.canvas;
  const d = (a: number, b: number): number => (b ? d(b, a % b) : a);
  return `${width / d(width, height)}:${height / d(width, height)}`;
}

export function ExportSheet(p: Props) {
  const window = useWindowDimensions();
  const insets = useSafeAreaInsets();
  const aspect = p.project.canvas.width / p.project.canvas.height;
  const thumbSize = aspect > 1 ? { width: 128, height: 128 / aspect } : { width: 128 * aspect, height: 128 };
  const estimate = useExportEstimate(p.side, p.fps, p.durationUs);
  const running = (p.job && !p.job.done) || p.saving ? (p.job ?? { id: '', kind: 'export' }) : null;
  const percent = p.saving ? 100 : Math.round((running?.progress ?? 0) * 100);
  const left = useTimeLeft(running?.id ?? null, running?.progress ?? 0);
  const width = Math.min(window.width - (liquidGlass ? 16 : 0), 440);
  const segments = <T,>(items: { label: string; value: T }[], value: T, choose: (v: T) => void) => (
    <View style={[styles.segments, running && { opacity: 0.5 }]}>
      {items.map((item) => (
        <Pressable
          key={item.label}
          disabled={!!running}
          onPress={() => choose(item.value)}
          style={[styles.segment, item.value === value && { backgroundColor: color.raised }]}>
          <Text style={[styles.segmentLabel, item.value === value && styles.segmentOn]}>{item.label}</Text>
        </Pressable>
      ))}
    </View>
  );

  const content = (
    <View style={[styles.sheet, { width, paddingBottom: p.bottom }]}>
      <View style={styles.grabber} />
      <View style={styles.previewRow}>
        {p.thumb ? <Image source={{ uri: p.thumb }} style={[styles.thumb, thumbSize]} /> : <View style={[styles.thumb, thumbSize]} />}
        <View style={styles.info}>
          <Text numberOfLines={2} style={styles.title}>
            {p.project.name}
          </Text>
          <Text style={styles.meta}>
            {time(p.durationUs)} · {format(p.project)}
          </Text>
        </View>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Close"
          hitSlop={6}
          disabled={!!running}
          onPress={p.onClose}
          style={[styles.close, running && { opacity: 0.4 }]}>
          <X size={16} color={color.fg} />
        </Pressable>
      </View>
      <View style={styles.group}>
        <Text style={styles.groupLabel}>Resolution</Text>
        {segments(
          RESOLUTIONS.map((r) => ({ label: r.label, value: r.side })),
          p.side,
          p.onSide,
        )}
      </View>
      <View style={styles.group}>
        <Text style={styles.groupLabel}>Frame rate</Text>
        {segments(
          FRAME_RATES.map((fps) => ({ label: String(fps), value: fps })),
          p.fps,
          p.onFps,
        )}
      </View>
      <View style={styles.group}>
        <Text style={styles.groupLabel}>Quality</Text>
        {segments(QUALITIES, p.quality, p.onQuality)}
      </View>
      <Text style={[styles.estimate, running && { opacity: 0.5 }]}>
        {estimate ? `About ${Math.round(estimate.bytes[p.quality] / 1_048_576)} MB · ${estimate.codec} · AAC` : ' '}
      </Text>
      {running ? (
        <View style={styles.progressRow}>
          <View style={styles.progress}>
            <View style={[styles.progressFill, { width: `${percent}%` }]} />
            <Text style={styles.progressLabel}>{p.saving ? `Saving to ${gallery}` : left ? `Exporting · ${left}` : 'Exporting'}</Text>
            <Text style={[styles.progressLabel, { fontFamily: font.bold }]}>{percent}%</Text>
          </View>
          <Pressable disabled={p.saving || !running.id} onPress={p.onCancel} style={styles.cancel}>
            <Text style={styles.progressLabel}>Cancel</Text>
          </Pressable>
        </View>
      ) : (
        <Pressable onPress={() => p.onExport()} style={styles.save}>
          <Text style={styles.progressLabel}>Save to {gallery}</Text>
        </Pressable>
      )}
      {p.job?.error && !p.job.cancelled && <Text style={styles.error}>{p.job.error}</Text>}
      <View style={[styles.targets, running && { opacity: 0.4 }]} pointerEvents={running ? 'none' : 'auto'}>
        <Tile icon={<Music2 size={22} color="#fff" />} fill="#000" label="TikTok" onPress={() => p.onExport('tiktok')} />
        <Tile icon={<Camera size={22} color="#fff" />} fill="#c13584" label="Instagram" onPress={() => p.onExport('instagram')} />
        <Tile icon={<SquarePlay size={22} color="#fff" />} fill="#ff0033" label="Shorts" onPress={() => p.onExport('shorts')} />
        <Tile
          icon={<MessageCircle size={22} color="#fff" fill="#fff" />}
          fill={color.ok}
          label="Messages"
          onPress={() => p.onExport('messages')}
        />
        <Tile icon={<Share size={22} color="#fff" />} fill={color.raised} label="More" onPress={() => p.onExport('more')} />
      </View>
    </View>
  );

  return (
    <View style={StyleSheet.absoluteFill}>
      <Pressable style={styles.scrim} onPress={running ? undefined : p.onClose} />
      {liquidGlass ? (
        <Glass radius={40} fill style={[styles.glass, { maxHeight: window.height - insets.top - 16 }]}>
          <ScrollView bounces={false}>{content}</ScrollView>
        </Glass>
      ) : (
        <View style={[styles.solid, { maxHeight: window.height - insets.top }]}>
          <ScrollView bounces={false}>{content}</ScrollView>
        </View>
      )}
    </View>
  );
}

/** How long the job `id` still takes at the pace it has kept so far, once that pace says something. */
function useTimeLeft(id: string | null, progress: number): string | null {
  const started = useRef<{ id: string | null; at: number }>({ id: null, at: 0 });
  if (started.current.id !== id) started.current = { id, at: Date.now() };
  const elapsed = (Date.now() - started.current.at) / 1000;
  if (!id || progress < 0.03 || elapsed < 3) return null;
  const seconds = (elapsed * (1 - progress)) / progress;
  return seconds < 60 ? `about ${Math.max(5, Math.round(seconds / 5) * 5)} s left` : `about ${Math.round(seconds / 60)} min left`;
}

function Tile({ icon, fill, label, onPress }: { icon: React.ReactNode; fill: string; label: string; onPress: () => void }) {
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={`Export and post to ${label}`} onPress={onPress} style={styles.target}>
      <View style={[styles.targetIcon, { backgroundColor: fill }]}>{icon}</View>
      <Text numberOfLines={1} style={styles.targetLabel}>
        {label}
      </Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  scrim: { ...StyleSheet.absoluteFill, backgroundColor: '#000000a6' },
  glass: { position: 'absolute', left: 8, right: 8, bottom: 8, maxWidth: 440, alignSelf: 'center' },
  solid: {
    position: 'absolute',
    left: 0,
    right: 0,
    bottom: 0,
    maxWidth: 440,
    alignSelf: 'center',
    backgroundColor: color.panel,
    borderTopLeftRadius: 24,
    borderTopRightRadius: 24,
    borderWidth: 1,
    borderColor: color.hairline,
  },
  sheet: { paddingTop: 8, paddingHorizontal: 16, gap: 16 },
  grabber: { alignSelf: 'center', width: 36, height: 5, borderRadius: 3, backgroundColor: '#ffffff33' },
  previewRow: { flexDirection: 'row', alignItems: 'center', gap: 14 },
  thumb: { borderRadius: 10, backgroundColor: color.raised },
  info: { flex: 1, minWidth: 0, gap: 4 },
  title: { color: color.fg, fontFamily: font.bold, fontSize: 20 },
  meta: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  close: { width: 32, height: 32, borderRadius: 16, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  group: { gap: 8 },
  groupLabel: { color: color.muted, fontFamily: font.semibold, fontSize: 13 },
  segments: {
    height: 38,
    flexDirection: 'row',
    gap: 3,
    padding: 3,
    borderRadius: 12,
    backgroundColor: liquidGlass ? '#00000059' : color.well,
  },
  segment: { flex: 1, flexBasis: 0, borderRadius: 9, alignItems: 'center', justifyContent: 'center' },
  segmentLabel: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  segmentOn: { color: color.fg, fontFamily: font.semibold },
  estimate: { marginTop: -8, color: color.muted, fontFamily: font.regular, fontSize: 13 },
  progressRow: { flexDirection: 'row', gap: 10 },
  progress: {
    flex: 1,
    height: 52,
    borderRadius: 26,
    overflow: 'hidden',
    backgroundColor: color.raised,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    paddingHorizontal: 20,
  },
  progressFill: { position: 'absolute', left: 0, top: 0, bottom: 0, backgroundColor: color.accentStrong },
  progressLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 15 },
  cancel: { height: 52, borderRadius: 26, paddingHorizontal: 18, backgroundColor: color.raised, justifyContent: 'center' },
  save: { height: 52, borderRadius: 26, backgroundColor: color.accentStrong, alignItems: 'center', justifyContent: 'center' },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 12 },
  targets: { flexDirection: 'row', justifyContent: 'space-around' },
  target: { minWidth: 64, alignItems: 'center', gap: 6 },
  targetIcon: {
    width: 52,
    height: 52,
    borderRadius: 26,
    borderWidth: 1,
    borderColor: '#ffffff1f',
    alignItems: 'center',
    justifyContent: 'center',
  },
  targetLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
});
