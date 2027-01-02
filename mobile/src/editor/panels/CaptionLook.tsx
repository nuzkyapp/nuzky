import { Image } from 'expo-image';
import { Plus } from 'lucide-react-native';
import { useEffect, useEffectEvent, useMemo, useState, type ReactNode } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { captionKeys, keyAsText, keyWordEdits } from '../../../../src/lib/keywords';
import { CAPTION_STYLES, KEYWORD_COLOR, KEYWORD_PICKS, isLook } from '../../../../src/lib/presets';
import { captionPlace, findClip } from '../../../../src/lib/project';
import {
  KEY_LINE,
  across,
  builtInStyles,
  captionLookCmds,
  captionLookEdits,
  forTrack,
  keyColorPatch,
  keyLinePatch,
  keyPickPatch,
  markedByHand,
  presetOver,
  restyleCaptionEdits,
  restyleClip,
  unlitReason,
  type CaptionLook,
  type StylePatch,
} from '../../../../src/lib/textStyle';
import type { KeywordPick } from '../../../../src/lib/types';
import { promptText, showActionSheet } from '../../ActionSheet';
import { call, fail, useEngine } from '../../engine';
import { say } from '../../Messages';
import { FIXED_TEXT, color, font, liquidGlass } from '../../theme';
import type { Clip, Project, Track } from '../../types';
import { deleteOwnStyle, loadOwnStyles, renameOwnStyle, saveOwnStyle, sharedLook, useOwnStyles } from '../captions';
import { Switch } from '../controls';
import { ChipRow, ColorRow, LockNote, PanelBody, PanelTabs, SideRow, SliderRow, usePanelEdge } from '../parts';
import { useEditorWidth, useLock, usePanelState } from '../state';
import { addOwnThing } from '../../team/items';
import { useTeamStyles } from '../../team/looks';
import { TeamMark } from '../../team/parts';
import { canvasUnit, changing, distinct, editNext, scaleStyle, useDrawnTexts, useSamples, type CaptionPreset } from '../styles';
import { AnimationRows, ClipPlace, PlaceRows, usePlaces, type Place } from './TextPlace';
import { StyleControls } from './TextStyle';

/** The engine's caption styles in the design's order: the one new captions start in, then its four, under the names it gives them. */
const FIRST: [string, string][] = [
  [CAPTION_STYLES[0].name, CAPTION_STYLES[0].name],
  ['Pop art', 'Pop'],
  ['Box', 'Box'],
  ['Karaoke', 'Karaoke'],
  ['Clean', 'Clean'],
];

const HIGHLIGHTS = ['#ffffff', '#ffe14d', '#30d158', '#ff6482', '#64d2ff'];
const START_COLOR = CAPTION_STYLES[0].style.keywords?.color ?? KEYWORD_COLOR;
/** One yellow: that of new captions, or the engine's for captions that have it. */
const keyColors = (value: string) => [value.toLowerCase() === KEYWORD_COLOR ? KEYWORD_COLOR : START_COLOR, '#ffffff', '#30d158', '#ff6482', '#64d2ff'];

const PLACES = [
  { label: 'Top', y: -0.3 },
  { label: 'Middle', y: 0 },
  { label: 'Lower', y: 0.15 },
  { label: 'Bottom', y: 0.32 },
];
const homeOf = (project: Project): Place => ({ x: 0, ...captionPlace(project.canvas), rotation: 0, opacity: 1 });

/** The preview, the panel's head, languages and tabs, and what is under the panel. */
const REST = 440;

const SAMPLE = 'the takeoff';
const TILE_GAP = 8;

export const lookOf = (preset: CaptionPreset): CaptionLook => ({
  style: preset.style,
  animIn: preset.animIn ?? null,
  animOut: preset.animOut ?? null,
});

const NONE: CaptionPreset[] = [];

type Tile = { preset: CaptionPreset; label: string; own: boolean; /** The team that shares it. */ team?: string };

/** The styles a captions track can take: the built-in ones, then the user's own. */
function tilesFor(own: CaptionPreset[], translation: boolean): Tile[] {
  const built = builtInStyles(translation).map((preset) => ({
    preset: forTrack(preset, translation, false),
    label: FIRST.find(([name]) => name === preset.name)?.[1] ?? preset.name,
    own: false,
  }));
  const rank = ({ preset }: Tile) => (FIRST.findIndex(([name]) => name === preset.name) + FIRST.length + 1) % (FIRST.length + 1);
  const mine = own.map((preset) => ({ preset: forTrack(preset, translation, true), label: preset.name, own: true }));
  return [...built.sort((a, b) => rank(a) - rank(b)), ...mine];
}

type Tab = 'style' | 'text' | 'words' | 'position' | 'animation';

/**
 * How the captions of `track` look, or with `alone` the selected one: their styles, every control of their text, their key
 * words, their place and their animations. A translation has no spoken words, so nothing lights up or is a key word in it.
 * `wordRows` and `placeRows` are what the panel adds to those tabs.
 */
export function CaptionLookTabs({
  project,
  track,
  selected,
  alone,
  opened = 'style',
  off,
  wordRows,
  placeRows,
}: {
  project: Project;
  track: Track;
  /** The caption whose values the controls show. */
  selected?: Clip;
  alone?: boolean;
  opened?: Tab;
  /** The controls wait, as while the captions are made again. */
  off?: boolean;
  wordRows?: ReactNode;
  placeRows?: ReactNode;
}) {
  const lock = useLock();
  const [tab, setTab] = usePanelState<Tab>('captionLook.tab', opened);
  const clip = alone && selected ? selected : null;
  const clips = useMemo(() => (clip ? [clip] : track.clips), [clip, track.clips]);
  const texts = useDrawnTexts(clips, selected);
  const unit = canvasUnit(project.canvas);
  const spoken = !track.translation;
  const { id } = track;
  const clipId = clip?.id ?? null;
  const restyle = useMemo(
    () =>
      changing((now: Project, patch: StylePatch, timeUs, moving) => {
        if (clipId === null) {
          const captions = now.tracks.find((t) => t.id === id);
          if (!captions) return [];
          // While the finger moves only the caption on screen shows, and there may be thousands.
          const clips = moving ? captions.clips.filter((c) => c.startUs <= timeUs && timeUs < c.startUs + c.durationUs) : captions.clips;
          return restyleCaptionEdits({ ...captions, clips }, patch, timeUs);
        }
        const one = findClip(now, clipId)?.clip;
        return one ? restyleClip(one, patch, timeUs) : [];
      }),
    [id, clipId],
  );
  const pick = (look: CaptionLook) =>
    editNext((now) => {
      if (clipId === null) return captionLookCmds(now, look, id) ?? [];
      const one = findClip(now, clipId)?.clip;
      return one ? captionLookEdits(one, look, canvasUnit(now.canvas)) : [];
    }).catch(fail);
  if (texts.length === 0) return null;
  const [{ style }] = texts;
  const { differ, all } = across(
    style,
    texts.map((t) => t.style),
  );
  const shown = tab === 'words' && !spoken ? 'style' : tab;
  return (
    <>
      <PanelTabs
        tabs={[
          { id: 'style', label: 'Style' },
          { id: 'text', label: 'Text' },
          ...(spoken ? [{ id: 'words' as const, label: 'Words' }] : []),
          { id: 'position', label: 'Position' },
          { id: 'animation', label: 'Animation' },
        ]}
        value={shown}
        onChange={setTab}
        label="Captions"
      />
      <LockNote reason={lock} />
      <View pointerEvents={lock || off ? 'none' : 'auto'} style={(lock || off) && styles.off}>
        <PanelBody rest={REST}>
          {shown === 'style' && (
            <>
              <StyleTiles project={project} clips={clips} translation={!spoken} onPick={pick} />
              {spoken && (
                <ColorRow
                  label="Highlight"
                  colors={HIGHLIGHTS}
                  value={differ((s) => s.highlight) ? null : (style.highlight ?? null)}
                  none={{ on: all((s) => !s.highlight), onPick: () => restyle.onChange({ highlight: null }) }}
                  onMove={(highlight) => restyle.onMove({ highlight })}
                  onPick={(highlight, key) => restyle.onChange({ highlight }, key)}
                />
              )}
            </>
          )}
          {shown === 'text' && <StyleControls texts={texts} unit={unit} {...restyle} />}
          {shown === 'words' && (
            <>
              <ChipRow<KeywordPick | 'off'>
                label="Key words"
                items={KEYWORD_PICKS}
                current={differ((s) => s.keywords?.pick ?? 'off') ? null : (style.keywords?.pick ?? 'off')}
                onPick={(pick) => restyle.onChange(keyPickPatch(pick === 'off' ? null : pick))}
              />
              {(all((s) => !!s.keywords?.pick) || markedByHand(clips)) && (
                <>
                  <ColorRow
                    label="Key word color"
                    colors={keyColors(style.keywords?.color ?? KEYWORD_COLOR)}
                    value={differ((s) => s.keywords?.color ?? KEYWORD_COLOR) ? null : (style.keywords?.color ?? KEYWORD_COLOR)}
                    onMove={(c) => restyle.onMove(keyColorPatch(c))}
                    onPick={(c, key) => restyle.onChange(keyColorPatch(c), key)}
                  />
                  <Switch
                    within
                    label="On a line of their own"
                    on={texts.map((t) => !!t.style.keywords?.line)}
                    onChange={(on) => restyle.onChange(keyLinePatch(on ? {} : null))}
                  />
                  {all((s) => !!s.keywords?.line) && (
                    <SliderRow
                      label="Key word size"
                      value={Math.round((style.keywords?.line?.size ?? KEY_LINE.size) * 100)}
                      min={100}
                      max={400}
                      step={5}
                      mixed={differ((s) => s.keywords?.line?.size)}
                      format={(v) => `${v}%`}
                      onMove={(v) => restyle.onMove(keyLinePatch({ size: v / 100 }))}
                      onDone={(v, key) => restyle.onChange(keyLinePatch({ size: v / 100 }), key)}
                    />
                  )}
                </>
              )}
              {wordRows}
            </>
          )}
          {shown === 'position' && (
            <>
              {clip ? (
                <ClipPlace clip={clip} presets={PLACES} home={homeOf(project)} />
              ) : (
                <EveryPlace track={track} home={homeOf(project)} />
              )}
              {placeRows}
            </>
          )}
          {shown === 'animation' && <AnimationRows clips={clips} />}
        </PanelBody>
      </View>
    </>
  );
}

function EveryPlace({ track, home }: { track: Track; home: Place }) {
  const { id, clips } = track;
  const places = usePlaces(clips);
  const keyed = clips.filter((c) => c.keyframes.length > 0).length;
  const change = useMemo(
    () =>
      changing((now: Project, transform: Partial<Place>) =>
        now.tracks.some((t) => t.id === id) ? [{ type: 'restyleTrack', trackId: id, transform }] : [],
      ),
    [id],
  );
  const note =
    keyed === 0
      ? null
      : keyed === clips.length
        ? 'Every caption has keyframes, which decide where it is.'
        : `${keyed} ${keyed === 1 ? 'caption' : 'captions'} with keyframes keep their own position.`;
  return (
    <>
      <PlaceRows places={places} presets={PLACES} home={home} disabled={places.length === 0} {...change} />
      <LockNote reason={note} />
    </>
  );
}

/** This caption's words, a tap on one making it a key word or plain again whatever the pick says; or why none can be. */
export function KeyWords({ clip }: { clip: Clip }) {
  const keys = captionKeys(clip);
  const content = clip.content.type === 'text' ? clip.content : null;
  if (!content) return null;
  if (!keys) {
    const asked = !!content.words?.length || !!content.style.keywords?.pick || !!content.style.highlight;
    return <LockNote reason={asked ? unlitReason(clip, content.text) : null} />;
  }
  const mark = (word: number) =>
    editNext((project) => {
      const now = findClip(project, clip.id)?.clip;
      const ref = now && captionKeys(now)?.refs[word];
      return ref ? keyWordEdits([ref], !ref.key) : [];
    }).catch(fail);
  return (
    <SideRow label="Key words">
      {() =>
        keys.words.map((w, i) => {
          const { key } = keys.refs[i];
          return (
            <Pressable
              key={i}
              accessibilityRole="checkbox"
              accessibilityLabel={`${w.text}, key word`}
              accessibilityState={{ checked: key }}
              hitSlop={{ top: 4, bottom: 4 }}
              onPress={() => mark(i)}
              style={[styles.word, key && { borderColor: keys.color }]}>
              <Text style={[styles.wordLabel, key && keyAsText(keys.color) && { color: keys.color }]}>{w.text}</Text>
            </Pressable>
          );
        })
      }
    </SideRow>
  );
}

/** Style tiles over the frame under the playhead, the one every caption of `clips` has marked, then Save look. A long
 * press on one of the user's own renames or deletes it. */
export function StyleTiles({
  project,
  clips,
  translation,
  current,
  look,
  onPick,
}: {
  project: Project;
  /** The captions the styles are for; none before there are some. */
  clips: Clip[];
  translation: boolean;
  /** The style that waits for captions, and the look it stands for. */
  current?: string;
  look?: CaptionLook;
  onPick: (look: CaptionLook, name: string) => void;
}) {
  const width = useEditorWidth();
  const mine = useOwnStyles((s) => s.styles) ?? NONE;
  useEffect(() => {
    loadOwnStyles().then((why) => why && fail(why));
  }, []);
  const { team, styles: shared } = useTeamStyles();
  const [ownShown, setOwnShown] = useState(false);
  /** In a video of a team its styles come first and one's own wait behind a tile, unless the captions have one. */
  const folded = !!team && mine.length > 0 && !ownShown;
  const tiles = useMemo(() => {
    const all = tilesFor(mine, translation);
    if (!team) return all;
    const theirs = shared.map(({ look }): Tile => ({ preset: forTrack(look, translation, true), label: look.name, own: false, team: team.name }));
    return [...theirs, ...(folded ? [] : all.filter((t) => t.own)), ...all.filter((t) => !t.own)];
  }, [mine, translation, team, shared, folded]);
  const ownAt = folded ? shared.length : -1;
  const worn = clips[0]?.content.type === 'text' ? clips[0].content.style : null;
  const samples = useSamples(
    tiles.map(({ preset: { style } }) => [SAMPLE, worn ? { ...presetOver(style, worn, 1), maxWidth: style.maxWidth } : style]),
    42,
    1,
  );
  const frame = useFrame(project);
  const unit = canvasUnit(project.canvas);
  const looks = useMemo(
    () =>
      distinct(clips.flatMap((c) => (c.content.type === 'text' ? [{ style: c.content.style, animIn: c.animIn, animOut: c.animOut }] : []))),
    [clips],
  );
  const chosen = (preset: CaptionPreset) =>
    looks.length > 0 ? looks.every((l) => isLook(preset, l.style, l.animIn, l.animOut, unit)) : preset.name === current;
  const captionY = clips[0]?.content.type === 'text' ? clips[0].content.transform.y : captionPlace(project.canvas).y;
  const edge = usePanelEdge();
  const tile = (width - (liquidGlass ? 24 : 0) - 2 * edge - 3 * TILE_GAP) / 4;

  const save = () => {
    const now = look ?? sharedLook(clips);
    if (!now) return;
    const taken = (n: number) => mine.some((s) => s.name.toLowerCase() === `my style ${n}`);
    let n = 1;
    while (taken(n)) n++;
    askName('Save this look', `My style ${n}`, (name) =>
      saveOwnStyle({ ...now, name, style: look ? now.style : scaleStyle(now.style, 1 / unit) }),
    );
  };
  const change = (preset: CaptionPreset) =>
    showActionSheet(
      {
        title: preset.name,
        options: ['Rename', 'Delete', ...(team ? [`Add to ${team.name}`] : []), 'Cancel'],
        destructiveButtonIndex: 1,
        cancelButtonIndex: team ? 3 : 2,
        userInterfaceStyle: 'dark',
      },
      (index) => {
        if (index === 2 && team) void addOwnThing(team, `caption-style:${preset.name}`, preset.name, false);
        if (index === 0) askName('Rename style', preset.name, (to) => (to === preset.name ? null : renameOwnStyle(preset.name, to)));
        if (index === 1) remove(preset.name);
      },
    );
  const ownTile = (
    <Pressable
      key="own"
      accessibilityRole="button"
      accessibilityLabel={`Show your ${mine.length} styles`}
      onPress={() => setOwnShown(true)}
      style={[styles.tile, { width: tile }]}>
      <View style={[styles.swatch, styles.save]}>
        <Text style={styles.ownCount}>{mine.length}</Text>
      </View>
      <Text numberOfLines={1} adjustsFontSizeToFit minimumFontScale={0.8} maxFontSizeMultiplier={FIXED_TEXT} style={styles.tileLabel}>
        Your styles
      </Text>
    </Pressable>
  );
  return (
    <SideRow>
      {(reveal) => (
        <>
          {tiles.map(({ preset, label, own, team: from }, i) => {
            const on = chosen(preset);
            const tileOf = (
              <Pressable
                key={`${from ?? own} ${preset.name}`}
                accessibilityRole="radio"
                accessibilityLabel={label}
                accessibilityState={{ selected: on }}
                accessibilityActions={own ? [{ name: 'activate' }, { name: 'longpress', label: 'Rename or delete' }] : undefined}
                onAccessibilityAction={(e) =>
                  e.nativeEvent.actionName === 'longpress' ? change(preset) : onPick(lookOf(preset), preset.name)
                }
                onPress={() => onPick(lookOf(preset), preset.name)}
                onLongPress={own ? () => change(preset) : undefined}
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
                  {from && (
                    <View style={styles.from}>
                      <TeamMark name={from} size={15} />
                    </View>
                  )}
                </View>
                <Text
                  numberOfLines={1}
                  adjustsFontSizeToFit
                  minimumFontScale={0.8}
                  maxFontSizeMultiplier={FIXED_TEXT}
                  style={[styles.tileLabel, on && styles.tileLabelOn]}>
                  {label}
                </Text>
              </Pressable>
            );
            return i === ownAt ? [ownTile, tileOf] : tileOf;
          })}
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Save this look as a style"
            onPress={save}
            style={[styles.tile, { width: tile }]}>
            <View style={[styles.swatch, styles.save]}>
              <Plus size={18} color={color.muted} />
            </View>
            <Text numberOfLines={1} adjustsFontSizeToFit minimumFontScale={0.8} maxFontSizeMultiplier={FIXED_TEXT} style={styles.tileLabel}>
              Save look
            </Text>
          </Pressable>
        </>
      )}
    </SideRow>
  );
}

/** Asks for a style's name and asks again, with the reason, while it cannot be used. */
function askName(title: string, value: string, done: (name: string) => Promise<string | null> | null, why?: string) {
  promptText(title, why, value, 'Save', async (name) => {
    const refused = name && (await done(name));
    if (refused) askName(title, name, done, refused);
  });
}

async function remove(name: string) {
  const style = useOwnStyles.getState().styles?.find((s) => s.name === name);
  const why = await deleteOwnStyle(name);
  if (why) return fail(why);
  if (style) say(`Deleted “${name}”.`, { label: 'Undo', run: () => saveOwnStyle(style).then((refused) => refused && fail(refused)) });
}

/** The video under the playhead without its texts, for the tiles. */
export function useFrame(project: Project) {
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

const styles = StyleSheet.create({
  off: { opacity: 0.4 },
  word: {
    minHeight: 36,
    borderRadius: 18,
    paddingHorizontal: 14,
    borderWidth: 1.5,
    borderColor: 'transparent',
    backgroundColor: color.raised,
    justifyContent: 'center',
  },
  wordLabel: { color: color.fg, fontFamily: font.medium, fontSize: 14 },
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
  from: { position: 'absolute', top: 5, left: 5 },
  ownCount: { color: color.muted, fontFamily: font.semibold, fontSize: 17, fontVariant: ['tabular-nums'] },
  save: { backgroundColor: 'transparent', borderWidth: 1, borderStyle: 'dashed', borderColor: '#ffffff2a' },
  tileEdge: { ...StyleSheet.absoluteFill, borderRadius: 12, borderWidth: 1, borderColor: '#ffffff1a' },
  tileEdgeOn: { borderWidth: 2, borderColor: color.accent },
  sample: { width: '92%', height: 22 },
  tileLabel: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  tileLabelOn: { color: color.fg, fontFamily: font.semibold },
});
