import { Image } from 'expo-image';
import { useEffect, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { create } from 'zustand';

import { call, edit, message, useEngine } from '../../engine';
import { color, font, timecode } from '../../theme';
import type { Project } from '../../types';
import type { StickerCatalog, StickerItem } from '../../../../src/lib/types';
import { LockNote, PanelFrame, PanelHead, PanelTabs } from '../parts';
import { TEXT_EDIT, openPanel, select } from '../state';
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

async function loadThumbs(keys: string[], px: number) {
  const missing = keys.filter((k) => !useStickers.getState().thumbs[`${k}@${px}`]);
  if (!missing.length) return;
  const urls = await call<string[]>('stickerThumbs', { keys: missing, px });
  useStickers.setState((s) => ({ thumbs: { ...s.thumbs, ...Object.fromEntries(missing.map((k, i) => [`${k}@${px}`, urls[i]])) } }));
}

const playhead = () => useEngine.getState().transport.tUs;
const fail = (e: unknown) => useEngine.setState({ error: message(e) });

let adds = 0;

/** Adds the style's text at the playhead with the style's animations, as one undo step, and selects it. */
async function addText(preset: TextPreset, project: Project) {
  const key = `text-style:${++adds}`;
  const style = scaleStyle(preset.style, canvasUnit(project.canvas));
  const added = await edit([{ type: 'addText', startUs: playhead(), text: preset.text, style }], key);
  const clipId = added.select[0];
  if (!clipId) return;
  if (preset.animIn || preset.animOut) {
    await edit(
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
}

const addSticker = (key: string) =>
  call('addSticker', { key, startUs: playhead(), epoch: useEngine.getState().snapshot?.sessionEpoch })
    .then(() => {})
    .catch(fail);

export function TextTool({ project }: { project: Project }) {
  const [tab, setTab] = useState<Tab>('text');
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
  const stickers = useStickers((s) => s.catalog)?.groups[0]?.items.slice(0, 6) ?? [];
  const [width, setWidth] = useState(0);
  const tile = width > 0 ? (width - 3 * 8) / 4 : 0;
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
      <View style={styles.peek}>
        <Text style={styles.peekTitle}>Stickers</Text>
        {stickers.map((item) => (
          <StickerTile key={item.key} item={item} size={36} />
        ))}
      </View>
    </>
  );
}

function StickerTile({ item, size }: { item: StickerItem; size: number }) {
  const px = size * 2;
  const url = useStickers((s) => s.thumbs[`${item.key}@${px}`]);
  useEffect(() => {
    loadThumbs([item.key], px).catch(() => {});
  }, [item.key, px]);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`Add ${item.name}`}
      onPress={() => addSticker(item.key)}
      style={[styles.sticker, { width: size, height: size, borderRadius: size > 40 ? 10 : 8 }]}>
      {url && <Image source={{ uri: url }} contentFit="contain" style={{ width: size * 0.56, height: size * 0.56 }} />}
    </Pressable>
  );
}

function StickerGrid() {
  const items = useStickers((s) => s.catalog)?.groups[0]?.items;
  useEffect(() => {
    if (items?.length)
      loadThumbs(
        items.map((i) => i.key),
        112,
      ).catch(() => {});
  }, [items]);
  return (
    <View style={styles.wrap}>
      {items?.map((item) => (
        <StickerTile key={item.key} item={item} size={56} />
      ))}
    </View>
  );
}

function EmojiGrid() {
  const groups = useStickers((s) => s.catalog)?.groups.slice(1) ?? [];
  const [group, setGroup] = useState(0);
  const items = groups[group]?.items;
  useEffect(() => {
    if (items?.length)
      loadThumbs(
        items.map((i) => i.key),
        72,
      ).catch(() => {});
  }, [items]);
  return (
    <>
      <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.chips}>
        {groups.map((g, i) => (
          <Pressable
            key={g.name}
            accessibilityRole="tab"
            accessibilityState={{ selected: i === group }}
            onPress={() => setGroup(i)}
            style={[styles.chip, i === group && styles.chipOn]}>
            <Text style={[styles.chipLabel, i === group && styles.chipLabelOn]}>{g.name}</Text>
          </Pressable>
        ))}
      </ScrollView>
      <ScrollView style={styles.emoji} contentContainerStyle={styles.wrap} showsVerticalScrollIndicator={false}>
        {items?.map((item) => (
          <Emoji key={item.key} item={item} />
        ))}
      </ScrollView>
    </>
  );
}

function Emoji({ item }: { item: StickerItem }) {
  const url = useStickers((s) => s.thumbs[`${item.key}@72`]);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`Add ${item.name}`}
      onPress={() => addSticker(item.key)}
      style={styles.emojiTile}>
      {url && <Image source={{ uri: url }} contentFit="contain" style={styles.emojiPicture} />}
    </Pressable>
  );
}

const TILE = 60;

const styles = StyleSheet.create({
  body: { gap: 12 },
  off: { opacity: 0.4 },
  presets: { maxHeight: 2 * (TILE + 6 + 14) + 8 },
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
  peek: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  peekTitle: { flex: 1, color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  sticker: { backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  wrap: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  chips: { gap: 6 },
  chip: { height: 30, paddingHorizontal: 12, borderRadius: 15, backgroundColor: color.raised, justifyContent: 'center' },
  chipOn: { backgroundColor: color.fg },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  chipLabelOn: { color: '#000' },
  emoji: { maxHeight: 176 },
  emojiTile: { width: 40, height: 40, alignItems: 'center', justifyContent: 'center' },
  emojiPicture: { width: 30, height: 30 },
});
