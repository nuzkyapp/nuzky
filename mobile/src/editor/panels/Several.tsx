import { useEffect, useState, type ReactNode } from 'react';
import { Image } from 'expo-image';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { useShallow } from 'zustand/react/shallow';

import { cropAndMask, ownTransform, transformAtPlayhead } from '../../../../src/lib/keyframes';
import { DEFAULT_TRANSFORM, NO_ADJUST, sameAdjust } from '../../../../src/lib/presets';
import { clipFacts } from '../../../../src/lib/project';
import type { Adjust, EditCmd, Mono, TextStyle, Transform } from '../../../../src/lib/types';
import { message, useEngine } from '../../engine';
import { getPersonModel } from '../../models';
import { useOnline } from '../../settings';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { Toggle } from '../../ui';
import { changeClips, showChange, type Change } from '../clipActions';
import { ChipRow, ColorRow, PanelTabs, SideRow, SliderRow } from '../parts';
import { endEdits } from '../previewEdits';
import { MAIN_TRACK, useLock, type Item } from '../state';
import { canvasUnit, presetOver, usePresets, useSamples } from '../styles';
import { ToolPanel } from '../ToolPanel';
import { ADJUSTS, Chips } from './Look';
import { BEHIND, BEHIND_COLORS, backgroundOf, type Background } from './Overlay';
import { SpeedDial } from './Speed';
import { COLORS, Fonts } from './TextEdit';

/** The settings of several clips at once: each shows the value they share, or that they differ, and one change is one undo step. */
type Props = { project: Project; items: Item[] };

const fail = (e: unknown) => useEngine.setState({ error: message(e) });
const mediaOf = (clip: Clip) => (clip.content.type === 'media' ? clip.content : null);
const idsOf = (items: Item[]) => items.map((i) => i.clip.id);

/** What of the settings every one of the clips has. */
export function sharedFacts(project: Project, items: Item[]) {
  const facts = items.map((item) => clipFacts(project, item));
  const all = (key: 'transform' | 'adjust' | 'sound' | 'speed' | 'text') => facts.length > 0 && facts.every((f) => f[key]);
  return { transform: all('transform'), adjust: all('adjust'), sound: all('sound'), speed: all('speed'), text: all('text') };
}

const differ = (values: number[]) => values.some((v) => Math.abs(v - values[0]) > 1e-4);

function Slide({
  ids,
  label,
  values,
  scale = 100,
  min,
  max,
  step,
  format = (v) => `${v} %`,
  change,
}: {
  ids: string[];
  label: string;
  values: number[];
  /** How many of the row's units make 1 of the value. */
  scale?: number;
  min: number;
  max: number;
  step?: number;
  format?: (v: number) => string;
  change: (value: number) => Change;
}) {
  const lock = useLock();
  return (
    <SliderRow
      label={label}
      value={Math.round((values[0] ?? 0) * scale)}
      mixed={differ(values)}
      min={min}
      max={max}
      step={step}
      disabled={!!lock}
      format={format}
      onMove={(v) => showChange(ids, change(v / scale))}
      onDone={(v, key) =>
        changeClips(ids, change(v / scale), key)
          .catch(fail)
          .finally(endEdits)
      }
    />
  );
}

function Switch({ label, on, onChange }: { label: string; on: boolean[]; onChange: (on: boolean) => void }) {
  const lock = useLock();
  const all = on.every(Boolean);
  return (
    <View style={styles.row}>
      <Text style={styles.label}>{label}</Text>
      {!all && on.some(Boolean) && <Text style={styles.mixed}>Mixed</Text>}
      <Toggle label={label} value={all} disabled={!!lock} onChange={onChange} />
    </View>
  );
}

const setMedia =
  (change: Omit<Extract<EditCmd, { type: 'updateClip' }>, 'type' | 'clipId'>): Change =>
  ({ clip }) =>
    mediaOf(clip) ? { type: 'updateClip', clipId: clip.id, ...change } : null;

const KEYS = ['scale', 'x', 'y', 'rotation', 'opacity'] as const;
/** Where captions made on a new track sit, a little below the middle. */
const CAPTION_Y = 0.15;

/** One value for every clip, its keyframes included, so 110 % everywhere really is everywhere. */
const setTransform =
  (patch: Partial<Transform>): Change =>
  ({ clip }) => [
    { type: 'updateClip', clipId: clip.id, transform: { ...ownTransform(clip), ...patch } },
    ...(clip.keyframes.length > 0
      ? [
          {
            type: 'setKeyframes' as const,
            clipId: clip.id,
            keyframes: clip.keyframes.map((k) => ({ ...k, transform: { ...k.transform, ...patch } })),
          },
        ]
      : []),
  ];

const resetTransform: Change = ({ clip, kind }) => [
  {
    type: 'updateClip',
    clipId: clip.id,
    transform: {
      ...DEFAULT_TRANSFORM,
      y: kind === 'caption' ? CAPTION_Y : 0,
      ...cropAndMask(transformAtPlayhead(clip, useEngine.getState().transport.tUs)),
    },
  },
  { type: 'setKeyframes', clipId: clip.id, keyframes: [] },
];

export function SeveralTransform({ items }: Props) {
  const ids = idsOf(items);
  const flat = useEngine(
    useShallow(({ transport: { tUs, playing } }) =>
      items.flatMap(({ clip }) => {
        const t = transformAtPlayhead(clip, playing ? Math.floor(tUs / 1e5) * 1e5 : tUs);
        return KEYS.map((k) => t[k]);
      }),
    ),
  );
  const values = (k: (typeof KEYS)[number]) => items.map((_, i) => flat[i * KEYS.length + KEYS.indexOf(k)]);
  const percent = (v: number) => `${v} %`;
  return (
    <ToolPanel title="Transform" right={<HeadButton label="Reset" onPress={() => changeClips(ids, resetTransform).catch(fail)} />}>
      <Slide ids={ids} label="Scale" values={values('scale')} min={10} max={400} change={(scale) => setTransform({ scale })} />
      <Slide ids={ids} label="Position X" values={values('x')} min={-100} max={100} format={percent} change={(x) => setTransform({ x })} />
      <Slide ids={ids} label="Position Y" values={values('y')} min={-100} max={100} format={percent} change={(y) => setTransform({ y })} />
      <Slide
        ids={ids}
        label="Rotation"
        values={values('rotation')}
        scale={1}
        min={-180}
        max={180}
        format={(v) => `${v}°`}
        change={(rotation) => setTransform({ rotation })}
      />
      <Slide ids={ids} label="Opacity" values={values('opacity')} min={0} max={100} change={(opacity) => setTransform({ opacity })} />
    </ToolPanel>
  );
}

export function SeveralSpeed({ items }: Props) {
  const lock = useLock();
  // Main-track clips first: the clips over them follow their speed, then take the one set here.
  const ids = idsOf([...items].sort((a, b) => Number(b.track.id === MAIN_TRACK) - Number(a.track.id === MAIN_TRACK)));
  const speeds = items.map(({ clip }) => mediaOf(clip)?.speed ?? 1);
  const mixed = differ(speeds);
  const saved = speeds[0];
  const [speed, setSpeed] = useState(saved);
  useEffect(() => setSpeed(saved), [saved]);
  const before = items.reduce((sum, { clip }, i) => sum + clip.durationUs * speeds[i], 0);
  const seconds = (us: number) => `${(us / 1e6).toFixed(1)} s`;
  const now = items.reduce((sum, { clip }) => sum + clip.durationUs, 0);
  const moved = speed !== saved;
  return (
    <ToolPanel title="Speed" mono detail={moved ? `${seconds(now)} → ${seconds(before / speed)}` : mixed ? 'Mixed' : seconds(now)}>
      <SpeedDial
        value={speed}
        lock={lock}
        onChange={setSpeed}
        onDone={(next) => {
          if (next === saved && !mixed) return setSpeed(saved);
          changeClips(ids, (item, project) =>
            clipFacts(project, item).speed ? { type: 'updateClip', clipId: item.clip.id, speed: next } : null,
          ).catch((e) => {
            setSpeed(saved);
            fail(e);
          });
        }}
      />
    </ToolPanel>
  );
}

/** How far a clip goes down under speech when that is turned on, in dB. */
const DUCK_DB = 12;
const MAX_DUCK_DB = 40;
/** What Reduce echo and Even out volume start at when turned on. */
const DEREVERB = 0.8;
const LEVELER = 0.5;
const SIDES: { id: Mono; label: string }[] = [
  { id: 'both', label: 'Both sides' },
  { id: 'left', label: 'Left' },
  { id: 'right', label: 'Right' },
];

export function SeveralSound({ items }: Props) {
  const lock = useLock();
  const [tab, setTab] = useState<'volume' | 'voice'>('volume');
  const ids = idsOf(items);
  const media = items.flatMap(({ clip }) => mediaOf(clip) ?? []);
  const run = (change: Change) => void changeClips(ids, change).catch(fail);
  const ducked = media.map((m) => m.duckDb ?? 0);
  const sides = media.map((m) => m.mono ?? 'off');
  const mono = sides.every((side) => side !== 'off');
  /** Turning it on keeps the strength of clips that have one. */
  const strength = (field: 'dereverb' | 'leveler', label: string, by: string, start: number) => {
    const values = media.map((m) => m[field] ?? 0);
    const set = (v: number) => setMedia(field === 'dereverb' ? { dereverb: v } : { leveler: v });
    return (
      <>
        <Switch
          label={label}
          on={values.map((v) => v > 0)}
          onChange={(on) =>
            run((item, project) => (on && (mediaOf(item.clip)?.[field] ?? 0) > 0 ? null : set(on ? start : 0)(item, project)))
          }
        />
        {values.every((v) => v > 0) && <Slide ids={ids} label={by} values={values} min={1} max={100} change={set} />}
      </>
    );
  };
  return (
    <ToolPanel title="Sound">
      <PanelTabs
        label="Sound"
        value={tab}
        onChange={setTab}
        tabs={[
          { id: 'volume', label: 'Volume' },
          { id: 'voice', label: 'Voice' },
        ]}
      />
      {tab === 'volume' ? (
        <>
          <Slide ids={ids} label="Volume" values={media.map((m) => m.volume)} min={0} max={200} change={(volume) => setMedia({ volume })} />
          <Switch
            label="Quieter while someone speaks"
            on={ducked.map((db) => db > 0)}
            onChange={(on) =>
              run((item, project) =>
                on && (mediaOf(item.clip)?.duckDb ?? 0) > 0 ? null : setMedia({ duckDb: on ? DUCK_DB : 0 })(item, project),
              )
            }
          />
          {ducked.every((db) => db > 0) && (
            <Slide
              ids={ids}
              label="Lower by"
              values={ducked}
              scale={1}
              min={1}
              max={MAX_DUCK_DB}
              format={(v) => `${v} dB`}
              change={(duckDb) => setMedia({ duckDb })}
            />
          )}
          <Switch
            label="Mono"
            on={sides.map((side) => side !== 'off')}
            onChange={(on) =>
              run((item, project) =>
                on && (mediaOf(item.clip)?.mono ?? 'off') !== 'off' ? null : setMedia({ mono: on ? 'both' : 'off' })(item, project),
              )
            }
          />
          {mono && (
            <ChipRow
              label="From"
              items={SIDES}
              current={sides.every((side) => side === sides[0]) ? sides[0] : null}
              disabled={!!lock}
              onPick={(side) => run(setMedia({ mono: side }))}
            />
          )}
        </>
      ) : (
        <>
          <Switch label="Clean voice" on={media.map((m) => m.cleanVoice)} onChange={(cleanVoice) => run(setMedia({ cleanVoice }))} />
          {strength('dereverb', 'Reduce echo', 'Reduce by', DEREVERB)}
          {strength('leveler', 'Even out volume', 'Even out by', LEVELER)}
          <Switch label="Match loudness" on={media.map((m) => !!m.normalize)} onChange={(normalize) => run(setMedia({ normalize }))} />
        </>
      )}
    </ToolPanel>
  );
}

export function SeveralLook({ items }: Props) {
  const ids = idsOf(items);
  const [key, setKey] = useState<keyof Adjust>('brightness');
  const adjusts = items.map(({ clip }) => mediaOf(clip)?.adjust ?? NO_ADJUST);
  const row = ADJUSTS.find((a) => a.key === key)!;
  const touched = adjusts.some((a) => !sameAdjust(a, NO_ADJUST));
  return (
    <ToolPanel
      title="Look"
      right={touched && <HeadButton label="Reset" onPress={() => changeClips(ids, setMedia({ adjust: NO_ADJUST })).catch(fail)} />}>
      <Chips current={key} onPick={setKey} />
      <Slide
        key={key}
        ids={ids}
        label={row.label}
        values={adjusts.map((a) => a[key])}
        min={row.min}
        max={100}
        format={String}
        change={(v) => (item, project) => setMedia({ adjust: { ...(mediaOf(item.clip)?.adjust ?? NO_ADJUST), [key]: v } })(item, project)}
      />
    </ToolPanel>
  );
}

export function SeveralBackground({ items }: Props) {
  const lock = useLock();
  const { cellular } = useOnline();
  const ids = idsOf(items);
  const all = items.map(({ clip }) => backgroundOf(clip));
  const [first] = all;
  const same = all.every((b) => b.type === first.type);
  const set = async (background: Background, key?: string) => {
    try {
      if (background.type !== 'none' && !(await getPersonModel(cellular))) return;
      await changeClips(ids, setMedia({ background }), key);
    } catch (e) {
      fail(e);
    }
  };
  return (
    <ToolPanel title="Cut out">
      <View pointerEvents={lock ? 'none' : 'auto'} style={[styles.body, lock && styles.off]}>
        <PanelTabs<'none' | 'blur' | 'color' | 'image' | 'mixed'>
          label="Behind the person"
          value={same ? first.type : 'mixed'}
          onChange={(type) => {
            if (type === 'none') set({ type });
            else if ((type === 'blur' || type === 'color') && !(same && first.type === type)) set(BEHIND[type]);
          }}
          tabs={[
            { id: 'none', label: 'Off' },
            { id: 'blur', label: 'Blur' },
            { id: 'color', label: 'Color' },
          ]}
        />
        {same && first.type === 'blur' && (
          <SliderRow
            label="Strength"
            value={Math.round(first.strength * 100)}
            mixed={all.some((b) => b.type === 'blur' && b.strength !== first.strength)}
            min={5}
            max={100}
            format={(v) => `${v} %`}
            onDone={(v, key) => set({ type: 'blur', strength: v / 100 }, key)}
          />
        )}
        {same && first.type === 'color' && (
          <ColorRow
            label="Color"
            colors={BEHIND_COLORS}
            value={all.every((b) => b.type === 'color' && b.color === first.color) ? first.color : null}
            onPick={(c, key) => set({ type: 'color', color: c }, key)}
          />
        )}
      </View>
    </ToolPanel>
  );
}

const styleOf = ({ clip }: Item) => (clip.content.type === 'text' ? clip.content.style : null);

export function SeveralStyle({ project, items }: Props) {
  const lock = useLock();
  const presets = usePresets()?.texts ?? null;
  const samples = useSamples(presets && presets.map((p) => ['Aa', p.style]), 60);
  const [tab, setTab] = useState<'font' | 'style' | 'color'>('font');
  const ids = idsOf(items);
  const all = items.flatMap((item) => styleOf(item) ?? []);
  const [first] = all;
  if (!first) return null;
  const restyle = (to: (style: TextStyle) => TextStyle, key?: string) => {
    const change: Change = (item) => {
      const style = styleOf(item);
      return style && { type: 'updateClip', clipId: item.clip.id, style: to(style) };
    };
    changeClips(ids, change, key).catch(fail);
  };
  const shared = <T,>(value: (style: TextStyle) => T) => (all.every((s) => value(s) === value(first)) ? value(first) : null);
  return (
    <ToolPanel title="Style">
      <PanelTabs
        label="Style"
        value={tab}
        onChange={setTab}
        tabs={[
          { id: 'font', label: 'Font' },
          { id: 'style', label: 'Style' },
          { id: 'color', label: 'Color' },
        ]}
      />
      <View pointerEvents={lock ? 'none' : 'auto'} style={[styles.body, lock && styles.off]}>
        {tab === 'font' && <Fonts style={first} onPick={(fontFamily) => restyle((style) => ({ ...style, fontFamily }))} />}
        {tab === 'style' && (
          <SideRow>
            {() =>
              presets?.map((preset, i) => (
                <Pressable
                  key={preset.name}
                  accessibilityRole="button"
                  accessibilityLabel={`Style ${preset.name}`}
                  onPress={() => restyle((style) => presetOver(preset.style, style, canvasUnit(project.canvas)))}
                  style={styles.preset}>
                  {samples[i] ? (
                    <Image source={{ uri: samples[i] }} cachePolicy="none" contentFit="contain" style={styles.sample} />
                  ) : (
                    <View style={styles.sample} />
                  )}
                  <Text numberOfLines={1} style={styles.presetName}>
                    {preset.name}
                  </Text>
                </Pressable>
              ))
            }
          </SideRow>
        )}
        {tab === 'color' && (
          <ColorRow
            label="Color"
            colors={COLORS}
            value={shared((s) => s.color)}
            onPick={(c, key) => restyle((style) => ({ ...style, color: c }), key)}
          />
        )}
      </View>
    </ToolPanel>
  );
}

function HeadButton({ label, onPress }: { label: string; onPress: () => void }): ReactNode {
  const lock = useLock();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityHint={lock ?? undefined}
      accessibilityState={{ disabled: !!lock }}
      hitSlop={7}
      onPress={() => (lock ? useEngine.setState({ error: lock }) : onPress())}
      style={[styles.head, lock && styles.off]}>
      <Text style={styles.headLabel}>{label}</Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  body: { gap: 10 },
  off: { opacity: 0.4 },
  row: { height: 32, flexDirection: 'row', alignItems: 'center', gap: 10 },
  label: { flex: 1, marginLeft: 2, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  mixed: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  head: { height: 30, paddingHorizontal: 12, borderRadius: 15, backgroundColor: color.raised, justifyContent: 'center' },
  headLabel: { color: color.accent, fontFamily: font.medium, fontSize: 12 },
  preset: {
    height: 56,
    minWidth: 64,
    paddingHorizontal: 14,
    borderRadius: 10,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
    gap: 2,
  },
  sample: { width: 44, height: 24 },
  presetName: { color: color.muted, fontFamily: font.regular, fontSize: 10, maxWidth: 80 },
});
