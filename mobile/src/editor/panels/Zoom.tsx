import { Check, ZoomIn } from 'lucide-react-native';
import { useState } from 'react';
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { acceptSnapshot, call, edit, message, useEngine } from '../../engine';
import { color, font, time } from '../../theme';
import type { Project, Snapshot } from '../../types';
import { mainClips, useLock } from '../state';
import { ToolPanel } from '../ToolPanel';
import { PAUSE_US, type TranscriptView } from './Edit';

type Suggested = { from: number; to: number; startUs: number; endUs: number; text: string; scale: number };
type Suggestions = { key: string; epoch?: string; zooms: Suggested[] };

const SCALES = [1.1, 1.25, 1.5];
/** How far a punch-in reaches into the silence after the sentence's last word, as the suggested ones do. */
const EDGE_US = 150_000;

const label = (scale: number) => `${scale.toFixed(2).replace(/0$/, '')}×`;
const playhead = () => Math.round(useEngine.getState().transport.tUs);
const epoch = () => useEngine.getState().snapshot?.sessionEpoch;

/** Where the sentence at `atUs` ends, a little after its last word, or null without words there. */
async function sentenceEnd(atUs: number) {
  const view = await call<TranscriptView>('transcript', { pauseUs: PAUSE_US });
  const last = view.words.filter((w) => w.endUs > atUs).find((w) => /[.!?…]["'”»]?$/.test(w.text));
  return last ? last.endUs + EDGE_US : null;
}

/** Zooms the main video in by `scale` from the playhead to the end of its sentence, or of its clip. */
async function punchIn(project: Project, scale: number) {
  const at = playhead();
  const clip = mainClips(project).find((c) => at >= c.startUs && at < c.startUs + c.durationUs);
  if (!clip) throw new Error('Move the playhead over the main video to zoom in there.');
  if (clip.keyframes.length > 0) throw new Error('This clip moves with keyframes. Select it and pinch the preview to zoom.');
  const clipEnd = clip.startUs + clip.durationUs;
  const end = Math.min(clipEnd, (await sentenceEnd(at).catch(() => null)) ?? clipEnd);
  await edit([{ type: 'zoomRanges', ranges: [{ startUs: at, endUs: end, scale }] }]);
  return `Zoomed in ${label(scale)} until ${end === clipEnd ? 'the cut' : 'the end of the sentence'}`;
}

export function ZoomTool({ project }: { project: Project }) {
  const lock = useLock();
  const [scale, setScale] = useState(1.25);
  const [found, setFound] = useState<Suggestions | null>(null);
  const [skipped, setSkipped] = useState<number[]>([]);
  const [busy, setBusy] = useState<'punch' | 'suggest' | 'apply' | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const run = (id: NonNullable<typeof busy>, work: () => Promise<string | void>) => async () => {
    if (lock && id !== 'suggest') return useEngine.setState({ error: lock });
    setBusy(id);
    try {
      setSaid((await work()) || null);
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setBusy(null);
    }
  };
  const suggest = async () => {
    const asked = epoch();
    const next = await call<Suggestions>('suggestZooms');
    if (asked !== epoch()) return;
    if (next.zooms.length === 0) return 'No sentence stands out enough for a zoom';
    setSkipped([]);
    setFound({ ...next, epoch: asked });
  };
  const chosen = found?.zooms.filter((_, i) => !skipped.includes(i)) ?? [];
  const apply = async () => {
    if (!found || found.epoch !== epoch()) return setFound(null);
    const done = await call<{ snapshot: Snapshot; changed: boolean; skipped: number }>('applyZooms', {
      key: found.key,
      zooms: chosen.map(({ from, to, scale }) => ({ from, to, scale })),
      epoch: found.epoch,
    });
    acceptSnapshot(done.snapshot);
    setFound(null);
    if (!done.changed) return 'Nothing zoomed: those clips have keyframes';
    return `${chosen.length} zoomed${done.skipped ? ` · ${done.skipped} kept keyframes` : ''}`;
  };
  const seek = (tUs: number) => {
    useEngine.setState((s) => ({ transport: { ...s.transport, tUs } }));
    call('seek', { tUs }).catch(() => {});
  };

  if (found) {
    const n = chosen.length;
    return (
      <ToolPanel title="Suggested zooms" detail={`${n} of ${found.zooms.length}`} dock onClose={() => setFound(null)}>
        <ScrollView style={styles.list} contentContainerStyle={styles.listItems}>
          {found.zooms.map((zoom, i) => {
            const on = !skipped.includes(i);
            return (
              <View key={zoom.from} style={styles.row}>
                <Pressable
                  accessibilityRole="checkbox"
                  accessibilityLabel={zoom.text}
                  accessibilityState={{ checked: on }}
                  hitSlop={8}
                  onPress={() => setSkipped((s) => (on ? [...s, i] : s.filter((j) => j !== i)))}
                  style={[styles.check, on && styles.checkOn]}>
                  {on && <Check size={14} color="#000" strokeWidth={3} />}
                </Pressable>
                <Pressable accessibilityRole="button" accessibilityHint="Shows this sentence" onPress={() => seek(zoom.startUs)} style={styles.sentence}>
                  <Text numberOfLines={2} style={[styles.text, !on && styles.textOff]}>
                    {zoom.text}
                  </Text>
                  <Text style={styles.meta}>
                    {time(zoom.startUs)} · {label(zoom.scale)}
                  </Text>
                </Pressable>
              </View>
            );
          })}
        </ScrollView>
        <View style={styles.buttons}>
          <Pressable accessibilityRole="button" onPress={() => setFound(null)} style={styles.secondary}>
            <Text style={styles.secondaryLabel}>Dismiss</Text>
          </Pressable>
          <Pressable
            accessibilityRole="button"
            accessibilityState={{ disabled: n === 0 || !!lock || !!busy }}
            disabled={n === 0 || !!busy}
            onPress={run('apply', apply)}
            style={[styles.primary, (n === 0 || lock) && styles.off]}>
            {busy === 'apply' ? (
              <ActivityIndicator color="#fff" />
            ) : (
              <Text style={styles.primaryLabel}>{n === 0 ? 'Pick a sentence' : `Apply ${n} ${n === 1 ? 'zoom' : 'zooms'}`}</Text>
            )}
          </Pressable>
        </View>
      </ToolPanel>
    );
  }

  return (
    <ToolPanel title="Zoom" detail={said ?? undefined} dock>
      <View style={styles.punch}>
        <View accessibilityRole="radiogroup" accessibilityLabel="How far" style={styles.scales}>
          {SCALES.map((s) => (
            <Pressable
              key={s}
              accessibilityRole="radio"
              accessibilityState={{ selected: s === scale }}
              onPress={() => setScale(s)}
              style={[styles.chip, s === scale && styles.chipOn]}>
              <Text style={[styles.chipLabel, s === scale && styles.chipLabelOn]}>{label(s)}</Text>
            </Pressable>
          ))}
        </View>
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ disabled: !!lock || !!busy }}
          disabled={!!busy}
          onPress={run('punch', () => punchIn(project, scale))}
          style={[styles.primary, styles.punchButton, lock && styles.off]}>
          {busy === 'punch' ? <ActivityIndicator color="#fff" /> : <Text style={styles.primaryLabel}>Zoom in here</Text>}
        </Pressable>
      </View>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ disabled: !!busy }}
        disabled={!!busy}
        onPress={run('suggest', suggest)}
        style={styles.suggest}>
        {busy === 'suggest' ? <ActivityIndicator color={color.fg} /> : <ZoomIn size={18} color={color.accent} />}
        <Text style={styles.suggestLabel}>{busy === 'suggest' ? 'Finding sentences…' : 'Suggest zooms'}</Text>
      </Pressable>
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  punch: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  scales: { flex: 1, flexDirection: 'row', gap: 6 },
  chip: { flex: 1, height: 40, borderRadius: 20, borderWidth: 1, borderColor: '#ffffff24', alignItems: 'center', justifyContent: 'center' },
  chipOn: { backgroundColor: color.fg, borderColor: color.fg },
  chipLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 13, fontVariant: ['tabular-nums'] },
  chipLabelOn: { color: '#000' },
  punchButton: { flex: 0, paddingHorizontal: 16 },
  suggest: {
    height: 44,
    borderRadius: 22,
    backgroundColor: color.raised,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    gap: 8,
  },
  suggestLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
  list: { maxHeight: 220 },
  listItems: { gap: 4 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12, paddingVertical: 6 },
  check: { width: 24, height: 24, borderRadius: 12, borderWidth: 1.5, borderColor: color.muted, alignItems: 'center', justifyContent: 'center' },
  checkOn: { backgroundColor: color.fg, borderColor: color.fg },
  sentence: { flex: 1, gap: 2 },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 14 },
  textOff: { color: color.muted },
  meta: { color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  buttons: { flexDirection: 'row', gap: 10 },
  secondary: { height: 44, borderRadius: 22, paddingHorizontal: 18, backgroundColor: color.raised, justifyContent: 'center' },
  secondaryLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
  primary: { flex: 1, height: 44, borderRadius: 22, backgroundColor: color.accentStrong, alignItems: 'center', justifyContent: 'center' },
  primaryLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 14 },
  off: { opacity: 0.4 },
});
