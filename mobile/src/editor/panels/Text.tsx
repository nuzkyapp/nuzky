import { Image } from 'expo-image';
import { Search, X } from 'lucide-react-native';
import { useEffect, useMemo, useState } from 'react';
import { Keyboard, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { create } from 'zustand';

import { TONES, toned, type SkinTone } from '../../../../src/lib/emoji';
import type { StickerCatalog, StickerItem } from '../../../../src/lib/types';
import { acceptLate, call, edit, fail, playhead, sessionEpoch, useEngine } from '../../engine';
import { useRoom } from '../../layout';
import { useKeyboardHeight } from '../../phone';
import { setSettings, useSettings } from '../../settings';
import { choice, color, field, font, timecode } from '../../theme';
import type { Project, Snapshot } from '../../types';
import { selectMade } from '../clipActions';
import { KeyboardRoom, LockNote, PanelFrame, PanelHead, PanelTabs, SideRow } from '../parts';
import { TEXT_EDIT, openPanel, select, usePanelSlot, usePanelState } from '../state';
import { passEntry } from '../steps';
import { canvasUnit, scaleStyle, useLock, usePresets, useSamples, type TextPreset } from '../styles';
import { ShapeGrid } from './Shape';

type Tab = 'text' | 'stickers' | 'emoji' | 'shapes';

const TABS: { id: Tab; label: string }[] = [
  { id: 'text', label: 'Text' },
  { id: 'stickers', label: 'Stickers' },
  { id: 'emoji', label: 'Emoji' },
  { id: 'shapes', label: 'Shapes' },
];

/** Sticker pictures drawn by the engine, by key and size, as data URLs. */
const useStickers = create<{ catalog: StickerCatalog | null; thumbs: Record<string, string> }>(() => ({ catalog: null, thumbs: {} }));

function loadCatalog() {
  if (!useStickers.getState().catalog)
    call<StickerCatalog>('stickers').then(
      (catalog) => useStickers.setState({ catalog }),
      () => {},
    );
}

/** The side of a sticker's tile; its picture is drawn at twice that. */
const STICKER = 56;

const drawing = new Set<string>();
/** How many pictures one call draws, so the first ones of a long group show at once and other calls get their turn. */
const DRAWN = 40;

async function loadThumbs(keys: string[], px: number) {
  const of = (key: string) => `${key}@${px}`;
  const missing = keys.filter((k) => !useStickers.getState().thumbs[of(k)] && !drawing.has(of(k)));
  missing.forEach((k) => drawing.add(of(k)));
  try {
    for (let i = 0; i < missing.length; i += DRAWN) {
      const some = missing.slice(i, i + DRAWN);
      const urls = await call<string[]>('stickerThumbs', { keys: some, px });
      useStickers.setState((s) => ({ thumbs: { ...s.thumbs, ...Object.fromEntries(some.map((k, j) => [of(k), urls[j]])) } }));
    }
  } finally {
    missing.forEach((k) => drawing.delete(of(k)));
  }
}

let adds = 0;

/** Adds the style's text at the playhead with the style's animations, as one undo step, and selects it. */
async function addText(preset: TextPreset, project: Project) {
  const key = `text-style:${++adds}`;
  const style = scaleStyle(preset.style, canvasUnit(project.canvas));
  const added = await edit([{ type: 'addText', startUs: playhead(), text: preset.text, style }], key);
  const clipId = added.select[0];
  if (!clipId) return;
  let done = added;
  if (preset.animIn || preset.animOut) {
    done = await edit(
      [
        { type: 'setAnimation', clipId, slot: 'in', animation: preset.animIn ?? null },
        { type: 'setAnimation', clipId, slot: 'out', animation: preset.animOut ?? null },
      ],
      key,
    );
  }
  const track = added.project.tracks.find((t) => t.clips.some((c) => c.id === clipId));
  if (!track) return;
  select({ trackId: track.id, clipId });
  openPanel(TEXT_EDIT);
  passEntry(done, [clipId]);
}

let adding = false;

/** Adds the sticker or emoji at the playhead and selects it. */
async function addSticker(key: string) {
  if (adding) return;
  adding = true;
  try {
    const done = await call<Snapshot>('addSticker', { key, startUs: playhead(), epoch: sessionEpoch() });
    if (!acceptLate(done)) return;
    Keyboard.dismiss();
    selectMade(done);
  } catch (e) {
    fail(e);
  } finally {
    adding = false;
  }
}

export function TextTool({ project }: { project: Project }) {
  const [tab, setTab] = usePanelState<Tab>('text.tab', 'text');
  const lock = useLock();
  useEffect(loadCatalog, []);
  return (
    <PanelFrame>
      <TextHead />
      <PanelTabs tabs={TABS} value={tab} onChange={setTab} label="Add" />
      <LockNote reason={lock} />
      <View pointerEvents={lock ? 'none' : 'auto'} style={[styles.body, lock && styles.off]}>
        {tab === 'text' && <TextStyles project={project} />}
        {tab === 'stickers' && <StickerGrid />}
        {tab === 'emoji' && <EmojiGrid />}
        {tab === 'shapes' && <ShapeGrid />}
      </View>
    </PanelFrame>
  );
}

function TextHead() {
  const at = useEngine((s) => timecode(s.transport.tUs));
  return <PanelHead title="Text" detail={`At ${at}`} mono />;
}

function TextStyles({ project }: { project: Project }) {
  const presets = usePresets()?.texts ?? null;
  const samples = useSamples(presets && presets.map((p) => ['Aa', p.style]), 66);
  const [width, setWidth] = useState(0);
  const tile = width > 0 ? Math.floor((width - 3 * 8) / 4) : 0;
  return (
    <>
      <ScrollView
        style={styles.presets}
        contentContainerStyle={styles.grid}
        showsVerticalScrollIndicator={false}
        onLayout={(e) => setWidth(e.nativeEvent.layout.width)}>
        {presets?.map((preset, i) => (
          <Pressable
            key={preset.name}
            accessibilityRole="button"
            accessibilityLabel={`Add ${preset.name} text`}
            onPress={() => addText(preset, project).catch(fail)}
            style={[styles.preset, { width: tile }]}>
            <View style={styles.presetTile}>
              {samples[i] && <Image source={{ uri: samples[i] }} cachePolicy="none" contentFit="contain" style={styles.sample} />}
            </View>
            <Text numberOfLines={1} style={styles.presetName}>
              {preset.name}
            </Text>
          </Pressable>
        ))}
      </ScrollView>
    </>
  );
}

function StickerTile({ item }: { item: StickerItem }) {
  const url = useStickers((s) => s.thumbs[`${item.key}@${2 * STICKER}`]);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`Add ${item.name}`}
      onPress={() => addSticker(item.key)}
      style={styles.sticker}>
      {url && <Image source={{ uri: url }} contentFit="contain" style={{ width: STICKER * 0.56, height: STICKER * 0.56 }} />}
    </Pressable>
  );
}

function StickerGrid() {
  const items = useStickers((s) => s.catalog)?.groups[0]?.items;
  useEffect(() => {
    if (items?.length)
      loadThumbs(
        items.map((i) => i.key),
        2 * STICKER,
      ).catch(() => {});
  }, [items]);
  return (
    <View style={styles.wrap}>
      {items?.map((item) => (
        <StickerTile key={item.key} item={item} />
      ))}
    </View>
  );
}

/** Emoji to add: those found by name or keyword, or one group at a time, in the skin tone chosen last. */
function EmojiGrid() {
  const catalog = useStickers((s) => s.catalog);
  const tone = useSettings((s) => s.skinTone);
  const groups = useMemo(() => catalog?.groups.filter((g) => g.items.some((i) => i.emoji !== null)) ?? [], [catalog]);
  const byKey = useMemo(() => new Map(groups.flatMap((g) => g.items.map((i) => [i.key, i] as const))), [groups]);
  const [group, setGroup] = useState(0);
  const [query, setQuery] = usePanelState('text.query', '');
  const [found, setFound] = useState<StickerItem[] | null>(null);
  const [toning, setToning] = useState(false);
  const list = useEmojiList();
  const asked = query.trim();
  useEffect(() => {
    if (!asked) return setFound(null);
    let live = true;
    call<string[]>('searchStickers', { query: asked }).then(
      (keys) => live && setFound(keys.flatMap((k) => byKey.get(k) ?? [])),
      (e) => live && fail(e),
    );
    return () => {
      live = false;
    };
  }, [asked, byKey]);
  const items = asked ? found : groups[group]?.items;
  useEffect(() => {
    if (items?.length)
      loadThumbs(
        items.map((i) => toned(i, tone)),
        EMOJI_PX,
      ).catch(() => {});
  }, [items, tone]);
  return (
    <>
      <View style={styles.find}>
        <View style={styles.search}>
          <Search size={16} color={color.muted} />
          <TextInput
            accessibilityLabel="Search emoji"
            value={query}
            onChangeText={setQuery}
            placeholder="Search emoji"
            placeholderTextColor={color.muted}
            autoCorrect={false}
            returnKeyType="search"
            keyboardAppearance="dark"
            selectionColor={color.accent}
            style={styles.searchField}
          />
          {query !== '' && (
            <Pressable accessibilityRole="button" accessibilityLabel="Clear the search" hitSlop={14} onPress={() => setQuery('')}>
              <X size={16} color={color.muted} />
            </Pressable>
          )}
        </View>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`Skin tone, ${TONES[tone].name}`}
          accessibilityState={{ expanded: toning }}
          hitSlop={4}
          onPress={() => setToning(!toning)}
          style={[styles.toneButton, toning && styles.toneOpen]}>
          <View style={[styles.tone, { backgroundColor: TONES[tone].color }]} />
        </Pressable>
      </View>
      {toning ? (
        <View accessibilityRole="radiogroup" accessibilityLabel="Skin tone" style={styles.tones}>
          {TONES.map(({ name, color: fill }, i) => (
            <Pressable
              key={name}
              accessibilityRole="radio"
              accessibilityLabel={name}
              accessibilityState={{ selected: i === tone }}
              onPress={() => {
                setSettings({ skinTone: i as SkinTone });
                setToning(false);
              }}
              style={styles.toneChoice}>
              <View style={[styles.toneRing, i === tone && styles.toneRingOn]}>
                <View style={[styles.tone, { backgroundColor: fill }]} />
              </View>
            </Pressable>
          ))}
        </View>
      ) : (
        !asked && (
          <SideRow gap={6}>
            {(reveal) =>
              groups.map((g, i) => (
                <Pressable
                  key={g.name}
                  accessibilityRole="tab"
                  accessibilityState={{ selected: i === group }}
                  hitSlop={{ top: 7, bottom: 7 }}
                  onPress={() => setGroup(i)}
                  onLayout={i === group ? reveal : undefined}
                  style={[styles.chip, choice.chip, i === group && choice.on]}>
                  <Text style={[styles.chipLabel, choice.label, i === group && choice.labelOn]}>{g.name}</Text>
                </Pressable>
              ))
            }
          </SideRow>
        )
      )}
      <ScrollView
        keyboardShouldPersistTaps="handled"
        style={{ height: list }}
        contentContainerStyle={styles.wrap}
        showsVerticalScrollIndicator={false}>
        {items?.map((item) => (
          <Emoji key={item.key} name={item.name} emoji={toned(item, tone)} />
        ))}
        {items?.length === 0 && <Text style={styles.nothing}>No emoji match “{asked}”.</Text>}
      </ScrollView>
      <KeyboardRoom />
    </>
  );
}

const EMOJI_PX = 72;
const EMOJI_TILE = 40;
const EMOJI_LIST = 176;
/** The editor's top bar and the panel around the list of emoji, which stay on the screen over the keyboard. */
const EMOJI_AROUND = 262;
/** What stands over the list in a panel that fills its slot. */
const EMOJI_HEAD = 168;

/** How tall the list of emoji is: a low phone with the keyboard up has less room for it. */
function useEmojiList() {
  const { width, height } = useRoom();
  const insets = useSafeAreaInsets();
  const keyboard = useKeyboardHeight();
  const slot = usePanelSlot();
  if (slot) return Math.max(EMOJI_TILE, slot.height - EMOJI_HEAD);
  if (!keyboard || width > height) return EMOJI_LIST;
  return Math.max(EMOJI_TILE, Math.min(EMOJI_LIST, height - keyboard - insets.top - EMOJI_AROUND));
}

function Emoji({ name, emoji }: { name: string; emoji: string }) {
  const url = useStickers((s) => s.thumbs[`${emoji}@${EMOJI_PX}`]);
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={`Add ${name}`} onPress={() => addSticker(emoji)} style={styles.emojiTile}>
      {url && <Image source={{ uri: url }} contentFit="contain" style={styles.emojiPicture} />}
    </Pressable>
  );
}

const TILE = 60;

const styles = StyleSheet.create({
  body: { gap: 12 },
  off: { opacity: 0.4 },
  // Two rows and most of the third, which says that there are more.
  presets: { maxHeight: 2 * (TILE + 6 + 14 + 8) + 60 },
  grid: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  preset: { alignItems: 'center', gap: 6 },
  presetTile: {
    alignSelf: 'stretch',
    height: TILE,
    borderRadius: 12,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
    paddingHorizontal: 6,
  },
  presetName: { color: color.muted, fontFamily: font.medium, fontSize: 11, lineHeight: 14 },
  sample: { width: '100%', height: 30 },
  sticker: {
    width: STICKER,
    height: STICKER,
    borderRadius: 10,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  wrap: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  chip: { height: 30, paddingHorizontal: 12, borderRadius: 15, justifyContent: 'center' },
  chipLabel: { fontFamily: font.medium, fontSize: 12 },
  emojiTile: { width: EMOJI_TILE, height: EMOJI_TILE, alignItems: 'center', justifyContent: 'center' },
  find: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  search: {
    ...field.box,
    flex: 1,
    minHeight: 36,
    paddingHorizontal: 12,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 8,
  },
  searchField: { flex: 1, paddingVertical: 8, color: color.fg, fontFamily: font.regular, fontSize: 15 },
  toneButton: { width: 36, height: 36, borderRadius: 18, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  toneOpen: { backgroundColor: color.accentTint },
  tone: { width: 20, height: 20, borderRadius: 10 },
  tones: { height: 30, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  toneChoice: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  toneRing: {
    width: 30,
    height: 30,
    borderRadius: 15,
    borderWidth: 2,
    borderColor: 'transparent',
    alignItems: 'center',
    justifyContent: 'center',
  },
  toneRingOn: { borderColor: color.fg },
  nothing: { paddingTop: 12, color: color.muted, fontFamily: font.regular, fontSize: 13 },
  emojiPicture: { width: 30, height: 30 },
});
