import { Paths } from 'expo-file-system';
import { ArrowUpFromLine, ChevronLeft, Images } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { Image, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { call, message, useEngine } from '../engine';
import { Glass } from '../Glass';
import { useSettings } from '../settings';
import type { Job, Project } from '../types';
import { Button, GlassButton, Group, NavBar, Row, Segmented } from '../ui';
import { QUALITIES, useExportEstimate, type Quality } from './exportQuality';
import { mainClips } from './state';
import { color, font, gallery, time } from '../theme';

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
  onSide: (side: number) => void;
  onFps: (fps: number) => void;
  onQuality: (quality: Quality) => void;
  onExport: () => void;
  onCancel: () => void;
  onClose: () => void;
};

export function outputSize(project: Project, side: number): [number, number] {
  const { width, height } = project.canvas;
  const k = side / Math.min(width, height);
  const even = (v: number) => Math.max(1, Math.round((v * k) / 2)) * 2;
  return [even(width), even(height)];
}

export function format(project: Project): string {
  const { width, height } = project.canvas;
  const d = (a: number, b: number): number => (b ? d(b, a % b) : a);
  return `${width / d(width, height)}:${height / d(width, height)}`;
}

export function fileSize(bytes: number, decimals = 0): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(bytes >= 1e10 ? 0 : 1)} GB`;
  return `${(bytes / 1e6).toFixed(decimals)} MB`;
}

export function fit(aspect: number, width: number, height: number) {
  const w = Math.max(0, Math.min(width, height * aspect));
  return { width: w, height: w / aspect };
}

function freeSpace(): number | null {
  try {
    return Paths.availableDiskSpace;
  } catch {
    return null;
  }
}

export function ExportSheet(p: Props) {
  const window = useWindowDimensions();
  const insets = useSafeAreaInsets();
  const saveToAlbum = useSettings((s) => s.saveToAlbum);
  const sideways = window.width > window.height;
  const [box, setBox] = useState<{ width: number; height: number } | null>(null);
  const [frame, setFrame] = useState<string | null>(null);
  const [free] = useState(freeSpace);
  const aspect = p.project.canvas.width / p.project.canvas.height;
  const estimate = useExportEstimate(p.side, p.fps, p.durationUs);
  const running = (p.job && !p.job.done) || p.saving ? (p.job ?? { id: '', kind: 'export' }) : null;
  const percent = p.saving ? 100 : Math.round((running?.progress ?? 0) * 100);
  const left = useTimeLeft(running?.id ?? null, running?.progress ?? 0);
  const clips = mainClips(p.project).length;
  const card = box && fit(aspect, Math.min(box.width - 32, 358), Math.min(box.height - 76, 356));
  const picture = frame ?? p.thumb;

  const { width: canvasWidth, height: canvasHeight } = p.project.canvas;
  useEffect(() => {
    let alive = true;
    const k = 1080 / Math.max(canvasWidth, canvasHeight);
    const tUs = Math.max(0, Math.min(useEngine.getState().transport.tUs, p.durationUs - 100_000));
    const size = { width: Math.round(canvasWidth * k) & ~1, height: Math.round(canvasHeight * k) & ~1 };
    call<string>('frame', { tUs: Math.round(tUs), ...size })
      .then((path) => alive && setFrame(`file://${path}`))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [canvasWidth, canvasHeight, p.durationUs]);

  const back = <GlassButton Icon={ChevronLeft} label="Back to editor" disabled={!!running} onPress={p.onClose} />;

  const stage = (
    <View style={styles.stage} onLayout={(e) => setBox(e.nativeEvent.layout)}>
      {card && card.height > 0 && (
        <View style={[styles.card, card]}>
          <View style={styles.cardInside}>
            {picture && <Image source={{ uri: picture }} resizeMode="cover" style={StyleSheet.absoluteFill} />}
            <Glass radius={10} tint="#00000066" shadow={false}>
              <Text style={styles.duration}>{time(p.durationUs)}</Text>
            </Glass>
          </View>
          <View pointerEvents="none" style={styles.cardRim} />
        </View>
      )}
      <View style={styles.meta}>
        <Text numberOfLines={1} style={styles.name}>
          {p.project.name}
        </Text>
        <Text style={styles.facts}>
          {format(p.project)} · {time(p.durationUs)} · {clips} {clips === 1 ? 'clip' : 'clips'}
        </Text>
      </View>
    </View>
  );

  const settings = (
    <View style={styles.settings}>
      <Group>
        <Row
          label="Resolution"
          style={styles.setting}
          right={
            <Segmented
              label="Resolution"
              options={RESOLUTIONS.map((r) => ({ value: r.side, label: r.label }))}
              value={p.side}
              onChange={p.onSide}
              disabled={!!running}
            />
          }
        />
        <Row
          label="Frame rate"
          style={styles.setting}
          right={
            <Segmented
              label="Frame rate"
              options={FRAME_RATES.map((fps) => ({ value: fps, label: String(fps) }))}
              value={p.fps}
              onChange={p.onFps}
              disabled={!!running}
            />
          }
        />
        <Row
          label="Quality"
          style={styles.setting}
          right={<Segmented label="Quality" options={QUALITIES} value={p.quality} onChange={p.onQuality} disabled={!!running} />}
        />
      </Group>
      <View style={[styles.estimate, running && styles.dimmed]}>
        <View style={styles.size}>
          <Text style={styles.sizeLabel}>{estimate ? `About ${fileSize(estimate.bytes[p.quality])}` : ' '}</Text>
          {estimate && <Text style={styles.codec}>{estimate.codec} · AAC</Text>}
        </View>
        {free !== null && <Text style={styles.free}>{fileSize(free)} free</Text>}
      </View>
    </View>
  );

  const footer = (
    <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, 16) }]}>
      {running ? (
        <View style={styles.progressRow}>
          <View style={styles.progress}>
            <View style={[styles.progressFill, { width: `${percent}%` }]} />
            <Text numberOfLines={1} style={styles.progressLabel}>
              {p.saving ? `Saving to ${gallery}` : left ? `Exporting · ${left}` : 'Exporting'}
            </Text>
            <Text style={styles.progressLabel}>{percent}%</Text>
          </View>
          <Pressable accessibilityRole="button" disabled={p.saving || !running.id} onPress={p.onCancel} style={styles.cancel}>
            <Text style={styles.cancelLabel}>Cancel</Text>
          </Pressable>
        </View>
      ) : (
        <Button
          label={saveToAlbum ? `Export to ${gallery}` : 'Export'}
          Icon={saveToAlbum ? Images : ArrowUpFromLine}
          onPress={p.onExport}
        />
      )}
      {running && !p.saving && p.job?.staysOpen && <Text style={styles.stay}>Keep Nuzky open until the export finishes.</Text>}
      {p.job?.error && !p.job.cancelled && <Text style={styles.error}>{message(p.job.error)}</Text>}
    </View>
  );

  return (
    <View
      accessibilityViewIsModal
      style={[StyleSheet.absoluteFill, styles.screen, { paddingTop: insets.top, paddingLeft: insets.left, paddingRight: insets.right }]}>
      <NavBar left={back} title="Export" style={styles.nav} />
      {sideways ? (
        <View style={styles.sideways}>
          {stage}
          <ScrollView style={styles.side} contentContainerStyle={styles.sideContent}>
            {settings}
            {footer}
          </ScrollView>
        </View>
      ) : (
        <>
          {stage}
          {settings}
          {footer}
        </>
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

const styles = StyleSheet.create({
  screen: { backgroundColor: color.bg },
  nav: { height: 48, paddingTop: 4 },
  stage: { flex: 1, paddingTop: 8, paddingBottom: 16, gap: 12, alignItems: 'center', justifyContent: 'center' },
  card: { borderRadius: 20, backgroundColor: color.raised, boxShadow: '0px 16px 40px #00000099' },
  cardInside: { flex: 1, borderRadius: 20, overflow: 'hidden', padding: 10, justifyContent: 'flex-end', alignItems: 'flex-start' },
  cardRim: { ...StyleSheet.absoluteFill, borderRadius: 20, borderWidth: 1, borderColor: '#ffffff1a' },
  duration: {
    paddingVertical: 4,
    paddingHorizontal: 8,
    color: '#fff',
    fontFamily: font.semibold,
    fontSize: 12,
    letterSpacing: 0.2,
    fontVariant: ['tabular-nums'],
  },
  meta: { alignItems: 'center', gap: 2, paddingHorizontal: 16 },
  name: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  facts: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  settings: { paddingHorizontal: 16, paddingBottom: 12, gap: 16 },
  setting: { paddingRight: 8 },
  estimate: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', paddingHorizontal: 4 },
  dimmed: { opacity: 0.5 },
  size: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  sizeLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15, fontVariant: ['tabular-nums'] },
  codec: { color: color.subtle, fontFamily: font.regular, fontSize: 13 },
  free: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  footer: { paddingTop: 4, paddingHorizontal: 16, gap: 10 },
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
    gap: 12,
    paddingHorizontal: 20,
  },
  progressFill: { position: 'absolute', left: 0, top: 0, bottom: 0, backgroundColor: color.accentStrong },
  progressLabel: { flexShrink: 1, color: '#fff', fontFamily: font.semibold, fontSize: 16, fontVariant: ['tabular-nums'] },
  cancel: { height: 52, borderRadius: 26, paddingHorizontal: 20, backgroundColor: color.raised, justifyContent: 'center' },
  cancelLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 16 },
  stay: { color: color.muted, fontFamily: font.regular, fontSize: 13, textAlign: 'center' },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, textAlign: 'center' },
  sideways: { flex: 1, flexDirection: 'row' },
  side: { width: 390, flexGrow: 0 },
  sideContent: { paddingTop: 8 },
});
