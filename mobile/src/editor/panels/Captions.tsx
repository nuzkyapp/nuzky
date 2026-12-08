import { Image } from 'expo-image';
import { useRouter } from 'expo-router';
import { ChevronRight } from 'lucide-react-native';
import { useEffect, useEffectEvent, useState, type ReactNode } from 'react';
import { ActionSheetIOS, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { create } from 'zustand';

import { DownloadProgress, useSpeechDownload } from '../../components/SpeechDownload';
import { call, edit, latestJob, message, startJob, useEngine } from '../../engine';
import { choiceLabel, downloadSpeech, refreshModels, useModels } from '../../models';
import { useOnline, useSettings } from '../../settings';
import { color, font } from '../../theme';
import type { Clip, Project, Track } from '../../types';
import { Button, Progress, Toggle, megabytes } from '../../ui';
import { LockNote, PanelFrame, PanelHead, PanelTabs } from '../parts';
import { isCaptionTrack } from '../state';
import { ANIMATIONS, ANIMATION_US, canvasUnit, useLock, usePresets, useSamples, type CaptionPreset, type TextStyle } from '../styles';

/** Captions wait for a model download that started for them, also after their panel closed. */
const useAfterDownload = create<{ preset: string | null; epoch?: string }>(() => ({ preset: null }));

function makeCaptions(preset: string, cellular: boolean) {
  const { speechModel, exactTiming } = useSettings.getState();
  return startJob('captions', { model: speechModel, measureWords: exactTiming, preset }).catch(async (e) => {
    if (!String(e).includes('MODEL_MISSING')) throw e;
    await refreshModels();
    useAfterDownload.setState({ preset, epoch: useEngine.getState().snapshot?.sessionEpoch });
    await downloadSpeech(cellular);
  });
}

/** Makes captions after the model download they waited for, wherever the editor is then. */
export function useCaptionsAfterDownload() {
  const downloadId = useModels((s) => s.download);
  const download = useEngine((s) => (downloadId ? s.jobs[downloadId] : undefined));
  const { cellular } = useOnline();
  const downloadEnded = useEffectEvent(() => {
    const { preset, epoch } = useAfterDownload.getState();
    if (!download?.done || preset === null) return;
    useAfterDownload.setState({ preset: null });
    if (!download.error && epoch === useEngine.getState().snapshot?.sessionEpoch)
      makeCaptions(preset, cellular).catch((e) => useEngine.setState({ error: message(e) }));
  });
  useEffect(() => downloadEnded(), [download?.done]);
}

/** The engine's caption styles in the design's order: its four first, under the names it gives them. */
const FIRST: [string, string][] = [
  ['Yellow', 'Bold'],
  ['Box', 'Box'],
  ['Clean', 'Clean'],
  ['Karaoke', 'Karaoke'],
];

function ordered(presets: CaptionPreset[]) {
  const first = FIRST.flatMap(([name, label]) => presets.filter((p) => p.name === name).map((p) => ({ preset: p, label })));
  return [...first, ...presets.filter((p) => !FIRST.some(([name]) => name === p.name)).map((p) => ({ preset: p, label: p.name }))];
}

const lower = (c: string | null | undefined) => (c ?? '').toLowerCase();
const weight = (s: TextStyle) => s.fontWeight ?? (s.bold ? 700 : 400);

/**
 * Whether a caption in `style` has the look of `preset`, its font only when the preset brings one. Sizes do not count:
 * captions are sized for their canvas when they are made.
 */
function isLook(preset: CaptionPreset, style: TextStyle, clip: Clip) {
  const p = preset.style;
  return (
    lower(p.color) === lower(style.color) &&
    weight(p) === weight(style) &&
    p.strokeWidth > 0 === style.strokeWidth > 0 &&
    lower(p.highlight) === lower(style.highlight) &&
    lower(p.background) === lower(style.background) &&
    lower(p.keywords?.color) === lower(style.keywords?.color) &&
    (!p.fontFamily || p.fontFamily === style.fontFamily) &&
    (preset.animIn?.kind ?? null) === (clip.animIn?.kind ?? null)
  );
}

/** The patch that gives every caption `preset`'s look, keeping its own font and case when the preset has none. */
function lookPatch(preset: CaptionPreset, unit: number) {
  const s = preset.style;
  return {
    ...(s.fontFamily ? { fontFamily: s.fontFamily } : {}),
    ...(s.letterCase ? { letterCase: s.letterCase } : {}),
    fontSize: s.fontSize * unit,
    color: s.color,
    bold: s.bold,
    fontWeight: s.fontWeight ?? null,
    strokeWidth: s.strokeWidth * unit,
    strokeColor: s.strokeColor,
    background: s.background ?? null,
    highlight: s.highlight ?? null,
    keywords: s.keywords ?? null,
    shadow: s.shadow ?? null,
    letterSpacing: s.letterSpacing ?? 0,
    lineSpacing: s.lineSpacing ?? 0,
    align: s.align ?? 'center',
    boxRadius: s.boxRadius ?? 0.25,
  };
}

const animationLength = (clip: Clip) => Math.min(ANIMATION_US, Math.floor(clip.durationUs / 2));

/** Every caption's animation in `slot`, as edits of one step. */
const animate = (track: Track, slot: 'in' | 'out', kind: string | null) =>
  track.clips.map((c) => ({ type: 'setAnimation', clipId: c.id, slot, animation: kind ? { kind, durationUs: animationLength(c) } : null }));

const SIZES = [
  { label: 'Small', scale: 0.8 },
  { label: 'Medium', scale: 1 },
  { label: 'Large', scale: 1.2 },
  { label: 'Extra large', scale: 1.45 },
];

const PLACES = [
  { label: 'Top', y: -0.3 },
  { label: 'Middle', y: 0 },
  { label: 'Lower', y: 0.15 },
  { label: 'Bottom', y: 0.32 },
];

const CASES = [
  { id: 'none', label: 'As said' },
  { id: 'upper', label: 'CAPITALS' },
  { id: 'lower', label: 'lowercase' },
] as const;

const KEY_WORDS = [
  { id: null, label: 'Off' },
  { id: 'emphasis', label: 'Emphasis' },
  { id: 'first', label: 'First' },
  { id: 'last', label: 'Last' },
  { id: 'longest', label: 'Longest' },
] as const;

const KEYWORD_COLOR = '#ffd400';

/** Hermes has no `Intl.DisplayNames`, so the languages captions are most often in are named here. */
const LANGUAGES: Record<string, string> = {
  en: 'English',
  cs: 'Czech',
  sk: 'Slovak',
  de: 'German',
  es: 'Spanish',
  fr: 'French',
  it: 'Italian',
  pt: 'Portuguese',
  pl: 'Polish',
  nl: 'Dutch',
  uk: 'Ukrainian',
  ru: 'Russian',
  ja: 'Japanese',
  zh: 'Chinese',
};

const languageName = (code: string | undefined) => (!code || code === 'auto' ? undefined : (LANGUAGES[code] ?? code));

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

type Tab = 'style' | 'words' | 'position' | 'animation';

export function CaptionsTool({ project }: { project: Project }) {
  const router = useRouter();
  const settings = useSettings();
  const { cellular } = useOnline();
  const captionsJob = useEngine(latestJob('captions'));
  const download = useSpeechDownload();
  const lock = useLock();
  const presets = usePresets()?.captions ?? null;
  const [tab, setTab] = useState<Tab>('style');
  const [pending, setPending] = useState('Karaoke');
  const waiting = useAfterDownload((s) => s.preset);
  const track = project.tracks.find((t) => isCaptionTrack(t) && t.clips.length > 0) ?? null;
  const first = track?.clips.find((c) => c.content.type === 'text') ?? null;
  const style = first?.content.type === 'text' ? first.content.style : null;
  const transform = first?.content.type === 'text' ? first.content.transform : null;
  const unit = canvasUnit(project.canvas);
  const words =
    track?.clips.reduce((n, c) => n + (c.content.type === 'text' ? c.content.text.split(/\s+/).filter(Boolean).length : 0), 0) ?? 0;
  const running = captionsJob && !captionsJob.done ? captionsJob : null;
  const chooseModel = () => router.push({ pathname: '/captions-model', params: { from: 'Captions' } });

  if (download.running && waiting !== null) {
    return (
      <PanelFrame>
        <PanelHead title="Captions" detail="Getting the model" />
        <Text style={styles.waiting}>Captions start as soon as the model is here. It downloads once and then works offline.</Text>
        <View style={styles.card}>
          <View style={styles.cardRow}>
            <Text style={styles.cardTitle}>
              {download.label} · {megabytes(download.total)}
            </Text>
            <Pressable accessibilityRole="button" onPress={chooseModel} hitSlop={8}>
              <Text style={styles.link}>Change</Text>
            </Pressable>
          </View>
          <DownloadProgress />
        </View>
      </PanelFrame>
    );
  }

  const restyle = (patch: object) => track && edit([{ type: 'restyleTrack', trackId: track.id, style: patch }]).catch(fail);
  const place = (patch: object) => track && edit([{ type: 'restyleTrack', trackId: track.id, transform: patch }]).catch(fail);
  const pick = (preset: CaptionPreset) => {
    if (!track) return setPending(preset.name);
    edit([
      { type: 'restyleTrack', trackId: track.id, style: lookPatch(preset, unit) },
      ...animate(track, 'in', preset.animIn?.kind ?? null),
      ...animate(track, 'out', preset.animOut?.kind ?? null),
    ]).catch(fail);
  };
  const current = track && style && first ? (presets?.find((p) => isLook(p, style, first))?.name ?? null) : pending;
  const scale = transform?.scale ?? 1;
  const size = SIZES.reduce((a, b) => (Math.abs(b.scale - scale) < Math.abs(a.scale - scale) ? b : a));
  const chooseSize = () =>
    ActionSheetIOS.showActionSheetWithOptions(
      { title: 'Size', options: [...SIZES.map((s) => s.label), 'Cancel'], cancelButtonIndex: SIZES.length, userInterfaceStyle: 'dark' },
      (i) => SIZES[i] && place({ scale: SIZES[i].scale }),
    );
  const highlight = presets?.find((p) => p.name === current)?.style.highlight ?? '#ffe14d';
  const modelValue = `${choiceLabel(settings.speechModel)}${settings.exactTiming ? ' · word timing' : ''}`;
  const detail = track ? [languageName(captionsJob?.result?.language), `${words} words`].filter(Boolean).join(' · ') : undefined;

  return (
    <PanelFrame>
      <PanelHead title="Captions" detail={detail} />
      {track && (
        <PanelTabs
          tabs={[
            { id: 'style', label: 'Style' },
            { id: 'words', label: 'Words' },
            { id: 'position', label: 'Position' },
            { id: 'animation', label: 'Animation' },
          ]}
          value={tab}
          onChange={setTab}
          label="Captions"
        />
      )}
      <LockNote reason={lock} />
      <View pointerEvents={lock || running ? 'none' : 'auto'} style={[styles.body, lock && styles.off]}>
        {(tab === 'style' || !track) && (
          <>
            <StyleTiles presets={presets} current={current} onPick={pick} />
            <View style={styles.options}>
              {track && style && (
                <Option label="Highlight the spoken word">
                  <Toggle
                    label="Highlight the spoken word"
                    value={!!style.highlight}
                    onChange={(on) => restyle({ highlight: on ? highlight : null })}
                  />
                </Option>
              )}
              {track && <Option label="Size" value={size.label} onPress={chooseSize} />}
              <Option label="Model" value={modelValue} onPress={chooseModel} last />
            </View>
          </>
        )}
        {track && style && tab === 'words' && (
          <>
            <Chips label="Letters" items={CASES} current={style.letterCase ?? 'none'} onPick={(letterCase) => restyle({ letterCase })} />
            <Chips
              label="Key words"
              items={KEY_WORDS}
              current={style.keywords ? (style.keywords.pick ?? 'emphasis') : null}
              onPick={(keyPick) => restyle({ keywords: keyPick ? { color: style.keywords?.color ?? KEYWORD_COLOR, pick: keyPick } : null })}
            />
          </>
        )}
        {track && transform && tab === 'position' && (
          <Chips
            label="Place"
            items={PLACES.map((p) => ({ id: p.y as number | null, label: p.label }))}
            current={PLACES.find((p) => Math.abs(p.y - transform.y) < 0.01 && Math.abs(transform.x) < 0.01)?.y ?? null}
            onPick={(y) => y !== null && place({ x: 0, y })}
          />
        )}
        {track &&
          first &&
          tab === 'animation' &&
          (['in', 'out'] as const).map((slot) => (
            <Chips
              key={slot}
              label={slot === 'in' ? 'In' : 'Out'}
              items={[{ id: null, label: 'None' }, ...ANIMATIONS.map((a) => ({ id: a.kind as string | null, label: a.label }))]}
              current={(slot === 'in' ? first.animIn?.kind : first.animOut?.kind) ?? null}
              onPick={(kind) => edit(animate(track, slot, kind)).catch(fail)}
            />
          ))}
      </View>
      {!track &&
        (running ? (
          <View style={styles.running}>
            <Progress value={running.progress ?? 0} />
            <Text style={styles.phase}>{running.phase ?? 'Starting'}</Text>
            <Pressable accessibilityRole="button" onPress={() => call('cancel', { id: running.id })} hitSlop={8}>
              <Text style={styles.link}>Cancel</Text>
            </Pressable>
          </View>
        ) : (
          <Button label="Make captions" disabled={!!lock} onPress={() => makeCaptions(pending, cellular).catch(fail)} />
        ))}
      {captionsJob?.error && !captionsJob.cancelled && !running && <Text style={styles.error}>{message(captionsJob.error)}</Text>}
    </PanelFrame>
  );
}

function StyleTiles({
  presets,
  current,
  onPick,
}: {
  presets: CaptionPreset[] | null;
  current: string | null;
  onPick: (p: CaptionPreset) => void;
}) {
  const tiles = presets ? ordered(presets) : [];
  const samples = useSamples(
    tiles.length ? tiles.map(({ preset }) => [preset.style.highlight ? 'best ride' : 'best', preset.style]) : null,
    42,
    0,
  );
  return (
    <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.tiles}>
      {tiles.map(({ preset, label }, i) => {
        const on = preset.name === current;
        return (
          <Pressable
            key={preset.name}
            accessibilityRole="radio"
            accessibilityLabel={label}
            accessibilityState={{ selected: on }}
            onPress={() => onPick(preset)}
            style={styles.tile}>
            <View style={[styles.swatch, on && styles.swatchOn]}>
              {samples[i] && <Image source={{ uri: samples[i] }} cachePolicy="none" contentFit="contain" style={styles.sample} />}
            </View>
            <Text numberOfLines={1} style={[styles.tileLabel, on && { color: color.fg }]}>
              {label}
            </Text>
          </Pressable>
        );
      })}
    </ScrollView>
  );
}

function Option({
  label,
  value,
  onPress,
  children,
  last,
}: {
  label: string;
  value?: string;
  onPress?: () => void;
  children?: ReactNode;
  last?: boolean;
}) {
  const body = (
    <View style={[styles.option, !last && styles.optionLine]}>
      <Text style={styles.optionLabel}>{label}</Text>
      {children}
      {value !== undefined && (
        <View style={styles.value}>
          <Text style={styles.valueLabel}>{value}</Text>
          <ChevronRight size={14} color={color.muted} />
        </View>
      )}
    </View>
  );
  return onPress ? (
    <Pressable accessibilityRole="button" accessibilityLabel={label} onPress={onPress}>
      {body}
    </Pressable>
  ) : (
    body
  );
}

function Chips<T>({
  label,
  items,
  current,
  onPick,
}: {
  label: string;
  items: readonly { id: T; label: string }[];
  current: T | null;
  onPick: (id: T) => void;
}) {
  return (
    <View style={styles.chipRow}>
      <Text style={styles.chipsLabel}>{label}</Text>
      <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.chips}>
        {items.map((item) => {
          const on = item.id === current;
          return (
            <Pressable
              key={item.label}
              accessibilityRole="button"
              accessibilityState={{ selected: on }}
              onPress={() => onPick(item.id)}
              style={[styles.chip, on && styles.chipOn]}>
              <Text style={[styles.chipLabel, on && { color: color.accent }]}>{item.label}</Text>
            </Pressable>
          );
        })}
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  body: { gap: 12 },
  off: { opacity: 0.4 },
  waiting: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 20 },
  card: { backgroundColor: color.well, borderRadius: 12, padding: 14, gap: 12 },
  cardRow: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 8 },
  cardTitle: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 13 },
  link: { color: color.accent, fontFamily: font.medium, fontSize: 13 },
  tiles: { gap: 8 },
  tile: { width: 76, alignItems: 'center', gap: 6 },
  swatch: {
    alignSelf: 'stretch',
    height: 64,
    borderRadius: 10,
    borderWidth: 1.5,
    borderColor: color.hairline,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
    paddingHorizontal: 6,
  },
  swatchOn: { borderColor: color.accent },
  sample: { width: '100%', height: 26 },
  tileLabel: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  options: { backgroundColor: color.well, borderRadius: 12 },
  option: { height: 44, paddingHorizontal: 12, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  optionLine: { borderBottomWidth: 1, borderBottomColor: '#ffffff0d' },
  optionLabel: { color: color.fg, fontFamily: font.regular, fontSize: 13 },
  value: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  valueLabel: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  running: { flexDirection: 'row', alignItems: 'center', gap: 10, height: 44 },
  phase: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 12 },
  chipRow: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  chipsLabel: { width: 64, color: color.muted, fontFamily: font.medium, fontSize: 12 },
  chips: { gap: 8 },
  chip: { height: 32, paddingHorizontal: 14, borderRadius: 16, backgroundColor: color.raised, justifyContent: 'center' },
  chipOn: { backgroundColor: '#2997ff26' },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
});
