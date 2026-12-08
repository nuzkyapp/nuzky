import { Check, ChevronRight } from 'lucide-react-native';
import { ActionSheetIOS, Pressable, StyleSheet, Switch, Text, View } from 'react-native';

import { Glass } from '../Glass';
import type { Job, SpeechModels } from '../types';
import { color, font, liquidGlass } from '../theme';

export const PRESETS = [
  { name: 'Yellow', label: 'Bold', sample: 'BEST', style: { color: '#ffd60a', fontFamily: font.extrabold } },
  { name: 'Box', label: 'Box', sample: 'best', style: { color: '#fff', fontFamily: font.bold }, box: true },
  { name: 'Clean', label: 'Clean', sample: 'best', style: { color: '#fff', fontFamily: font.semibold } },
  { name: 'Karaoke', label: 'Karaoke', sample: 'best', style: { color: color.ok, fontFamily: font.extrabold }, then: 'ride' },
];

type Props = {
  models: SpeechModels | null;
  model: string;
  exactTimes: boolean;
  preset: string;
  words: number;
  language?: string;
  job: Job | null;
  bottom: number;
  onModel: (id: string) => void;
  onExactTimes: (on: boolean) => void;
  onPreset: (name: string) => void;
  onMake: () => void;
  onCancel: () => void;
  onClose: () => void;
};

const mb = (bytes: number) => `${Math.round(bytes / 1_048_576)} MB`;

export function CaptionsPanel(p: Props) {
  const chosen = p.models?.models.find((m) => m.id === p.model);
  const missing = p.models
    ? [chosen, p.models.voiceDetector, p.exactTimes ? p.models.wordTiming : null].filter((m) => m && !m.installed)
    : [];
  const download = missing.reduce((sum, m) => sum + (m?.bytes ?? 0), 0);
  const running = p.job && !p.job.done ? p.job : null;
  const chooseModel = () =>
    ActionSheetIOS.showActionSheetWithOptions(
      {
        title: 'Speech model',
        options: [...(p.models?.models ?? []).map((m) => `${m.label}${m.installed ? '' : ` · ${mb(m.bytes)}`}`), 'Cancel'],
        cancelButtonIndex: p.models?.models.length ?? 0,
        userInterfaceStyle: 'dark',
      },
      (index) => {
        const id = p.models?.models[index]?.id;
        if (id) p.onModel(id);
      },
    );

  const content = (
    <View style={styles.content}>
      <View style={styles.header}>
        <Text style={styles.title}>Captions</Text>
        <Text style={styles.meta}>{[p.language, p.words ? `${p.words} words` : ''].filter(Boolean).join(' · ')}</Text>
        <Pressable accessibilityLabel="Done" onPress={p.onClose} style={styles.done}>
          <Check size={16} color="#000" />
        </Pressable>
      </View>
      <View style={styles.tabs}>
        {['Style', 'Words', 'Position', 'Animation'].map((tab) => (
          <View key={tab} style={[styles.tab, tab === 'Style' ? styles.tabOn : { opacity: 0.4 }]}>
            <Text style={[styles.tabLabel, tab === 'Style' && styles.tabLabelOn]}>{tab}</Text>
          </View>
        ))}
      </View>
      <View style={styles.presets}>
        {PRESETS.map((preset) => {
          const on = preset.name === p.preset;
          return (
            <Pressable key={preset.name} onPress={() => p.onPreset(preset.name)} style={styles.preset}>
              <View style={[styles.swatch, { borderColor: on ? color.accent : color.hairline }]}>
                <View style={[styles.sampleBox, preset.box && { backgroundColor: '#000000cc' }]}>
                  <Text style={[styles.sample, preset.style]}>{preset.sample}</Text>
                  {preset.then && <Text style={[styles.sample, { color: '#fff', fontFamily: font.extrabold }]}>{preset.then}</Text>}
                </View>
              </View>
              <Text style={[styles.presetLabel, on && { color: color.fg }]}>{preset.label}</Text>
            </Pressable>
          );
        })}
      </View>
      <View style={styles.options}>
        <Pressable disabled={!!running} onPress={chooseModel} style={[styles.row, running && { opacity: 0.5 }]}>
          <Text style={styles.rowLabel}>Speech model</Text>
          <View style={styles.value}>
            <Text style={styles.valueLabel}>{chosen?.label ?? p.model}</Text>
            <ChevronRight size={14} color={color.muted} />
          </View>
        </Pressable>
        <View style={[styles.row, styles.rowLast]}>
          <Text style={styles.rowLabel}>Exact word times</Text>
          <Switch disabled={!!running} value={p.exactTimes} onValueChange={p.onExactTimes} trackColor={{ true: color.ok }} />
        </View>
      </View>
      {running ? (
        <View style={styles.actionRow}>
          <View style={styles.progress}>
            <View style={[styles.progressFill, { width: `${Math.round((running.progress ?? 0) * 100)}%` }]} />
            <Text style={styles.progressLabel}>{running.phase ?? 'Starting'}</Text>
            <Text style={styles.progressLabel}>{Math.round((running.progress ?? 0) * 100)}%</Text>
          </View>
          <Pressable disabled={!running.id} onPress={p.onCancel} style={styles.cancel}>
            <Text style={styles.actionLabel}>Cancel</Text>
          </Pressable>
        </View>
      ) : (
        <Pressable onPress={p.onMake} style={styles.make}>
          <Text style={styles.actionLabel}>
            {download > 0 ? `Download and make captions · ${mb(download)}` : p.words ? 'Make captions again' : 'Make captions'}
          </Text>
        </Pressable>
      )}
      {p.job?.error && !p.job.cancelled && <Text style={styles.error}>{p.job.error}</Text>}
    </View>
  );

  if (liquidGlass) {
    return (
      <Glass radius={28} fill style={[styles.floating, { bottom: p.bottom }]}>
        {content}
      </Glass>
    );
  }
  return <View style={[styles.solid, { paddingBottom: p.bottom }]}>{content}</View>;
}

const styles = StyleSheet.create({
  floating: { position: 'absolute', left: 12, right: 12 },
  solid: { backgroundColor: color.panel, borderTopColor: color.hairline, borderTopWidth: 1 },
  content: { paddingTop: 16, paddingHorizontal: 18, paddingBottom: 14, gap: 14 },
  header: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  meta: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 12 },
  done: { width: 30, height: 30, borderRadius: 15, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  tabs: { height: 32, flexDirection: 'row', backgroundColor: color.well, borderRadius: 9, padding: 2, gap: 2 },
  tab: { flex: 1, borderRadius: 7, alignItems: 'center', justifyContent: 'center' },
  tabOn: { backgroundColor: color.raised },
  tabLabel: { color: color.muted, fontFamily: font.medium, fontSize: 12 },
  tabLabelOn: { color: color.fg, fontFamily: font.semibold },
  presets: { flexDirection: 'row', gap: 8 },
  preset: { flex: 1, alignItems: 'center', gap: 6 },
  swatch: {
    alignSelf: 'stretch',
    height: 64,
    borderRadius: 10,
    borderWidth: 1.5,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  sampleBox: { flexDirection: 'row', gap: 3, borderRadius: 4, paddingVertical: 2, paddingHorizontal: 5 },
  sample: { fontSize: 14 },
  presetLabel: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  options: { backgroundColor: color.well, borderRadius: 12 },
  row: {
    height: 44,
    paddingHorizontal: 12,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    borderBottomWidth: 1,
    borderBottomColor: '#ffffff0d',
  },
  rowLast: { borderBottomWidth: 0 },
  rowLabel: { color: color.fg, fontFamily: font.regular, fontSize: 13 },
  value: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  valueLabel: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  make: { height: 44, borderRadius: 22, backgroundColor: color.accentStrong, alignItems: 'center', justifyContent: 'center' },
  actionRow: { flexDirection: 'row', gap: 10 },
  progress: {
    flex: 1,
    height: 44,
    borderRadius: 22,
    backgroundColor: color.raised,
    overflow: 'hidden',
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    paddingHorizontal: 18,
  },
  progressFill: { position: 'absolute', left: 0, top: 0, bottom: 0, backgroundColor: color.accentStrong },
  progressLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 14 },
  cancel: { height: 44, borderRadius: 22, paddingHorizontal: 18, backgroundColor: color.raised, justifyContent: 'center' },
  actionLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 15 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 12 },
});
