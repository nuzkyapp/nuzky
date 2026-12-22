import { Type } from 'lucide-react-native';
import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { Platform, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';

import { GRAPHIC_LOOKS, LARGEST_INPUT, graphicDesign, graphicInputs, graphicName, holdsPerson, inputLabel, readInput, type GraphicDesign, type GraphicInput } from '../../../../src/lib/graphics';
import type { EditCmd, GraphicValue } from '../../../../src/lib/types';
import { edit, latestJob, message, sessionEpoch, useEngine } from '../../engine';
import { getVision, refreshVision, useModels } from '../../models';
import { useOnline } from '../../settings';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { megabytes } from '../../ui';
import { fail } from '../controls';
import { ChipRow, ColorRow, KeyboardRoom, Note } from '../parts';
import { endEdits, showEdits } from '../previewEdits';
import { GRAPHIC_EDIT, useLock, type Item } from '../state';
import type { ItemTool } from '../tools';
import { ToolPanel } from '../ToolPanel';
import { COLORS } from './TextStyle';

const inputsOf = ({ content }: Clip) => (content.type === 'graphic' ? graphicInputs(content) : []);

const designed = ({ content }: Clip) => content.type === 'graphic' && graphicDesign(content) !== null;
const personIn = ({ content }: Clip) => content.type === 'graphic' && holdsPerson(content.scene);

const shownAs = (input: GraphicInput) => (input.kind === 'text' ? input.value : input.value.toFixed(input.decimals));

/** What was typed as the input's value, or null when it is no change or no number. */
function typedValue(input: GraphicInput, typed: string): GraphicValue | null {
  if (typed === shownAs(input)) return null;
  if (input.kind === 'text') return typed;
  const number = readInput(typed, input.decimals);
  return Number.isFinite(number) ? Math.max(-LARGEST_INPUT, Math.min(LARGEST_INPUT, number)) : null;
}

/** What the person standing in the graphic's 3D scene still needs before they show as they will be exported. */
function PersonNeeds() {
  const { cellular } = useOnline();
  const missing = useModels((s) => s.vision?.person.missing ?? 0);
  const getting = useEngine(latestJob('vision-models'));
  const downloading = !!getting && !getting.done;
  useEffect(() => {
    if (!downloading) refreshVision().catch(() => {});
  }, [downloading]);
  if (downloading) return <Note text={`${getting.phase ?? 'Downloading'} · ${Math.round((getting.progress ?? 0) * 100)} %`} />;
  if (!missing) return null;
  return (
    <Note
      text={`Showing and exporting it needs the person models (${megabytes(missing)}).`}
      action="Download"
      onAction={() => {
        getVision('person', cellular).catch(fail);
      }}
    />
  );
}

/** What the user can change in a motion graphic: its words and numbers in the order it shows them, then its look. */
function GraphicPanel({ item: { clip } }: { project: Project; item: Item }) {
  const { content } = clip;
  if (content.type !== 'graphic') return null;
  const design = graphicDesign(content);
  return (
    <View>
      <ToolPanel title={graphicName(content.scene)}>
        {personIn(clip) && <PersonNeeds />}
        {inputsOf(clip).length === 0 && !design && <Text style={styles.none}>This graphic has no words or numbers to change.</Text>}
        <ScrollView keyboardShouldPersistTaps="handled" style={styles.fields} contentContainerStyle={styles.rows}>
          {inputsOf(clip).map((input) => (
            <Field key={`${clip.id}:${input.name}`} clipId={clip.id} input={input} />
          ))}
          {design && <Design clipId={clip.id} design={design} />}
        </ScrollView>
      </ToolPanel>
      <KeyboardRoom />
    </View>
  );
}

/** The look and colours of a graphic Nuzky designed. A colour shows in the preview while the finger moves. */
function Design({ clipId, design }: { clipId: string; design: GraphicDesign }) {
  const lock = useLock();
  const edits = (field: keyof GraphicDesign, value: string): EditCmd[] => [{ type: 'updateGraphic', clipId, scene: { [field]: value } }];
  const keep = (field: keyof GraphicDesign, value: string) =>
    void edit(edits(field, value))
      .catch((e) => useEngine.setState({ error: message(e) }))
      .finally(endEdits);
  return (
    <>
      <ChipRow label="Look" items={GRAPHIC_LOOKS} current={design.look} disabled={!!lock} onPick={(look) => keep('look', look)} />
      <ColorRow label="Color" colors={COLORS} value={design.color} disabled={!!lock} onMove={(c) => showEdits(edits('color', c))} onPick={(c) => keep('color', c)} />
      <ColorRow label="Accent" colors={COLORS} value={design.accent} disabled={!!lock} onMove={(c) => showEdits(edits('accent', c))} onPick={(c) => keep('accent', c)} />
    </>
  );
}

/**
 * One input of the graphic. The preview shows what is typed at once, and leaving the field, or closing the panel, keeps
 * it as one undo step; what the project refused stays in the field.
 */
function Field({ clipId, input }: { clipId: string; input: GraphicInput }) {
  const lock = useLock();
  const [typed, setTyped] = useState<string | null>(null);
  const label = inputLabel(input.name);
  const now = useRef({ typed, input });
  now.current = { typed, input };
  const epoch = useRef(sessionEpoch());
  const edits = (value: GraphicValue): EditCmd[] => [{ type: 'updateGraphic', clipId, values: { [input.name]: value } }];

  const keep = () => {
    const { typed, input } = now.current;
    now.current.typed = null;
    if (typed === null) return;
    const value = typedValue(input, typed);
    const saved = value === null || sessionEpoch() !== epoch.current ? Promise.resolve() : edit(edits(value));
    saved
      .then(() => setTyped((was) => (was === typed ? null : was)))
      .catch((e) => useEngine.setState({ error: message(e) }))
      .finally(endEdits);
  };
  const leave = useEffectEvent(keep);
  useEffect(() => () => leave(), []);

  const type = (text: string) => {
    setTyped(text);
    const value = typedValue(input, text);
    if (value !== null) showEdits(edits(value));
    else endEdits();
  };
  return (
    <View style={styles.row}>
      <Text numberOfLines={2} style={styles.label}>
        {label}
      </Text>
      <TextInput
        accessibilityLabel={label}
        accessibilityHint={lock ?? undefined}
        value={typed ?? shownAs(input)}
        onChangeText={type}
        onBlur={keep}
        editable={!lock}
        multiline={input.kind === 'text'}
        keyboardType={input.kind === 'text' ? 'default' : Platform.OS === 'ios' ? 'numbers-and-punctuation' : 'numeric'}
        returnKeyType={input.kind === 'text' ? 'default' : 'done'}
        keyboardAppearance="dark"
        selectionColor={color.accent}
        style={[styles.field, lock && styles.off]}
      />
    </View>
  );
}

export const GRAPHIC_TOOLS: ItemTool[] = [
  { id: GRAPHIC_EDIT, label: 'Edit', Icon: Type, kinds: ['overlay'], when: ({ clip }) => inputsOf(clip).length > 0 || designed(clip) || personIn(clip), Panel: GraphicPanel },
];

const styles = StyleSheet.create({
  fields: { flexGrow: 0, maxHeight: 220 },
  rows: { gap: 8 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  label: { width: 88, marginLeft: 2, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  field: {
    flex: 1,
    minHeight: 44,
    maxHeight: 104,
    borderRadius: 10,
    backgroundColor: color.raised,
    paddingHorizontal: 12,
    paddingTop: 12,
    paddingBottom: 12,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 15,
  },
  off: { opacity: 0.4 },
  none: { color: color.muted, fontFamily: font.regular, fontSize: 14 },
});
