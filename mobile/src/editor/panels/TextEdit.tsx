import { Image } from 'expo-image';
import { Check } from 'lucide-react-native';
import { useEffect, useMemo, useRef, useState, type ComponentRef, type ReactNode } from 'react';
import { Keyboard, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';

import { sameStyle } from '../../../../src/lib/presets';
import { findClip } from '../../../../src/lib/project';
import { restyleClip, titleCmds, type StylePatch } from '../../../../src/lib/textStyle';
import { edit, fail } from '../../engine';
import { Glass } from '../../Glass';
import { FIXED_TEXT, color, field, font, liquidGlass } from '../../theme';
import type { Clip, Project } from '../../types';
import { useInView } from '../controls';
import { KeyboardRoom, LockNote, PanelBody, PanelGlass, SideRow } from '../parts';
import { openPanel, useEditorWidth, usePanelSlot, usePanelState, type Item } from '../state';
import { passEntry } from '../steps';
import { canvasUnit, changing, editNext, useDrawnTexts, useLock, usePresets, useSamples, type TextPreset, type TextStyle } from '../styles';
import { Animations } from './Animation';
import { ClipPlace, type Place } from './TextPlace';
import { STYLE_PARTS, StyleRows, type StylePart } from './TextStyle';

type Tab = StylePart | 'style' | 'animation' | 'position';

const [FONT, ...PARTS] = STYLE_PARTS;

const TABS: { id: Tab; label: string }[] = [
  FONT,
  { id: 'style', label: 'Style' },
  ...PARTS,
  { id: 'animation', label: 'Animation' },
  { id: 'position', label: 'Position' },
];

const PLACES = [
  { label: 'Top', y: -0.3 },
  { label: 'Middle', y: 0 },
  { label: 'Bottom', y: 0.3 },
];
const HOME: Place = { x: 0, y: 0, scale: 1, rotation: 0, opacity: 1 };

/** The height of most tabs, so the preview above the panel seldom changes its size between them. */
const TAB_BODY = 116;
/** The preview, the words, the tabs and what is under the panel. */
const REST = 470;

/** A selected text: its words with the keyboard up, and its font, style, letters, animation and place. */
export function TextEditPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { clip } = item;
  const [tab, setTab] = usePanelState<Tab>('textEdit.tab', 'font');
  const texts = useDrawnTexts(useMemo(() => [clip], [clip]));
  const restyle = useMemo(
    () =>
      changing((now: Project, patch: StylePatch, timeUs) => {
        const text = findClip(now, clip.id)?.clip;
        return text ? restyleClip(text, patch, timeUs) : [];
      }),
    [clip.id],
  );
  const presets = usePresets()?.texts;
  if (clip.content.type !== 'text') return null;
  const { style, text } = clip.content;
  return (
    <WordsField key={clip.id} clip={clip} lock={lock} sample={presets?.some((p) => p.text === text)}>
      <SideRow gap={22}>
        {(reveal) =>
          TABS.map((t) => (
            <Pressable
              key={t.id}
              accessibilityRole="tab"
              accessibilityState={{ selected: tab === t.id }}
              hitSlop={{ top: 8, bottom: 8, left: 6, right: 6 }}
              onPress={() => {
                Keyboard.dismiss();
                setTab(t.id);
              }}
              onLayout={tab === t.id ? reveal : undefined}
              style={styles.tab}>
              <Text maxFontSizeMultiplier={FIXED_TEXT} style={[styles.tabLabel, tab === t.id && styles.tabLabelOn]}>
                {t.label}
              </Text>
              <View style={[styles.underline, tab === t.id && styles.underlineOn]} />
            </Pressable>
          ))
        }
      </SideRow>
      <View pointerEvents={lock ? 'none' : 'auto'} style={[styles.body, lock && styles.off]}>
        <PanelBody rest={REST}>
          {tab === 'style' ? (
            <Styles project={project} clip={clip} style={style} />
          ) : tab === 'animation' ? (
            <Animations project={project} clip={clip} />
          ) : tab === 'position' ? (
            <ClipPlace clip={clip} presets={PLACES} home={HOME} />
          ) : (
            <StyleRows part={tab} texts={texts} unit={canvasUnit(project.canvas)} {...restyle} />
          )}
        </PanelBody>
      </View>
    </WordsField>
  );
}

let sessions = 0;
/** iOS puts the cursor where the finger was right after the field takes it, and selects the text only when it is focused
 * by code, so the selection follows a moment later. */
const SELECT_MS = 50;
/** How tall the field grows before its words scroll. */
const FIELD = 76;

/**
 * A panel over the item toolbar that starts with the words of a text, several lines of them, and the check that closes
 * it. What is typed goes into the project after a short pause; one visit to the panel is one undo step. While the words
 * are the `sample` a style came with, a tap selects them, so typing replaces them.
 */
export function WordsField({ clip, lock, sample, children }: { clip: Clip; lock: string | null; sample?: boolean; children: ReactNode }) {
  useInView(clip);
  const width = useEditorWidth();
  const slot = usePanelSlot();
  const text = clip.content.type === 'text' ? clip.content.text : '';
  const [words, setWords] = useState(text);
  const [overflows, setOverflows] = useState(false);
  const typing = useRef<{ timer: ReturnType<typeof setTimeout>; words: string } | null>(null);
  const saving = useRef(0);
  const field = useRef<ComponentRef<typeof TextInput>>(null);
  const [session] = useState(() => `text-words:${clip.id}:${++sessions}`);

  useEffect(() => {
    if (!typing.current && saving.current === 0) setWords(text);
  }, [text]);

  const keep = () => {
    const typed = typing.current?.words;
    if (typing.current) clearTimeout(typing.current.timer);
    typing.current = null;
    if (!typed?.trim()) return;
    saving.current++;
    editNext((project) => {
      const now = findClip(project, clip.id)?.clip.content;
      return now?.type === 'text' && now.text !== typed ? [{ type: 'updateClip', clipId: clip.id, text: typed }] : [];
    }, session)
      .catch(fail)
      .finally(() => saving.current--);
  };
  const latest = useRef(keep);
  latest.current = keep;
  // Another clip selected or the panel closed right after typing keeps what was typed.
  useEffect(() => () => latest.current(), []);

  const type = (next: string) => {
    setWords(next);
    if (typing.current) clearTimeout(typing.current.timer);
    typing.current = { words: next, timer: setTimeout(() => latest.current(), 250) };
  };
  const done = () => {
    Keyboard.dismiss();
    openPanel(null);
  };

  const input = (
    <View style={styles.inputRow}>
      <TextInput
        ref={field}
        accessibilityLabel="Text"
        value={words}
        onChangeText={type}
        editable={!lock}
        multiline
        // Words that fit would stay scrolled after the phone turned or folded.
        scrollEnabled={!slot || overflows}
        onContentSizeChange={(e) => setOverflows(e.nativeEvent.contentSize.height > FIELD - 18)}
        selectTextOnFocus={sample}
        onFocus={() => sample && setTimeout(() => field.current?.setSelection(0, words.length), SELECT_MS)}
        keyboardAppearance="dark"
        selectionColor={color.accent}
        style={styles.field}
      />
      <Pressable accessibilityRole="button" accessibilityLabel="Done" hitSlop={4} onPress={done} style={styles.check}>
        <Check size={18} color="#000" strokeWidth={2.5} />
      </Pressable>
    </View>
  );
  if (slot)
    return (
      <PanelGlass>
        <View style={styles.slotInput}>{input}</View>
        <ScrollView
          alwaysBounceVertical={false}
          keyboardShouldPersistTaps="handled"
          showsVerticalScrollIndicator={false}
          contentContainerStyle={styles.slotContent}>
          <LockNote reason={lock} />
          {children}
        </ScrollView>
      </PanelGlass>
    );
  const body = (
    <View style={[styles.content, liquidGlass && { width: width - 24 }]}>
      {input}
      <LockNote reason={lock} />
      {children}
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

/** Every text style, the text's own marked; one brings its animations along. */
function Styles({ project, clip, style }: { project: Project; clip: Clip; style: TextStyle }) {
  const pick = async (preset: TextPreset) => {
    const done = await editNext((now) => {
      const text = findClip(now, clip.id)?.clip;
      return text?.content.type === 'text' ? titleCmds(preset, text, text.content.style, canvasUnit(now.canvas)) : [];
    });
    if (done && preset.animIn) passEntry(done, [clip.id]);
  };
  return <StyleTiles looks={[style]} unit={canvasUnit(project.canvas)} onPick={(preset) => pick(preset).catch(fail)} />;
}

/** Every text style as a tile, marked when all the `looks` have it. */
export function StyleTiles({ looks, unit, onPick }: { looks: TextStyle[]; unit: number; onPick: (preset: TextPreset) => void }) {
  const presets = usePresets()?.texts ?? null;
  const samples = useSamples(presets && presets.map((p) => ['Aa', p.style]), 60);
  return (
    <SideRow>
      {(reveal) =>
        presets?.map((preset, i) => {
          const on = looks.every((look) => sameStyle(preset.style, look, unit));
          return (
            <Pressable
              key={preset.name}
              accessibilityRole="radio"
              accessibilityLabel={`Style ${preset.name}`}
              accessibilityState={{ selected: on }}
              onPress={() => onPick(preset)}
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
  );
}

const styles = StyleSheet.create({
  solid: { backgroundColor: color.panel, borderTopColor: color.hairline, borderTopWidth: 1 },
  content: { paddingTop: 10, paddingHorizontal: 16, paddingBottom: 12, gap: 10 },
  slotInput: { paddingTop: 12, paddingHorizontal: 14, paddingBottom: 8 },
  slotContent: { paddingHorizontal: 14, paddingBottom: 14, gap: 10 },
  inputRow: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  field: {
    ...field.box,
    flex: 1,
    minHeight: 38,
    maxHeight: FIELD,
    paddingHorizontal: 12,
    paddingTop: 9,
    paddingBottom: 9,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 15,
  },
  check: { width: 38, height: 38, borderRadius: 19, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  tab: { paddingTop: 6, gap: 6, alignItems: 'center' },
  tabLabel: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  tabLabelOn: { color: color.fg, fontFamily: font.semibold },
  underline: { alignSelf: 'stretch', height: 2, backgroundColor: 'transparent' },
  underlineOn: { backgroundColor: color.fg },
  off: { opacity: 0.4 },
  body: { minHeight: TAB_BODY },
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
