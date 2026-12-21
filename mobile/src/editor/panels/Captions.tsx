import { Image } from 'expo-image';
import { Type } from 'lucide-react-native';
import { useEffect, useEffectEvent, useState } from 'react';
import { Alert, Pressable, StyleSheet, Text, View } from 'react-native';

import { languageName } from '../../../../src/lib/transcript';
import { prompt } from '../../ActionSheet';
import { useSpeechDownload } from '../../components/SpeechDownload';
import { SpeechProgress, WaitingForModel } from '../../components/SpeechRun';
import { result, call, edit, latestJob, message, useEngine } from '../../engine';
import { SPEECH_CHOICES, choiceLabel, chooseLanguage } from '../../models';
import { useSettings } from '../../settings';
import { askAgain, openModels, speechMessage, startSpeech, useWaitingSpeech, type CaptionRequest } from '../../speech';
import { color, font, liquidGlass } from '../../theme';
import type { Clip, Project, Track } from '../../types';
import { Button } from '../../ui';
import { Chip, ChipRow, LockNote, Option, PanelFrame, PanelHead, PanelTabs, SideRow, SliderRow } from '../parts';
import { isCaptionTrack, useEditorWidth } from '../state';
import { ANIMATIONS, ANIMATION_US, canvasUnit, useLock, usePresets, useSamples, type CaptionPreset, type TextStyle } from '../styles';
import type { ItemTool } from '../tools';
import { COLORS, Fonts } from './TextEdit';

/** The engine's caption styles in the design's order: its four first, under the names it gives them. */
const FIRST: [string, string][] = [
  ['Pop art', 'Pop'],
  ['Box', 'Box'],
  ['Karaoke', 'Karaoke'],
  ['Clean', 'Clean'],
];

const HIGHLIGHTS = ['#ffffff', '#ffd60a', '#30d158', '#ff6482', '#64d2ff'];

const SAMPLE = 'the takeoff';
const TILE_GAP = 8;
const PANEL_PAD = 14;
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

const makeCaptions = (captions: CaptionRequest) => startSpeech({ captions }).catch((e) => useEngine.setState({ error: speechMessage(e) }));

/** What the timeline's words were recognised with, which the model chosen since may not be. */
function useRecognised() {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const heard = useEngine((s) => s.heard);
  const [found, setFound] = useState<{ model: string; language: string } | null>(null);
  useEffect(() => {
    let live = true;
    result<typeof found>('recognised').then(
      (record) => live && setFound(record),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [epoch, heard]);
  return found;
}

type Tab = 'style' | 'text' | 'words' | 'position' | 'animation';

export function CaptionsTool({ project }: { project: Project }) {
  const settings = useSettings();
  const recognised = useRecognised();
  const captionsJob = useEngine(latestJob('captions'));
  const download = useSpeechDownload();
  const lock = useLock();
  const presets = usePresets()?.captions ?? null;
  const [tab, setTab] = useState<Tab>('style');
  const [pending, setPending] = useState('Karaoke');
  const [perCaption, setPerCaption] = useState(2);
  const waiting = useWaitingSpeech((s) => s.request?.captions ?? null);
  const track = project.tracks.find((t) => isCaptionTrack(t) && t.clips.length > 0) ?? null;
  const first = track?.clips.find((c) => c.content.type === 'text') ?? null;
  const style = first?.content.type === 'text' ? first.content.style : null;
  const transform = first?.content.type === 'text' ? first.content.transform : null;
  const unit = canvasUnit(project.canvas);
  const words = track?.clips.reduce((n, c) => n + wordCount(c), 0) ?? 0;
  const most = track ? Math.max(0, ...track.clips.map(wordCount)) : 0;
  const running = captionsJob && !captionsJob.done ? captionsJob : null;
  const chooseModel = () => openModels('Captions');

  if (download.running && waiting !== null) {
    return (
      <PanelFrame>
        <PanelHead title="Captions" detail="Getting the model" />
        <WaitingForModel what="Captions start" onChange={chooseModel} />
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
  const perShown = most <= 3 ? most : 0;
  const sameLook = (maxWords: number): CaptionRequest => ({
    preset: current ?? pending,
    look: style && first ? { name: 'Custom', style, animIn: first.animIn ?? null, animOut: first.animOut ?? null } : undefined,
    maxWords,
  });
  const regroup = (maxWords: number) => {
    if (maxWords === perShown) return;
    const again = () => makeCaptions(sameLook(maxWords));
    Alert.alert('Make the captions again?', 'Captions you changed by hand go back to what was said.', [
      { text: 'Cancel', style: 'cancel' },
      { text: 'Make again', onPress: again },
    ]);
  };
  const modelValue = `${choiceLabel(settings.speechModel)}${settings.exactTiming ? ' · word timing' : ''}`;
  const model = SPEECH_CHOICES.find((c) => c.id === recognised?.model)?.label;
  const detail = track ? `${words} words${model ? ` · ${model} model` : ''}` : undefined;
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
            {!track && <Option label="Spoken language" value={languageName(settings.speechLanguage)} onPress={chooseLanguage} />}
            {!track && <Option label="Recognition" value={modelValue} onPress={chooseModel} />}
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
            <ChipRow label="Words" items={PER_CAPTION} current={perShown} onPick={regroup} />
            <ChipRow label="Letters" items={CASES} current={style.letterCase ?? 'none'} onPick={(letterCase) => restyle({ letterCase })} />
            <ChipRow
              label="Key words"
              items={KEY_WORDS}
              current={style.keywords ? (style.keywords.pick ?? 'emphasis') : null}
              onPick={(keyPick) => restyle({ keywords: keyPick ? { color: style.keywords?.color ?? KEYWORD_COLOR, pick: keyPick } : null })}
            />
            <Option
              label="Recognition"
              value={[model, recognised && languageName(recognised.language)].filter(Boolean).join(' · ')}
              onPress={() => askAgain({ captions: sameLook(perShown) }, 'Captions')}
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
        <SpeechProgress job={running} />
      ) : (
        !track && <Button label="Make captions" disabled={!!lock} onPress={() => makeCaptions({ preset: pending, maxWords: perCaption })} />
      )}
      {captionsJob?.error && !captionsJob.cancelled && !running && <Text style={styles.error}>{speechMessage(captionsJob.error)}</Text>}
    </PanelFrame>
  );
}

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
  const tile = (width - (liquidGlass ? 24 : 0) - 2 * PANEL_PAD - 3 * TILE_GAP) / 4;
  return (
    <SideRow inset={PANEL_PAD} fade>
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

function nearest(hex: string) {
  const [r, g, b] = rgb(hex.toLowerCase());
  const off = (dot: string) => rgb(dot).reduce((sum, v, i) => sum + Math.abs(v - [r, g, b][i]), 0);
  const best = HIGHLIGHTS.reduce((a, c) => (off(c) < off(a) ? c : a));
  return off(best) <= NEAR ? best : null;
}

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
  error: { color: color.danger, fontFamily: font.regular, fontSize: 12 },
  swatchRing: { width: 36, height: 36, borderRadius: 18, borderWidth: 2, borderColor: 'transparent', padding: 3 },
  swatchRingOn: { borderColor: color.accent },
  swatchFill: { flex: 1, borderRadius: 14, borderWidth: StyleSheet.hairlineWidth, borderColor: '#ffffff40' },
});
