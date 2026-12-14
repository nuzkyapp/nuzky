import { Image } from 'expo-image';
import { Check, Plus } from 'lucide-react-native';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Alert, Keyboard, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';

import { edit, message, useEngine } from '../../engine';
import { Glass } from '../../Glass';
import { color, font, liquidGlass } from '../../theme';
import type { Project } from '../../types';
import { KeyboardRoom, LockNote, SliderRow } from '../parts';
import { openPanel, useEditorWidth } from '../state';
import {
  ANIMATIONS,
  ANIMATION_US,
  addFont,
  canvasUnit,
  presetOver,
  useFonts,
  useLock,
  usePresets,
  useSamples,
  type TextStyle,
} from '../styles';
import type { Item } from '../tools';

type Tab = 'font' | 'style' | 'color' | 'animation' | 'position';

const TABS: { id: Tab; label: string }[] = [
  { id: 'font', label: 'Font' },
  { id: 'style', label: 'Style' },
  { id: 'color', label: 'Color' },
  { id: 'animation', label: 'Animation' },
  { id: 'position', label: 'Position' },
];

export const COLORS = ['#ffffff', '#000000', '#ffe14d', '#ff9f0a', '#ff453a', '#ff4fd8', '#2997ff', '#30d158'];

const PLACES = [
  { label: 'Top', y: -0.3 },
  { label: 'Middle', y: 0 },
  { label: 'Bottom', y: 0.3 },
];

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

/** The height of the tallest tab, Position, so the panel and the preview above it keep their size between tabs. */
const TAB_BODY = 90;

let sessions = 0;

/** A selected text: its words with the keyboard up, and its font, style, colour, animation and place. */
export function TextEditPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const width = useEditorWidth();
  const { clip } = item;
  const content = clip.content.type === 'text' ? clip.content : null;
  const [tab, setTab] = useState<Tab>('font');
  const [words, setWords] = useState(content?.text ?? '');
  const typing = useRef<ReturnType<typeof setTimeout> | null>(null);
  const session = useRef(`text-words:${clip.id}:${++sessions}`);

  const text = content?.text;
  useEffect(() => {
    if (!typing.current && text !== undefined) setWords(text);
  }, [text]);

  if (!content) return null;
  const style = content.style;
  const change = (patch: object) => edit([{ type: 'updateClip', clipId: clip.id, ...patch }]).catch(fail);
  const restyle = (patch: Partial<TextStyle>) => change({ style: { ...style, ...patch } });

  const type = (text: string) => {
    setWords(text);
    if (typing.current) clearTimeout(typing.current);
    typing.current = setTimeout(() => {
      typing.current = null;
      if (text.trim()) edit([{ type: 'updateClip', clipId: clip.id, text }], session.current).catch(fail);
    }, 250);
  };

  const done = () => {
    if (typing.current) {
      clearTimeout(typing.current);
      typing.current = null;
      if (words.trim() && words !== content.text) edit([{ type: 'updateClip', clipId: clip.id, text: words }], session.current).catch(fail);
    }
    Keyboard.dismiss();
    openPanel(null);
  };

  const body = (
    <View style={[styles.content, liquidGlass && { width: width - 24 }]}>
      <View style={styles.inputRow}>
        <TextInput
          accessibilityLabel="Text"
          value={words}
          onChangeText={type}
          editable={!lock}
          multiline
          keyboardAppearance="dark"
          selectionColor={color.accent}
          style={styles.field}
        />
        <Pressable accessibilityRole="button" accessibilityLabel="Done" onPress={done} style={styles.check}>
          <Check size={18} color="#000" strokeWidth={2.5} />
        </Pressable>
      </View>
      <LockNote reason={lock} />
      <ScrollView horizontal keyboardShouldPersistTaps="handled" showsHorizontalScrollIndicator={false} contentContainerStyle={styles.tabs}>
        {TABS.map((t) => (
          <Pressable
            key={t.id}
            accessibilityRole="tab"
            accessibilityState={{ selected: tab === t.id }}
            onPress={() => {
              Keyboard.dismiss();
              setTab(t.id);
            }}
            style={styles.tab}>
            <Text style={[styles.tabLabel, tab === t.id && styles.tabLabelOn]}>{t.label}</Text>
            <View style={[styles.underline, tab === t.id && styles.underlineOn]} />
          </Pressable>
        ))}
      </ScrollView>
      <View pointerEvents={lock ? 'none' : 'auto'} style={[styles.body, lock && styles.off]}>
        {tab === 'font' && <Fonts style={style} onPick={(fontFamily) => restyle({ fontFamily })} />}
        {tab === 'style' && <Styles project={project} style={style} onPick={(next) => change({ style: next })} />}
        {tab === 'color' && (
          <View style={styles.row}>
            {COLORS.map((c) => (
              <Pressable
                key={c}
                accessibilityRole="button"
                accessibilityLabel={`Color ${c}`}
                accessibilityState={{ selected: style.color.toLowerCase() === c }}
                onPress={() => restyle({ color: c })}
                style={[styles.swatch, style.color.toLowerCase() === c && styles.swatchOn]}>
                <View style={[styles.swatchFill, { backgroundColor: c }]} />
              </Pressable>
            ))}
          </View>
        )}
        {tab === 'animation' && (
          <Animations
            clipId={clip.id}
            animIn={clip.animIn?.kind ?? null}
            animOut={clip.animOut?.kind ?? null}
            durationUs={clip.durationUs}
          />
        )}
        {tab === 'position' && (
          <View style={styles.position}>
            <View style={styles.row}>
              {PLACES.map((place) => {
                const on = Math.abs(content.transform.y - place.y) < 0.01 && Math.abs(content.transform.x) < 0.01;
                return (
                  <Pressable
                    key={place.label}
                    accessibilityRole="button"
                    accessibilityState={{ selected: on }}
                    onPress={() => change({ transform: { ...content.transform, x: 0, y: place.y } })}
                    style={[styles.chip, on && styles.chipOn]}>
                    <Text style={[styles.chipLabel, on && styles.chipLabelOn]}>{place.label}</Text>
                  </Pressable>
                );
              })}
            </View>
            <SliderRow
              label="Size"
              value={Math.round(content.transform.scale * 100)}
              min={20}
              max={300}
              onDone={(v, key) =>
                edit([{ type: 'updateClip', clipId: clip.id, transform: { ...content.transform, scale: v / 100 } }], key).catch(fail)
              }
            />
          </View>
        )}
      </View>
    </View>
  );

  return (
    <View>
      {liquidGlass ? (
        <Glass radius={28} fill style={{ width: '100%' }}>
          {body}
        </Glass>
      ) : (
        <View style={styles.solid}>{body}</View>
      )}
      <KeyboardRoom />
    </View>
  );
}

const shortName = (family: string) => family.split(' ')[0];

export function Fonts({ style, onPick }: { style: TextStyle; onPick: (family: string) => void }) {
  const all = useFonts();
  const opened = useRef(style.fontFamily ?? 'Inter').current;
  const fonts = useMemo(() => all && [...all.filter((f) => f === opened), ...all.filter((f) => f !== opened)], [all, opened]);
  const samples = useSamples(
    fonts && fonts.map((family) => ['Aa', { fontFamily: family, fontSize: 60, color: '#f2f2f5', bold: true } as TextStyle]),
    60,
  );
  const current = style.fontFamily ?? 'Inter';
  const missing = all && !all.includes(current) ? current : null;
  const add = async () => {
    const why = await addFont();
    if (why) Alert.alert("Couldn't add the font", why);
  };
  return (
    <View style={styles.fonts}>
      {missing && (
        <Text style={styles.missing}>
          {missing} isn't on this phone, so it shows in Inter. Add the font file to draw it as on your computer.
        </Text>
      )}
      <ScrollView horizontal keyboardShouldPersistTaps="handled" showsHorizontalScrollIndicator={false} contentContainerStyle={styles.list}>
        {fonts?.map((family, i) => {
          const on = family === current;
          return (
            <Pressable
              key={family}
              accessibilityRole="button"
              accessibilityLabel={`Font ${family}`}
              accessibilityState={{ selected: on }}
              onPress={() => onPick(family)}
              style={[styles.font, on && styles.fontOn]}>
              {samples[i] ? (
                <Image source={{ uri: samples[i] }} cachePolicy="none" contentFit="contain" style={styles.fontSample} />
              ) : (
                <View style={styles.fontSample} />
              )}
              <Text numberOfLines={1} style={styles.fontName}>
                {shortName(family)}
              </Text>
            </Pressable>
          );
        })}
        <Pressable accessibilityRole="button" accessibilityLabel="Add a font" onPress={add} style={[styles.font, missing && styles.fontOn]}>
          <View style={[styles.fontSample, styles.center]}>
            <Plus size={18} color={color.fg} />
          </View>
          <Text numberOfLines={1} style={styles.fontName}>
            Add font
          </Text>
        </Pressable>
      </ScrollView>
    </View>
  );
}

function Styles({ project, style, onPick }: { project: Project; style: TextStyle; onPick: (style: TextStyle) => void }) {
  const presets = usePresets()?.texts ?? null;
  const samples = useSamples(presets && presets.map((p) => ['Aa', p.style]), 60);
  return (
    <ScrollView horizontal keyboardShouldPersistTaps="handled" showsHorizontalScrollIndicator={false} contentContainerStyle={styles.list}>
      {presets?.map((preset, i) => (
        <Pressable
          key={preset.name}
          accessibilityRole="button"
          accessibilityLabel={`Style ${preset.name}`}
          onPress={() => onPick(presetOver(preset.style, style, canvasUnit(project.canvas)))}
          style={styles.font}>
          {samples[i] ? (
            <Image source={{ uri: samples[i] }} cachePolicy="none" contentFit="contain" style={styles.fontSample} />
          ) : (
            <View style={styles.fontSample} />
          )}
          <Text numberOfLines={1} style={styles.fontName}>
            {preset.name}
          </Text>
        </Pressable>
      ))}
    </ScrollView>
  );
}

function Animations({
  clipId,
  animIn,
  animOut,
  durationUs,
}: {
  clipId: string;
  animIn: string | null;
  animOut: string | null;
  durationUs: number;
}) {
  const length = Math.min(ANIMATION_US, Math.floor(durationUs / 2));
  const pick = (slot: 'in' | 'out', kind: string | null) =>
    edit([{ type: 'setAnimation', clipId, slot, animation: kind ? { kind, durationUs: length } : null }]).catch(fail);
  const row = (slot: 'in' | 'out', current: string | null) => (
    <View style={styles.animRow}>
      <Text style={styles.animLabel}>{slot === 'in' ? 'In' : 'Out'}</Text>
      <ScrollView horizontal keyboardShouldPersistTaps="handled" showsHorizontalScrollIndicator={false} contentContainerStyle={styles.list}>
        {[{ kind: null, label: 'None' }, ...ANIMATIONS].map((a) => {
          const on = a.kind === current;
          return (
            <Pressable
              key={a.label}
              accessibilityRole="button"
              accessibilityState={{ selected: on }}
              onPress={() => pick(slot, a.kind)}
              style={[styles.chip, on && styles.chipOn]}>
              <Text style={[styles.chipLabel, on && styles.chipLabelOn]}>{a.label}</Text>
            </Pressable>
          );
        })}
      </ScrollView>
    </View>
  );
  return (
    <View style={styles.position}>
      {row('in', animIn)}
      {row('out', animOut)}
    </View>
  );
}

const styles = StyleSheet.create({
  solid: { backgroundColor: color.panel, borderTopColor: color.hairline, borderTopWidth: 1 },
  content: { paddingTop: 10, paddingHorizontal: 12, paddingBottom: 12, gap: 10 },
  inputRow: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  field: {
    flex: 1,
    minHeight: 38,
    maxHeight: 76,
    borderRadius: 10,
    backgroundColor: color.raised,
    paddingHorizontal: 12,
    paddingTop: 9,
    paddingBottom: 9,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 15,
  },
  check: { width: 38, height: 38, borderRadius: 19, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  tabs: { gap: 22, paddingHorizontal: 4 },
  tab: { paddingTop: 6, gap: 6, alignItems: 'center' },
  tabLabel: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  tabLabelOn: { color: color.fg, fontFamily: font.semibold },
  underline: { alignSelf: 'stretch', height: 2, backgroundColor: 'transparent' },
  underlineOn: { backgroundColor: color.fg },
  off: { opacity: 0.4 },
  body: { minHeight: TAB_BODY },
  list: { gap: 8 },
  font: {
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
  fontOn: { borderColor: color.accent },
  fontSample: { width: 44, height: 24 },
  fonts: { gap: 8 },
  missing: { color: color.warn, fontFamily: font.regular, fontSize: 12, lineHeight: 16 },
  center: { alignItems: 'center', justifyContent: 'center' },
  fontName: { color: color.muted, fontFamily: font.regular, fontSize: 10, maxWidth: 80 },
  row: { flexDirection: 'row', gap: 8, flexWrap: 'wrap' },
  swatch: { width: 36, height: 36, borderRadius: 18, borderWidth: 2, borderColor: 'transparent', padding: 3 },
  swatchOn: { borderColor: color.accent },
  swatchFill: { flex: 1, borderRadius: 14, borderWidth: StyleSheet.hairlineWidth, borderColor: '#ffffff40' },
  position: { gap: 10 },
  chip: { height: 32, paddingHorizontal: 14, borderRadius: 16, backgroundColor: color.raised, justifyContent: 'center' },
  chipOn: { backgroundColor: '#2997ff26', borderWidth: 1, borderColor: color.accent },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  chipLabelOn: { color: color.accent },
  animRow: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  animLabel: { width: 28, color: color.muted, fontFamily: font.medium, fontSize: 12 },
});
