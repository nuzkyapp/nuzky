import { Image } from 'expo-image';
import { Check, Copy, Plus, Trash2, type LucideIcon } from 'lucide-react-native';
import { useEffect, useRef, useState, type ComponentRef } from 'react';
import { Keyboard, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';

import { COVERED_TOO_MUCH, COVER_PRESETS, coverLook, maxTextSize, presetText, textX } from '../../../../src/lib/coverParts';
import { DEFAULT_TRANSFORM, sameStyle } from '../../../../src/lib/presets';
import { patched, type StylePatch } from '../../../../src/lib/textStyle';
import type { Thumbnail, ThumbnailFormat, ThumbnailText } from '../../../../src/lib/types';
import { FIXED_TEXT, color, field, font } from '../../theme';
import type { Project } from '../../types';
import { Switch } from '../controls';
import { PlaceRows, type Place } from '../panels/TextPlace';
import { STYLE_PARTS, StyleRows, type StylePart } from '../panels/TextStyle';
import { useLayout } from '../../layout';
import { Chip, KeyboardRoom, Note, PanelBody, SideRow } from '../parts';
import { useSamples } from '../styles';
import { addText, changing, choose, copyText, editCover, placedPart, removePart, useCover, withPerson, withText } from './state';

type Part = StylePart | 'look' | 'place';

const PARTS: { id: Part; label: string }[] = [{ id: 'look', label: 'Look' }, ...STYLE_PARTS, { id: 'place', label: 'Place' }];

const PLACES = [
  { label: 'Top', y: -0.3 },
  { label: 'Middle', y: 0 },
  { label: 'Bottom', y: 0.3 },
];

/** What of the screen is not the controls of a text: the top bar, a cover still large enough to see, and the panel's other rows. */
const REST = 560;
/** The same where the tools stand at the edge, beside the cover, and under it in the lower half of a tall window. */
const REST_IN = { phone: REST, page: 510, sideways: 276, pages: 276, stacked: 790 };

const named = (text: string) => text.replace(/\s+/g, ' ').trim() || 'Empty text';

/** The cover's texts, and the words, look and place of the selected one. */
export function TextTool({ project, cover, hidden }: { project: Project; cover: Thumbnail; hidden: number[] }) {
  const selected = useCover((s) => s.selected);
  const layout = useLayout();
  const [part, setPart] = useState<Part>('look');
  const [writing, setWriting] = useState(false);
  const index = typeof selected === 'number' && cover.texts[selected] ? selected : null;
  const text = index === null ? null : cover.texts[index];
  return (
    <View style={styles.tool}>
      <SideRow>
        {(reveal) => (
          <>
            {cover.texts.map((t, i) => (
              <Chip
                key={i}
                label={named(t.text)}
                on={i === index}
                onPress={() => choose(i)}
                onLayout={i === index ? reveal : undefined}
                style={styles.name}
              />
            ))}
            <Pressable accessibilityRole="button" accessibilityLabel="Add text" hitSlop={4} onPress={addText} style={styles.add}>
              <Plus size={16} color={color.fg} />
              {cover.texts.length === 0 && (
                <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.addLabel}>
                  Add text
                </Text>
              )}
            </Pressable>
          </>
        )}
      </SideRow>
      {text && index !== null && (
        <>
          <View style={styles.words}>
            <WordsField key={`${cover.format}:${index}`} format={cover.format} index={index} text={text.text} onWriting={setWriting} />
            {writing ? (
              <Pressable accessibilityRole="button" accessibilityLabel="Done" hitSlop={4} onPress={Keyboard.dismiss} style={styles.done}>
                <Check size={18} color="#000" strokeWidth={2.5} />
              </Pressable>
            ) : (
              <>
                <IconButton Icon={Copy} label="Duplicate text" onPress={() => copyText(index)} />
                <IconButton Icon={Trash2} label="Remove text" onPress={() => removePart(index)} />
              </>
            )}
          </View>
          {!writing && (
            <>
              <SideRow>
                {(reveal) =>
                  PARTS.map(({ id, label }) => (
                    <Chip key={id} label={label} on={id === part} onPress={() => setPart(id)} onLayout={id === part ? reveal : undefined} />
                  ))
                }
              </SideRow>
              <PanelBody rest={REST_IN[layout]}>
                <TextRows key={index} part={part} project={project} cover={cover} index={index} text={text} hidden={hidden[index] ?? 0} />
              </PanelBody>
            </>
          )}
        </>
      )}
      <KeyboardRoom />
    </View>
  );
}

function TextRows({
  part,
  project,
  cover,
  index,
  text,
  hidden,
}: {
  part: Part;
  project: Project;
  cover: Thumbnail;
  index: number;
  text: ThumbnailText;
  hidden: number;
}) {
  const { format } = cover;
  if (part === 'look')
    return (
      <>
        <Looks cover={cover} index={index} text={text} />
        <Switch
          label="Behind person"
          on={[text.behind]}
          onChange={(behind) => {
            const change = () => void editCover(withText(index, (t) => ({ ...t, behind })));
            if (behind) withPerson(change);
            else change();
          }}
        />
        {text.behind && hidden > COVERED_TOO_MUCH && (
          <Note text={`The person covers ${Math.round(hidden * 100)} % of this text. Move it up or make it smaller.`} />
        )}
      </>
    );
  if (part === 'place') {
    const x = textX(format, project);
    const { transform: t } = text;
    return (
      <PlaceRows
        places={[{ x: t.x, y: t.y, scale: t.scale, rotation: t.rotation, opacity: t.opacity }]}
        presets={PLACES.map((place) => ({ ...place, x }))}
        home={DEFAULT_TRANSFORM}
        {...changing((patch: Partial<Place>) => placedPart(index, patch))}
      />
    );
  }
  return (
    <StyleRows
      part={part}
      texts={[{ style: text.style, scale: text.transform.scale }]}
      unit={1}
      still
      maxSize={maxTextSize(format)}
      {...changing((patch: StylePatch) => withText(index, (t) => ({ ...t, style: patched(t.style, patch, t.transform.scale) })))}
    />
  );
}

/** The looks covers come in, the text's own marked; one keeps the text's font. */
function Looks({ cover: { format }, index, text }: { cover: Thumbnail; index: number; text: ThumbnailText }) {
  const samples = useSamples(
    COVER_PRESETS.map((p) => ['Aa', p.style]),
    72,
  );
  return (
    <View accessibilityRole="radiogroup" accessibilityLabel="Look" style={styles.looks}>
      {COVER_PRESETS.map((preset, i) => {
        const on = sameStyle(presetText(format, preset).style, text.style);
        return (
          <Pressable
            key={preset.name}
            accessibilityRole="radio"
            accessibilityLabel={preset.name}
            accessibilityState={{ selected: on }}
            onPress={() => editCover(withText(index, (t) => ({ ...t, style: coverLook(format, preset, t.style) })))}
            style={[styles.look, on && styles.lookOn]}>
            <View style={styles.sampleRoom}>
              {samples[i] && <Image source={{ uri: samples[i] }} cachePolicy="none" contentFit="contain" style={styles.sample} />}
            </View>
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.lookName, on && styles.lookNameOn]}>
              {preset.name}
            </Text>
          </Pressable>
        );
      })}
    </View>
  );
}

let visits = 0;
const TYPED_MS = 250;
/** A field that has just appeared takes the keyboard only a moment later on Android. */
const FOCUS_MS = 80;
const MAX_CHARS = 500;

/** What is typed and not in the project yet, for what must not miss it, such as Undo and the export. */
let typed: (() => Promise<unknown>) | null = null;
export const keepTyped = async () => void (await typed?.());

/** The words of a cover's text. What is typed goes into the cover after a short pause; one visit is one undo step. */
function WordsField({
  format,
  index,
  text,
  onWriting,
}: {
  format: ThumbnailFormat;
  index: number;
  text: string;
  onWriting: (on: boolean) => void;
}) {
  const [words, setWords] = useState(text);
  const field = useRef<ComponentRef<typeof TextInput>>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const now = useRef(words);
  const step = useRef(`words:${++visits}`);
  const asked = useCover((s) => s.typing);

  useEffect(() => {
    if (!timer.current) setWords((now.current = text));
  }, [text]);
  useEffect(() => {
    if (!asked) return;
    const wait = setTimeout(() => {
      field.current?.focus();
      useCover.setState({ typing: false });
    }, FOCUS_MS);
    return () => clearTimeout(wait);
  }, [asked]);

  const keep = async () => {
    if (!timer.current) return;
    clearTimeout(timer.current);
    timer.current = null;
    const said = now.current;
    const change = withText(index, (t) => ({ ...t, text: said }));
    await editCover((cover) => (cover.texts[index]?.text === said ? null : change(cover)), step.current, format);
  };
  const latest = useRef(keep);
  latest.current = keep;
  useEffect(() => {
    const flush = () => latest.current();
    typed = flush;
    return () => {
      flush();
      if (typed === flush) typed = null;
      onWriting(false);
    };
  }, [onWriting]);

  return (
    <TextInput
      ref={field}
      accessibilityLabel="Cover text"
      value={words}
      onChangeText={(next) => {
        setWords((now.current = next));
        if (timer.current) clearTimeout(timer.current);
        timer.current = setTimeout(() => latest.current(), TYPED_MS);
      }}
      onFocus={() => {
        step.current = `words:${++visits}`;
        onWriting(true);
      }}
      onBlur={() => {
        latest.current();
        onWriting(false);
      }}
      selectTextOnFocus={text === NEW_TEXT}
      multiline
      maxFontSizeMultiplier={FIXED_TEXT}
      maxLength={MAX_CHARS}
      keyboardAppearance="dark"
      selectionColor={color.accent}
      style={styles.field}
    />
  );
}

const NEW_TEXT = presetText('cover_9x16', COVER_PRESETS[0]).text;

function IconButton({ Icon, label, onPress }: { Icon: LucideIcon; label: string; onPress: () => void }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      hitSlop={{ top: 3, bottom: 3, left: 3, right: 3 }}
      onPress={onPress}
      style={styles.icon}>
      <Icon size={17} color={color.fg} />
    </Pressable>
  );
}

const styles = StyleSheet.create({
  tool: { gap: 8 },
  name: { maxWidth: 160 },
  add: {
    height: 36,
    minWidth: 36,
    borderRadius: 18,
    paddingHorizontal: 10,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    backgroundColor: color.raised,
  },
  addLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  words: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  field: {
    ...field.box,
    flex: 1,
    minHeight: 38,
    maxHeight: 76,
    paddingHorizontal: 12,
    paddingTop: 9,
    paddingBottom: 9,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 15,
  },
  done: { width: 38, height: 38, borderRadius: 19, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  icon: { width: 38, height: 38, borderRadius: 19, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  looks: { flexDirection: 'row', gap: 8 },
  look: {
    flex: 1,
    height: 68,
    borderRadius: 12,
    borderWidth: 1.5,
    borderColor: 'transparent',
    backgroundColor: '#5c5c63',
    alignItems: 'center',
    justifyContent: 'center',
    gap: 4,
  },
  lookOn: { borderColor: color.accent },
  sampleRoom: { width: '100%', height: 32, alignItems: 'center', justifyContent: 'center' },
  sample: { width: 64, height: 32 },
  lookName: { color: '#ffffffcc', fontFamily: font.medium, fontSize: 11 },
  lookNameOn: { color: color.fg },
});
