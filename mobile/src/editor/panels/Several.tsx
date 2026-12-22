import { useMemo, useState } from 'react';
import { Image } from 'expo-image';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { ownTransform, transformAtPlayhead } from '../../../../src/lib/keyframes';
import { sameStyle } from '../../../../src/lib/presets';
import { clipFacts, resetEdits } from '../../../../src/lib/project';
import { restyleClip, titleCmds, type StylePatch } from '../../../../src/lib/textStyle';
import type { EditCmd, Mono, Transform } from '../../../../src/lib/types';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { changeClips, type Change } from '../clipActions';
import { HeadButton, Slide, Switch, fail, playhead, useReadout } from '../controls';
import { ChipRow, PanelTabs, SideRow } from '../parts';
import { itemsOf, useLock, type Item } from '../state';
import { canvasUnit, changing, editNext, useDrawnTexts, usePresets, useSamples, type TextPreset } from '../styles';
import { ToolPanel } from '../ToolPanel';
import { LookPanels } from './Look';
import { hasPace } from './Speed';
import { StyleControls } from './TextStyle';

/** The settings of several clips at once: each shows the value they share, or that they differ, and one change is one undo step. */
type Props = { project: Project; items: Item[] };

const mediaOf = (clip: Clip) => (clip.content.type === 'media' ? clip.content : null);
const idsOf = (items: Item[]) => items.map((i) => i.clip.id);

/** What of the settings every one of the clips has. */
export function sharedFacts(project: Project, items: Item[]) {
  const facts = items.map((item) => clipFacts(project, item));
  const all = (key: 'transform' | 'adjust' | 'sound' | 'text') => facts.length > 0 && facts.every((f) => f[key]);
  return {
    transform: all('transform'),
    adjust: all('adjust'),
    sound: all('sound'),
    text: all('text'),
    speed: items.length > 0 && items.every((item) => hasPace(project, item)),
    video: facts.length > 0 && facts.every((f) => f.kind === 'video'),
  };
}

const setMedia =
  (change: Omit<Extract<EditCmd, { type: 'updateClip' }>, 'type' | 'clipId'>): Change =>
  ({ clip }) =>
    mediaOf(clip) ? { type: 'updateClip', clipId: clip.id, ...change } : null;

const KEYS = ['scale', 'x', 'y', 'rotation', 'opacity'] as const;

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

const resetTransform: Change = ({ clip, track }, project) => resetEdits(clip, track, playhead(), project.canvas);

export function SeveralTransform({ items }: Props) {
  const ids = idsOf(items);
  const flat = useReadout((tUs) =>
    items.flatMap(({ clip }) => {
      const t = transformAtPlayhead(clip, tUs);
      return KEYS.map((k) => t[k]);
    }),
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

export const SeveralLook = ({ project, items }: Props) => <LookPanels project={project} items={items} />;

export function SeveralStyle({ project, items }: Props) {
  const lock = useLock();
  const presets = usePresets()?.texts ?? null;
  const samples = useSamples(presets && presets.map((p) => ['Aa', p.style]), 60);
  const [tab, setTab] = useState<'text' | 'style'>('text');
  const ids = idsOf(items).join();
  const clips = useMemo(() => items.map((i) => i.clip), [items]);
  const texts = useDrawnTexts(clips);
  const unit = canvasUnit(project.canvas);
  const restyle = useMemo(
    () =>
      changing((now: Project, patch: StylePatch, timeUs) =>
        itemsOf(now, ids.split(',')).flatMap(({ clip }) => restyleClip(clip, patch, timeUs)),
      ),
    [ids],
  );
  const pick = (preset: TextPreset) =>
    editNext((now) =>
      itemsOf(now, ids.split(',')).flatMap(({ clip }) =>
        clip.content.type === 'text' ? titleCmds(preset, clip, clip.content.style, unit) : [],
      ),
    ).catch(fail);
  return (
    <ToolPanel title="Style">
      <PanelTabs
        label="Style"
        value={tab}
        onChange={setTab}
        tabs={[
          { id: 'text', label: 'Text' },
          { id: 'style', label: 'Style' },
        ]}
      />
      <View pointerEvents={lock ? 'none' : 'auto'} style={[styles.body, lock && styles.off]}>
        {tab === 'text' && <StyleControls texts={texts} unit={unit} {...restyle} />}
        {tab === 'style' && (
          <SideRow>
            {(reveal) =>
              presets?.map((preset, i) => {
                const on = texts.every((t) => sameStyle(preset.style, t.style, unit));
                return (
                  <Pressable
                    key={preset.name}
                    accessibilityRole="radio"
                    accessibilityLabel={`Style ${preset.name}`}
                    accessibilityState={{ selected: on }}
                    onPress={() => pick(preset)}
                    onLayout={on ? reveal : undefined}
                    style={[styles.preset, on && styles.presetOn]}>
                    {samples[i] ? (
                      <Image source={{ uri: samples[i] }} cachePolicy="none" contentFit="contain" style={styles.sample} />
                    ) : (
                      <View style={styles.sample} />
                    )}
                    <Text numberOfLines={1} style={styles.presetName}>
                      {preset.name}
                    </Text>
                  </Pressable>
                );
              })
            }
          </SideRow>
        )}
      </View>
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  body: { gap: 10 },
  off: { opacity: 0.4 },
  preset: {
    height: 56,
    minWidth: 64,
    paddingHorizontal: 14,
    borderRadius: 10,
    borderWidth: 1.5,
    borderColor: 'transparent',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
    gap: 2,
  },
  presetOn: { borderColor: color.accent },
  sample: { width: 44, height: 24 },
  presetName: { color: color.muted, fontFamily: font.regular, fontSize: 10, maxWidth: 80 },
});
