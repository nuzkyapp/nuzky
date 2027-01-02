import {
  Ban,
  Blend,
  CircleDashed,
  Contrast,
  CopyCheck,
  Droplet,
  Ellipsis,
  Moon,
  Palette,
  Plus,
  RotateCcw,
  Sun,
  SunDim,
  SunMedium,
  Thermometer,
  type LucideIcon,
} from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { adjustmentName } from '../../../../src/lib/effects';
import { COMMON_PROFILES, LOG_PROFILES, lookOf, lutEdit, lutOf, profileOf, type LutInfo } from '../../../../src/lib/looks';
import { ADJUST_ROWS, ADJUST_TINTS, DEFAULT_TRANSFORM, FILTERS, NO_ADJUST, NO_SHAPE, sameAdjust } from '../../../../src/lib/presets';
import type { Adjust, EditCmd, LogProfile } from '../../../../src/lib/types';
import { showActionSheet } from '../../ActionSheet';
import { edit, fail, useEngine } from '../../engine';
import { say, sayWhy } from '../../Messages';
import { addOwnThing } from '../../team/items';
import { useTeamLuts } from '../../team/looks';
import { FIXED_TEXT, choice, color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { changeClips, selectMade, showChange, type Change } from '../clipActions';
import { CompareButton, useCompareWhileOpen } from '../Compare';
import { importLut, loadLuts, removeLut, useIssues, useLuts } from '../looks';
import { Action, LockNote, Note, PanelFrame, PanelHead, PanelTabs, SideRow, SliderRow } from '../parts';
import { endEdits, useShowing } from '../previewEdits';
import { MAIN_TRACK, assetName, itemsOf, mainClips, projectDuration, useEditor, useLock, usePanelState, type Item } from '../state';
import { TileRow, type Scene, type Tile } from '../Tiles';

const ICONS: Record<keyof Adjust, LucideIcon> = {
  brightness: Sun,
  contrast: Contrast,
  saturation: Droplet,
  temperature: Thermometer,
  vignette: CircleDashed,
  exposure: SunMedium,
  highlights: SunDim,
  shadows: Moon,
  tint: Palette,
  fade: Blend,
};
const KEYS = Object.keys(ICONS) as (keyof Adjust)[];
const rowOf = (key: keyof Adjust) => ADJUST_ROWS.find((r) => r.key === key)!;

const scaled = (a: Adjust, k: number) => Object.fromEntries(KEYS.map((key) => [key, a[key] * k])) as Adjust;

/** The filter `adjust` is and at what strength, 0 to 1, if it is one. */
function filterOf(adjust: Adjust): { id: string; k: number } | null {
  for (const f of FILTERS) {
    const key = KEYS.find((k) => f.adjust[k] !== 0);
    if (!key) {
      if (sameAdjust(adjust, NO_ADJUST)) return { id: f.id, k: 1 };
      continue;
    }
    const k = adjust[key] / f.adjust[key];
    if (k > 0.004 && k <= 1.001 && sameAdjust(adjust, scaled(f.adjust, k))) return { id: f.id, k };
  }
  return null;
}

/** The main track's picture clip at `tUs`, or the nearest before it. */
function clipAt(project: Project, tUs: number): Clip | null {
  const clips = mainClips(project).filter((c) => c.content.type === 'media');
  return (
    clips.find((c) => c.startUs <= tUs && tUs < c.startUs + c.durationUs) ??
    clips.filter((c) => c.startUs <= tUs).at(-1) ??
    clips[0] ??
    null
  );
}

/** The main video's clip under the playhead, which a panel of the dock changes; the timeline marks it meanwhile. While a
 * control is being moved it stays the one the finger began with, though the video plays on to the next. */
export function useMainItem(project: Project): Item | null {
  const at = useEngine((s) => clipAt(project, s.transport.tUs)?.id ?? null);
  const moving = useShowing((s) => s.on);
  const [clipId, setClipId] = useState(at);
  if (!moving && clipId !== at) setClipId(at);
  useEffect(() => {
    useEditor.setState({ marked: clipId });
    return () => useEditor.setState({ marked: null });
  }, [clipId]);
  return clipId === null ? null : (itemsOf(project, [clipId])[0] ?? null);
}

/** How far the playhead moves before the tiles show another moment. */
const MOMENT_US = 500_000;

/** Where the playhead rests, for tiles that show what is there. */
export function useRested(): number {
  const at = useEngine((s) => (s.transport.playing || s.scrubbing ? null : s.transport.tUs));
  const [rested, setRested] = useState(at ?? 0);
  useEffect(() => {
    if (at !== null) setRested((was) => (Math.abs(at - was) < MOMENT_US ? was : at));
  }, [at]);
  return rested;
}

/** The moment of the clip its tiles show: the playhead where it rests in the clip, else a third into it. */
export function useMoment(clip: Clip): number {
  const rested = useRested();
  const inside = rested >= clip.startUs && rested < clip.startUs + clip.durationUs;
  return inside ? rested : Math.round(clip.startUs + clip.durationUs / 3);
}

/**
 * The edits that leave a tile only the picture its look goes over: the main video without what is over it, an overlay
 * alone and as large as the frame, and for an adjustment layer everything under it.
 */
export function pictureOnly(project: Project, { clip, track }: Item): EditCmd[] {
  const layer = clip.content.type === 'adjustment';
  const from = project.tracks.indexOf(track);
  const hidden = project.tracks.filter((t, i) => t !== track && t.kind !== 'audio' && !t.hidden && (!layer || i > from));
  const hide = hidden.map((t): EditCmd => ({ type: 'updateTrack', trackId: t.id, hidden: true }));
  if (layer || track.id === MAIN_TRACK || clip.content.type !== 'media') return hide;
  const { assetId } = clip.content;
  const asset = project.assets.find((a) => a.id === assetId);
  const [sx, sy] = asset?.width && asset.height ? [project.canvas.width / asset.width, project.canvas.height / asset.height] : [1, 1];
  const transform = { ...DEFAULT_TRANSFORM, scale: Math.max(sx, sy) / Math.min(sx, sy) };
  return [
    ...hide,
    { type: 'setKeyframes', clipId: clip.id, keyframes: [] },
    { type: 'updateClip', clipId: clip.id, transform, shape: NO_SHAPE },
  ];
}

/** Whether the clip has colour of its own to change: a video, a picture or an adjustment layer. */
export function gradable(project: Project, { clip }: Item) {
  const { content } = clip;
  return (
    content.type === 'adjustment' ||
    (content.type === 'media' && project.assets.some((a) => a.id === content.assetId && a.kind !== 'audio'))
  );
}

type Tab = 'filters' | 'adjust' | 'luts' | 'log';
type Look = NonNullable<ReturnType<typeof lookOf>>;

const TABS: { id: Tab; label: string }[] = [
  { id: 'filters', label: 'Filters' },
  { id: 'adjust', label: 'Adjust' },
  { id: 'luts', label: 'LUTs' },
  { id: 'log', label: 'Log' },
];

const NOTHING: Look = { adjust: NO_ADJUST, lut: { type: 'none' }, log: 'none' };
const lookIn = (clip: Clip) => lookOf(clip) ?? NOTHING;

/** What the tab sets, as its edit and its words. */
function setIn(tab: Tab, { adjust, lut, log }: Look) {
  if (tab === 'luts') return { change: { lut }, name: lut.type === 'file' ? `“${lut.name}”` : 'No LUT' };
  if (tab === 'log') return { change: { log }, name: profileOf(log)?.name ?? 'No log profile' };
  const filter = filterOf(adjust);
  const name = filter ? (filter.id === 'none' ? 'No filter' : FILTERS.find((f) => f.id === filter.id)!.label) : 'The adjustments';
  return { change: { adjust }, name };
}

function sameIn(tab: Tab, a: Look, b: Look) {
  if (tab === 'luts') return lutOf(a.lut)?.id === lutOf(b.lut)?.id && lutOf(a.lut)?.strength === lutOf(b.lut)?.strength;
  return tab === 'log' ? a.log === b.log : sameAdjust(a.adjust, b.adjust);
}

/** The look of the main video under the playhead, from the dock. */
export function LookTool({ project }: { project: Project }) {
  const item = useMainItem(project);
  if (item) return <LookPanels project={project} items={[item]} dock />;
  return (
    <PanelFrame>
      <PanelHead title="Look" />
      <Text style={styles.note}>Add a video first.</Text>
    </PanelFrame>
  );
}

/** The look of the selected video, picture or adjustment layer. */
export const LookPanel = ({ project, item }: { project: Project; item: Item }) => <LookPanels project={project} items={[item]} />;

/**
 * Filters, adjustments, LUTs and log profiles of one clip or several. Each tile shows the first clip under the playhead as
 * pressing it would leave it; a choice several clips differ in shows none chosen.
 */
export function LookPanels({ project, items, dock }: { project: Project; items: Item[]; dock?: boolean }) {
  const lock = useLock();
  const [chosenTab, setTab] = usePanelState<Tab>('look.tab', 'filters');
  useCompareWhileOpen();
  useEffect(() => endEdits, []);
  const [first] = items;
  const layer = items.some((i) => i.clip.content.type === 'adjustment');
  const tabs = layer ? TABS.filter((t) => t.id !== 'log') : TABS;
  const tab = tabs.some((t) => t.id === chosenTab) ? chosenTab : 'filters';
  const named = layer && adjustmentName(first.clip) !== 'Adjustment' ? adjustmentName(first.clip) : 'Adjustment layer';
  const title = items.length > 1 ? `${items.length} clips` : layer ? named : assetName(project, first.clip);
  return (
    <PanelFrame above={!dock} gap={10}>
      <PanelHead title="Look" detail={title} right={<CompareButton project={project} />} />
      <PanelTabs tabs={tabs} value={tab} onChange={setTab} label="Look" />
      <LockNote reason={lock} />
      {tab === 'filters' && <Filters project={project} items={items} />}
      {tab === 'adjust' && <Adjustments items={items} />}
      {tab === 'luts' && <Luts project={project} items={items} />}
      {tab === 'log' && <Log project={project} items={items} />}
      <LookActions project={project} items={items} tab={tab} dock={dock} />
    </PanelFrame>
  );
}

type Props = { project: Project; items: Item[] };
type Patch = Omit<Extract<EditCmd, { type: 'updateClip' }>, 'type' | 'clipId'>;

/** Changes the look of every clip from what each has now; `show` does it in the preview while a slider still moves, whose
 * `key` the edit then has. */
function useLooks(items: Item[]) {
  const ids = items.map((i) => i.clip.id);
  const change =
    (to: (look: Look) => Patch): Change =>
    ({ clip }) => {
      const look = lookOf(clip);
      return look && { type: 'updateClip', clipId: clip.id, ...to(look) };
    };
  return {
    looks: items.map((i) => lookIn(i.clip)),
    apply: (to: (look: Look) => Patch, key?: string) =>
      changeClips(ids, change(to), key)
        .catch(fail)
        .finally(() => key && endEdits()),
    show: (to: (look: Look) => Patch) => showChange(ids, change(to)),
  };
}

/** The scene of a tile that shows `set` on the first clip. */
function useScene({ project, items: [first] }: Props) {
  const atUs = useMoment(first.clip);
  const only = pictureOnly(project, first);
  return (set: Patch): Scene => ({ cmds: [...only, { type: 'updateClip', clipId: first.clip.id, ...set }], atUs });
}

function Filters({ project, items }: Props) {
  const lock = useLock();
  const { looks, apply, show } = useLooks(items);
  const scene = useScene({ project, items });
  const { adjust } = looks[0];
  const filters = looks.map((l) => filterOf(l.adjust));
  const chosen = filters.every((f) => f?.id === filters[0]?.id) ? filters[0] : undefined;
  const preset = FILTERS.find((f) => f.id === chosen?.id);
  const tiles: Tile[] = FILTERS.map((f) => ({
    id: f.id,
    label: f.label,
    scene: scene({ adjust: f.adjust }),
    on: f.id === chosen?.id,
    why: lock,
    onPress: () => !(f.id === chosen?.id && chosen.k > 0.999) && apply(() => ({ adjust: f.adjust })),
  }));
  if (chosen === null) tiles.unshift({ id: 'custom', label: 'Custom', scene: scene({ adjust }), on: true, why: lock, onPress: () => {} });
  return (
    <>
      <TileRow label="Filters" project={project} tiles={tiles} />
      {preset && preset.id !== 'none' && (
        <SliderRow
          label="Intensity"
          value={Math.round(chosen!.k * 100)}
          mixed={filters.some((f) => Math.abs((f?.k ?? 0) - chosen!.k) > 0.004)}
          min={1}
          max={100}
          disabled={!!lock}
          onMove={(v) => show(() => ({ adjust: scaled(preset.adjust, v / 100) }))}
          onDone={(v, key) => apply(() => ({ adjust: scaled(preset.adjust, v / 100) }), key)}
        />
      )}
    </>
  );
}

function Adjustments({ items }: { items: Item[] }) {
  const lock = useLock();
  const { looks, apply, show } = useLooks(items);
  const [key, setKey] = useState<keyof Adjust>('brightness');
  const { label, min } = rowOf(key);
  const changed = KEYS.filter((k) => looks.some((l) => Math.round(l.adjust[k] * 100) !== 0));
  const set =
    (v: number) =>
    ({ adjust }: Look) => ({ adjust: { ...adjust, [key]: v / 100 } });
  return (
    <>
      <SideRow>
        {(reveal) =>
          KEYS.map((k) => {
            const on = k === key;
            const Icon = ICONS[k];
            return (
              <Pressable
                key={k}
                accessibilityRole="button"
                accessibilityLabel={changed.includes(k) ? `${rowOf(k).label}, changed` : rowOf(k).label}
                accessibilityState={{ selected: on }}
                hitSlop={{ top: 4, bottom: 4 }}
                onPress={() => setKey(k)}
                onLayout={on ? reveal : undefined}
                style={[styles.chip, choice.chip, on && choice.on]}>
                <Icon size={14} color={on ? color.fg : color.muted} />
                <Text maxFontSizeMultiplier={FIXED_TEXT} style={[styles.chipLabel, choice.label, on && choice.labelOn]}>
                  {rowOf(k).label}
                </Text>
                {changed.includes(k) && <View style={styles.dot} />}
              </Pressable>
            );
          })
        }
      </SideRow>
      <SliderRow
        key={key}
        label={label}
        value={Math.round(looks[0].adjust[key] * 100)}
        mixed={looks.some((l) => Math.abs(l.adjust[key] - looks[0].adjust[key]) > 1e-4)}
        min={min}
        max={100}
        tint={ADJUST_TINTS[key]}
        disabled={!!lock}
        onMove={(v) => show(set(v))}
        onDone={(v, drag) => apply(set(v), drag)}
      />
    </>
  );
}

function Luts({ project, items }: Props) {
  const lock = useLock();
  const { list, importing } = useLuts();
  const missing = useIssues((s) => s.luts);
  const { looks, apply, show } = useLooks(items);
  const scene = useScene({ project, items });
  useEffect(() => {
    if (!list) loadLuts();
  }, [list]);
  const luts = looks.map((l) => lutOf(l.lut));
  const { team, luts: shared } = useTeamLuts();
  const [ownShown, setOwnShown] = useState(false);
  const theirs = shared.map(({ look }) => look);
  const mine = (list ?? []).filter((lut) => !theirs.some((other) => other.id === lut.id));
  const folded = !!team && mine.length > 0 && !ownShown;
  const same = luts.every((l) => l?.id === luts[0]?.id);
  const chosen = same ? luts[0] : null;
  const lost = chosen && list && ![...list, ...theirs].some((l) => l.id === chosen.id) && missing.includes(chosen.name);
  const off = () => apply(() => ({ lut: { type: 'none' } }));
  const ownLut = (lut: LutInfo) =>
    showActionSheet(
      { title: lut.name, options: [`Add to ${team?.name}`, 'Delete', 'Cancel'], cancelButtonIndex: 2, destructiveButtonIndex: 1, userInterfaceStyle: 'dark' },
      (i) => {
        if (i === 0 && team) void addOwnThing(team, `lut:${lut.id}`, lut.name, false);
        else if (i === 1) removeLut(lut);
      },
    );
  const add = () => (lock ? sayWhy(lock) : importLut(items.map((i) => i.clip.id)));
  const strength =
    (v: number) =>
    ({ lut }: Look): Patch =>
      lut.type === 'file' ? { lut: { ...lut, strength: v / 100 } } : {};
  const tiles: Tile[] = [
    {
      id: 'none',
      label: 'None',
      scene: scene({ lut: { type: 'none' } }),
      on: same && !chosen,
      why: lock,
      onPress: () => !(same && !chosen) && off(),
    },
    ...[...theirs, ...(folded ? [] : mine)].map((lut): Tile => {
      const on = chosen?.id === lut.id;
      const from = theirs.includes(lut) ? team : null;
      return {
        team: from?.name,
        id: lut.id,
        label: lut.name,
        scene: scene({ lut: { type: 'file', ...lut, strength: 1 } }),
        on,
        why: lock,
        onPress: () =>
          on
            ? off()
            : changeClips(
                items.map((i) => i.clip.id),
                ({ clip }) => lookOf(clip) && lutEdit(clip, lut),
              ).catch(fail),
        hold: from ? undefined : team ? { label: 'Delete or share', run: () => ownLut(lut) } : { label: 'Delete', run: () => removeLut(lut) },
      };
    }),
    ...(folded ? [{ id: 'own', label: 'Your filters', name: `Show your ${mine.length} filters`, on: false, adds: true, count: mine.length, onPress: () => setOwnShown(true) }] : []),
    {
      id: 'import',
      label: 'Import',
      name: 'Import a LUT from Files',
      Icon: Plus,
      on: false,
      adds: true,
      busy: importing,
      why: lock,
      onPress: add,
    },
  ];
  return (
    <>
      <TileRow label="LUTs" project={project} tiles={tiles} />
      {lost ? (
        <Note text={`“${chosen.name}” isn't on this phone, so the clip plays and exports without it.`} action="Import" onAction={add} />
      ) : (
        chosen && (
          <SliderRow
            label="Strength"
            value={Math.round(chosen.strength * 100)}
            mixed={luts.some((l) => l?.strength !== chosen.strength)}
            min={0}
            max={100}
            disabled={!!lock}
            format={(v) => `${v}%`}
            onMove={(v) => show(strength(v))}
            onDone={(v, key) => apply(strength(v), key)}
          />
        )
      )}
    </>
  );
}

/** The profiles a camera records in, which turn grey footage into normal colour: the common ones first, all by maker once asked. */
function Log({ project, items }: Props) {
  const lock = useLock();
  const [all, setAll] = useState(false);
  const { looks, apply } = useLooks(items);
  const scene = useScene({ project, items });
  const chosen = looks.every((l) => l.log === looks[0].log) ? looks[0].log : null;
  const shown = all ? LOG_PROFILES : LOG_PROFILES.filter((p) => COMMON_PROFILES.includes(p.id) || p.id === chosen);
  const pick = (log: LogProfile) => apply(() => ({ log }));
  const tiles: Tile[] = [
    {
      id: 'none',
      label: 'None',
      scene: scene({ log: 'none' }),
      on: chosen === 'none',
      why: lock,
      onPress: () => chosen !== 'none' && pick('none'),
    },
    ...shown.map((p): Tile => {
      const on = p.id === chosen;
      const name = p.recordedOn ? `${p.name}, ${p.recordedOn}` : p.name;
      return { id: p.id, label: p.label, name, scene: scene({ log: p.id }), on, why: lock, onPress: () => pick(on ? 'none' : p.id) };
    }),
  ];
  if (!all)
    tiles.push({
      id: 'all',
      label: `All ${LOG_PROFILES.length}`,
      name: `Show all ${LOG_PROFILES.length} log profiles`,
      Icon: Ellipsis,
      on: false,
      adds: true,
      onPress: () => setAll(true),
    });
  return <TileRow label="Log footage" project={project} tiles={tiles} />;
}

/** What the tab does beyond its clip: the same for every clip of the main video, back to nothing, and a layer over them all. */
function LookActions({ project, items, tab, dock }: Props & { tab: Tab; dock?: boolean }) {
  const lock = useLock();
  const { looks, apply } = useLooks(items);
  const [first] = items;
  const main =
    items.length === 1 && first.track.id === MAIN_TRACK
      ? itemsOf(
          project,
          mainClips(project).map((c) => c.id),
        )
      : [];
  const graded = main.filter((i) => gradable(project, i));
  const others = graded.filter((i) => !sameIn(tab, lookIn(i.clip), looks[0]));
  const { change, name } = setIn(tab, looks[0]);
  const applyToAll = () =>
    changeClips(
      others.map((i) => i.clip.id),
      ({ clip }) => ({ type: 'updateClip', clipId: clip.id, ...change }),
    )
      .then(() => say(`${name} on ${graded.length === 2 ? 'both' : `all ${graded.length}`} clips`))
      .catch(fail);
  const adjusted = looks.some((l) => !sameAdjust(l.adjust, NO_ADJUST));
  const actions = [
    tab === 'adjust' && (
      <Action
        key="reset"
        label="Reset"
        Icon={RotateCcw}
        why={lock ?? (adjusted ? null : 'There are no adjustments to reset.')}
        onPress={() => apply(() => ({ adjust: NO_ADJUST }))}
      />
    ),
    graded.length > 1 && (
      <Action
        key="all"
        label="Apply to all clips"
        Icon={CopyCheck}
        why={lock ?? (others.length > 0 ? null : 'Every clip already has it.')}
        onPress={applyToAll}
      />
    ),
    dock && tab === 'filters' && (
      <Action key="layer" label="Adjustment layer" Icon={Plus} why={lock} onPress={() => addLayer(project).catch(fail)} />
    ),
  ].filter(Boolean);
  return actions.length > 0 ? <SideRow>{() => actions}</SideRow> : null;
}

/** The tool that opens the look of the selected clip. */
export const LOOK_TOOL = 'clipLook';

const LAYER_US = 3_000_000;

/** Adds an adjustment layer at the playhead, selects it and opens its look. Near the video's end it covers the last seconds
 * instead, as a layer past the end would make the video longer. */
async function addLayer(project: Project) {
  const end = projectDuration(project);
  const startUs = Math.round(Math.max(0, Math.min(useEngine.getState().transport.tUs, end - LAYER_US)));
  const done = await edit([{ type: 'addAdjustment', startUs, durationUs: Math.min(LAYER_US, end), adjust: null }]);
  selectMade(done, LOOK_TOOL);
}

const styles = StyleSheet.create({
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  chip: {
    minHeight: 36,
    paddingHorizontal: 12,
    gap: 6,
    borderRadius: 18,
    flexDirection: 'row',
    alignItems: 'center',
  },
  chipLabel: { fontFamily: font.medium, fontSize: 12 },
  dot: { width: 5, height: 5, borderRadius: 2.5, backgroundColor: color.accent },
});
