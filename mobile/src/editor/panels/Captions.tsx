import { Image } from 'expo-image';
import { useRouter } from 'expo-router';
import { ChevronRight, Type } from 'lucide-react-native';
import { useEffect, useEffectEvent, useState, type ReactNode } from 'react';
import { Alert, Pressable, StyleSheet, Text, View } from 'react-native';
import { create } from 'zustand';

import { prompt } from '../../ActionSheet';
import { DownloadProgress, useSpeechDownload } from '../../components/SpeechDownload';
import { call, edit, latestJob, message, startJob, useEngine } from '../../engine';
import { choiceLabel, downloadSpeech, refreshModels, useModels } from '../../models';
import { useOnline, useSettings } from '../../settings';
import { color, font } from '../../theme';
import type { Clip, Project, Track } from '../../types';
import { Button, Progress, megabytes } from '../../ui';
import { Chip, ChipRow, LockNote, PanelFrame, PanelHead, PanelTabs, SideRow, SliderRow } from '../parts';
import { isCaptionTrack, useEditorWidth } from '../state';
import { ANIMATIONS, ANIMATION_US, canvasUnit, useLock, usePresets, useSamples, type CaptionPreset, type TextStyle } from '../styles';
import type { ItemTool } from '../tools';
import { COLORS, Fonts } from './TextEdit';

/**
 * What captions are made in: a style by its name, or the look of the captions they replace, and the most words in
 * one caption, 0 for whole phrases.
 */
type CaptionRequest = { preset: string; look?: CaptionPreset; maxWords: number };

/** Captions wait for a model download that started for them, also after their panel closed. */
const useAfterDownload = create<{ request: CaptionRequest | null; epoch?: string }>(() => ({ request: null }));

function makeCaptions(request: CaptionRequest, cellular: boolean) {
  const { speechModel, exactTiming } = useSettings.getState();
  return startJob('captions', { model: speechModel, measureWords: exactTiming, ...request }).catch(async (e) => {
    if (!String(e).includes('MODEL_MISSING')) throw e;
    await refreshModels();
    useAfterDownload.setState({ request, epoch: useEngine.getState().snapshot?.sessionEpoch });
    await downloadSpeech(cellular);
  });
}

/** Makes captions after the model download they waited for, wherever the editor is then. */
export function useCaptionsAfterDownload() {
  const downloadId = useModels((s) => s.download);
  const download = useEngine((s) => (downloadId ? s.jobs[downloadId] : undefined));
  const { cellular } = useOnline();
  const downloadEnded = useEffectEvent(() => {
    const { request, epoch } = useAfterDownload.getState();
    if (!download?.done || request === null) return;
    useAfterDownload.setState({ request: null });
    if (!download.error && epoch === useEngine.getState().snapshot?.sessionEpoch)
      makeCaptions(request, cellular).catch((e) => useEngine.setState({ error: message(e) }));
  });
  useEffect(() => downloadEnded(), [download?.done]);
}

/** The engine's caption styles in the design's order: its four first, under the names it gives them. */
const FIRST: [string, string][] = [
  ['Pop art', 'Pop'],
  ['Box', 'Box'],
  ['Karaoke', 'Karaoke'],
  ['Clean', 'Clean'],
];

/** The spoken word's colours the Style tab offers; the chosen one again turns the highlight off. */
const HIGHLIGHTS = ['#ffffff', '#ffd60a', '#30d158', '#ff6482', '#64d2ff'];

const SAMPLE = 'the takeoff';
const TILE_GAP = 8;
const NEAR = 120;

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

/** Words per caption as the desktop's Generate offers them; 0 is whole phrases. */
const PER_CAPTION = [
  { id: 1, label: '1' },
  { id: 2, label: '2' },
  { id: 3, label: '3' },
  { id: 0, label: 'Phrases' },
];

const BOX = '#000000b3';

const wordCount = (clip: Clip) => (clip.content.type === 'text' ? clip.content.text.split(/\s+/).filter(Boolean).length : 0);

/** A selected caption's words, changed as one undo step. */
export const CAPTION_TOOLS: ItemTool[] = [
  {
    id: 'captionText',
    label: 'Edit',
    Icon: Type,
    kinds: ['caption'],
    run: ({ clip }) =>
      new Promise<void>((resolve, reject) => {
        const text = clip.content.type === 'text' ? clip.content.text : '';
        prompt(
          'Edit caption',
          undefined,
          [
            { text: 'Cancel', style: 'cancel', onPress: () => resolve() },
            {
              text: 'Save',
              isPreferred: true,
              onPress: (typed?: string) => {
                const next = typed?.trim();
                if (!next || next === text) return resolve();
                edit([{ type: 'updateClip', clipId: clip.id, text: next }]).then(() => resolve(), reject);
              },
            },
          ],
          text,
        );
      }),
  },
];

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

type Tab = 'style' | 'text' | 'words' | 'position' | 'animation';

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
  const [perCaption, setPerCaption] = useState(2);
  const waiting = useAfterDownload((s) => s.request);
  const track = project.tracks.find((t) => isCaptionTrack(t) && t.clips.length > 0) ?? null;
  const first = track?.clips.find((c) => c.content.type === 'text') ?? null;
  const style = first?.content.type === 'text' ? first.content.style : null;
  const transform = first?.content.type === 'text' ? first.content.transform : null;
  const unit = canvasUnit(project.canvas);
  const words = track?.clips.reduce((n, c) => n + wordCount(c), 0) ?? 0;
  const most = track ? Math.max(0, ...track.clips.map(wordCount)) : 0;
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
  const regroup = (maxWords: number) => {
    if (!style || !first || maxWords === (most <= 3 ? most : 0)) return;
    const again = () =>
      makeCaptions(
        {
          preset: current ?? pending,
          look: { name: 'Custom', style, animIn: first.animIn ?? null, animOut: first.animOut ?? null },
          maxWords,
        },
        cellular,
      ).catch(fail);
    Alert.alert('Make the captions again?', 'Captions you changed by hand go back to what was said.', [
      { text: 'Cancel', style: 'cancel' },
      { text: 'Make again', onPress: again },
    ]);
  };
  const modelValue = `${choiceLabel(settings.speechModel)}${settings.exactTiming ? ' · word timing' : ''}`;
  const detail = track ? `${words} words · ${choiceLabel(settings.speechModel)} model` : undefined;
  const captionY = transform?.y ?? PLACES[3].y;

  return (
    <PanelFrame>
      <PanelHead title="Captions" detail={detail} />
      {track && (
        <PanelTabs
          tabs={[
            { id: 'style', label: 'Style' },
            { id: 'text', label: 'Text' },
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
            <StyleTiles project={project} captionY={captionY} presets={presets} current={current} onPick={pick} />
            {track && style && <Highlight value={style.highlight ?? null} onPick={(c) => restyle({ highlight: c })} />}
            {!track && (
              <View style={styles.options}>
                <Option label="Recognition" value={modelValue} onPress={chooseModel} last />
              </View>
            )}
            {!track && <ChipRow label="Words" items={PER_CAPTION} current={perCaption} onPick={setPerCaption} />}
          </>
        )}
        {track && style && tab === 'text' && (
          <>
            <Fonts style={style} onPick={(fontFamily) => restyle({ fontFamily })} />
            <Swatches label="Color" value={style.color} onPick={(c) => c && restyle({ color: c })} />
            <SliderRow
              label="Outline"
              value={Math.round(style.strokeWidth / unit)}
              min={0}
              max={20}
              onDone={(v, key) => edit([{ type: 'restyleTrack', trackId: track.id, style: { strokeWidth: v * unit } }], key).catch(fail)}
            />
            {style.strokeWidth > 0 && (
              <Swatches label="Outline color" value={style.strokeColor} onPick={(c) => c && restyle({ strokeColor: c })} />
            )}
            <Swatches
              label="Box"
              value={style.background?.slice(0, 7) ?? null}
              none
              onPick={(c) => restyle({ background: c && c + (style.background ?? BOX).slice(7) })}
            />
          </>
        )}
        {track && style && tab === 'words' && (
          <>
            <ChipRow label="Words" items={PER_CAPTION} current={most <= 3 ? most : 0} onPick={regroup} />
            <ChipRow label="Letters" items={CASES} current={style.letterCase ?? 'none'} onPick={(letterCase) => restyle({ letterCase })} />
            <ChipRow
              label="Key words"
              items={KEY_WORDS}
              current={style.keywords ? (style.keywords.pick ?? 'emphasis') : null}
              onPick={(keyPick) => restyle({ keywords: keyPick ? { color: style.keywords?.color ?? KEYWORD_COLOR, pick: keyPick } : null })}
            />
          </>
        )}
        {track && transform && tab === 'position' && (
          <>
            <ChipRow
              label="Place"
              items={PLACES.map((p) => ({ id: p.y as number | null, label: p.label }))}
              current={PLACES.find((p) => Math.abs(p.y - transform.y) < 0.01 && Math.abs(transform.x) < 0.01)?.y ?? null}
              onPick={(y) => y !== null && place({ x: 0, y })}
            />
            <ChipRow
              label="Size"
              items={SIZES.map((s) => ({ id: s.scale, label: s.label }))}
              current={size.scale}
              onPick={(scale) => place({ scale })}
            />
          </>
        )}
        {track &&
          first &&
          tab === 'animation' &&
          (['in', 'out'] as const).map((slot) => (
            <ChipRow
              key={slot}
              label={slot === 'in' ? 'In' : 'Out'}
              items={[{ id: null, label: 'None' }, ...ANIMATIONS.map((a) => ({ id: a.kind as string | null, label: a.label }))]}
              current={(slot === 'in' ? first.animIn?.kind : first.animOut?.kind) ?? null}
              onPick={(kind) => edit(animate(track, slot, kind)).catch(fail)}
            />
          ))}
      </View>
      {running ? (
        <View style={styles.running}>
          <Progress value={running.progress ?? 0} />
          <Text style={styles.phase}>{running.phase ?? 'Starting'}</Text>
          <Pressable accessibilityRole="button" onPress={() => call('cancel', { id: running.id })} hitSlop={8}>
            <Text style={styles.link}>Cancel</Text>
          </Pressable>
        </View>
      ) : (
        !track && (
          <Button
            label="Make captions"
            disabled={!!lock}
            onPress={() => makeCaptions({ preset: pending, maxWords: perCaption }, cellular).catch(fail)}
          />
        )
      )}
      {captionsJob?.error && !captionsJob.cancelled && !running && <Text style={styles.error}>{message(captionsJob.error)}</Text>}
    </PanelFrame>
  );
}

/** The four styles fill the row and the others follow it, each drawn by the engine over the frame under the playhead. */
function StyleTiles({
  project,
  captionY,
  presets,
  current,
  onPick,
}: {
  project: Project;
  captionY: number;
  presets: CaptionPreset[] | null;
  current: string | null;
  onPick: (p: CaptionPreset) => void;
}) {
  const width = useEditorWidth();
  const tiles = presets ? ordered(presets) : [];
  const samples = useSamples(tiles.length ? tiles.map(({ preset }) => [SAMPLE, preset.style]) : null, 42, 1);
  const frame = useFrame(project);
  const tile = Math.floor((width - 24 - 2 * 14 - 3 * TILE_GAP) / 4);
  return (
    <SideRow inset={14}>
      {(reveal) =>
        tiles.map(({ preset, label }, i) => {
          const on = preset.name === current;
          return (
            <Pressable
              key={preset.name}
              accessibilityRole="radio"
              accessibilityLabel={label}
              accessibilityState={{ selected: on }}
              onPress={() => onPick(preset)}
              onLayout={on ? reveal : undefined}
              style={[styles.tile, { width: tile }]}>
              <View style={styles.swatch}>
                {frame && (
                  <Image
                    source={{ uri: frame }}
                    cachePolicy="none"
                    contentFit="cover"
                    contentPosition={{ left: '50%', top: `${Math.round(Math.min(1, Math.max(0, 0.5 + captionY)) * 100)}%` }}
                    style={StyleSheet.absoluteFill}
                  />
                )}
                {samples[i] && <Image source={{ uri: samples[i] }} cachePolicy="none" contentFit="contain" style={styles.sample} />}
                <View pointerEvents="none" style={[styles.tileEdge, on && styles.tileEdgeOn]} />
              </View>
              <Text numberOfLines={1} style={[styles.tileLabel, on && styles.tileLabelOn]}>
                {label}
              </Text>
            </Pressable>
          );
        })
      }
    </SideRow>
  );
}

/** The picture under the playhead without texts and captions, for the style tiles; drawn again once the playhead rests. */
function useFrame(project: Project) {
  const [frame, setFrame] = useState<string | null>(null);
  const moment = useEngine((s) => Math.round(s.transport.tUs / 500_000));
  const still = useEngine((s) => !s.transport.playing && !s.scrubbing);
  const pictures = project.tracks.filter((t) => t.kind === 'video');
  const key = JSON.stringify(pictures.map((t) => t.clips.map((c) => [c.id, c.startUs, c.durationUs])));
  const draw = useEffectEvent(async (live: () => boolean) => {
    const k = 240 / Math.max(project.canvas.width, project.canvas.height);
    const path = await call<string>('frame', {
      width: Math.round(project.canvas.width * k) & ~1,
      height: Math.round(project.canvas.height * k) & ~1,
      tUs: useEngine.getState().transport.tUs,
      project: { ...project, tracks: pictures },
    });
    if (live()) setFrame(`file://${path}`);
  });
  useEffect(() => {
    if (!still) return;
    let live = true;
    draw(() => live).catch(() => {});
    return () => {
      live = false;
    };
  }, [moment, still, key]);
  return frame;
}

const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));

/** The dot a highlight colour is, or is close to, as the presets' yellow is to the dots'. */
function nearest(hex: string) {
  const [r, g, b] = rgb(hex.toLowerCase());
  const off = (dot: string) => rgb(dot).reduce((sum, v, i) => sum + Math.abs(v - [r, g, b][i]), 0);
  const best = HIGHLIGHTS.reduce((a, c) => (off(c) < off(a) ? c : a));
  return off(best) <= NEAR ? best : null;
}

/** The spoken word's colour as a row of dots; the chosen one in a white ring, and tapping it again turns the highlight off. */
function Highlight({ value, onPick }: { value: string | null; onPick: (color: string | null) => void }) {
  const current = value ? nearest(value) : null;
  return (
    <View style={styles.highlight}>
      <Text style={styles.highlightLabel}>Highlight</Text>
      <View accessibilityRole="radiogroup" accessibilityLabel="Highlight" style={styles.dots}>
        {HIGHLIGHTS.map((c) => {
          const on = current === c;
          return (
            <Pressable
              key={c}
              accessibilityRole="radio"
              accessibilityLabel={`Highlight ${c}`}
              accessibilityHint={on ? 'Turns the highlight off' : undefined}
              accessibilityState={{ selected: on }}
              hitSlop={6}
              onPress={() => onPick(on ? null : c)}
              style={[styles.ring, on && styles.ringOn]}>
              <View style={[styles.dot, on && styles.dotOn, { backgroundColor: c }]} />
            </Pressable>
          );
        })}
      </View>
    </View>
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

/** A row of colours to pick from, with None first when `none`. */
function Swatches({
  label,
  inset,
  value,
  none,
  onPick,
}: {
  label: string;
  inset?: number;
  value: string | null;
  none?: boolean;
  onPick: (c: string | null) => void;
}) {
  const current = value?.toLowerCase() ?? null;
  return (
    <SideRow label={label} inset={inset}>
      {(reveal) => (
        <>
          {none && <Chip label="None" on={current === null} onPress={() => onPick(null)} />}
          {COLORS.map((c) => (
            <Pressable
              key={c}
              accessibilityRole="radio"
              accessibilityLabel={`${label} ${c}`}
              accessibilityState={{ selected: current === c }}
              hitSlop={4}
              onPress={() => onPick(c)}
              onLayout={current === c ? reveal : undefined}
              style={[styles.swatchRing, current === c && styles.swatchRingOn]}>
              <View style={[styles.swatchFill, { backgroundColor: c }]} />
            </Pressable>
          ))}
        </>
      )}
    </SideRow>
  );
}

const styles = StyleSheet.create({
  body: { gap: 10 },
  off: { opacity: 0.4 },
  waiting: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 20 },
  card: { backgroundColor: color.well, borderRadius: 12, padding: 14, gap: 12 },
  cardRow: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 8 },
  cardTitle: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 13 },
  link: { color: color.accent, fontFamily: font.medium, fontSize: 13 },
  tile: { alignItems: 'center', gap: 6 },
  swatch: {
    alignSelf: 'stretch',
    height: 76,
    borderRadius: 12,
    overflow: 'hidden',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  tileEdge: { ...StyleSheet.absoluteFill, borderRadius: 12, borderWidth: 1, borderColor: '#ffffff1a' },
  tileEdgeOn: { borderWidth: 2, borderColor: color.accent },
  sample: { width: '92%', height: 22 },
  tileLabel: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  tileLabelOn: { color: color.fg, fontFamily: font.semibold },
  highlight: { height: 30, paddingHorizontal: 2, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  highlightLabel: { color: color.fg, fontFamily: font.regular, fontSize: 14 },
  dots: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  ring: {
    width: 26,
    height: 26,
    borderRadius: 13,
    borderWidth: 2,
    borderColor: 'transparent',
    alignItems: 'center',
    justifyContent: 'center',
  },
  ringOn: { borderColor: '#ffffff' },
  dot: { width: 22, height: 22, borderRadius: 11 },
  dotOn: { width: 18, height: 18, borderRadius: 9 },
  options: { backgroundColor: color.well, borderRadius: 12 },
  option: { height: 44, paddingHorizontal: 12, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  optionLine: { borderBottomWidth: 1, borderBottomColor: '#ffffff0d' },
  optionLabel: { color: color.fg, fontFamily: font.regular, fontSize: 13 },
  value: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  valueLabel: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  running: { flexDirection: 'row', alignItems: 'center', gap: 10, height: 44 },
  phase: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 12 },
  swatchRing: { width: 36, height: 36, borderRadius: 18, borderWidth: 2, borderColor: 'transparent', padding: 3 },
  swatchRingOn: { borderColor: color.accent },
  swatchFill: { flex: 1, borderRadius: 14, borderWidth: StyleSheet.hairlineWidth, borderColor: '#ffffff40' },
});
