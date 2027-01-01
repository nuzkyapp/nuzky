import { useLocalSearchParams, useRouter } from 'expo-router';
import { History, Trash2, X } from 'lucide-react-native';
import { useState } from 'react';
import { Alert, KeyboardAvoidingView, Platform, ScrollView, StyleSheet, Text, TextInput } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { ruleWords } from '../../src/lib/styleText';
import { VALUES, valueName, valueText } from '../../src/lib/teamValues';
import type { TeamStyleAction } from '../../src/lib/types';
import { message } from '../src/engine';
import { say } from '../src/Messages';
import { useOnline } from '../src/settings';
import { changeTeamStyle, useTeams } from '../src/teams';
import { useTeam } from '../src/team/parts';
import { color, field, font } from '../src/theme';
import { Button, GlassButton, Group, NavBar, Row } from '../src/ui';
import { useBack } from '../src/useBack';

const UNITS: Record<string, string> = { '%': 'percent of the height', s: 'seconds' };

/** A rule of the team's style, or one of its settings, to write, change or delete for everyone. */
export default function TeamRuleScreen() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const { online } = useOnline();
  const params = useLocalSearchParams<{ team: string; rule?: string; value?: string }>();
  const { team: id } = params;
  const team = useTeam(id);
  const style = useTeams((s) => s.styles[id]);
  const rule = style?.rules.find((r) => r.id === params.rule);
  const value = style?.values.find((v) => v.id === params.value);
  // What the person saw, so somebody else's change meanwhile is never overwritten.
  const [opened] = useState(() => {
    const { about, text: says } = ruleWords(rule?.heading ?? '', rule?.text ?? '');
    const form = value && VALUES[value.name];
    return { form, was: rule?.text ?? '', heading: value ? valueName(value.name) : about, text: value ? (form ? String(form.read(value.value)) : value.value) : says };
  });
  const { form } = opened;
  /** A look learned from videos is no text to write. */
  const look = !!value?.value.trim().startsWith('{');
  const [heading, setHeading] = useState(opened.heading);
  const [text, setText] = useState(opened.text);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const known = rule?.id ?? value?.id;
  const changed = heading.trim() !== opened.heading || text.trim() !== opened.text;
  const number = Number(text.trim().replace(',', '.'));
  const off = !!form && !(number >= form.min && number <= form.max);
  const missing = !text.trim() ? (value ? 'Write a value first.' : 'Write the rule first.') : form && off ? `Write a number from ${form.min} to ${form.max}.` : null;
  const name = heading.trim() || 'the rule';
  /** Without one the rule stands under General, which is left out where it shows. */
  const kept = heading.trim() || 'General';

  const run = async (action: TeamStyleAction, said: string, undo?: TeamStyleAction) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await changeTeamStyle(id, action);
      router.back();
      say(said, undo ? { label: 'Undo', run: () => void changeTeamStyle(id, undo).catch((e) => say(message(e))) } : null);
    } catch (e) {
      setError(String(e).includes('STYLE_CHANGED') ? 'Somebody changed it meanwhile, so nothing was saved. Copy your text, close this and open it again.' : message(e));
      setBusy(false);
    }
  };
  const save = () =>
    value
      ? run({ type: 'setValue', name: value.name, value: form ? form.write(number) : text.trim() }, `Changed ${opened.heading} for everyone.`)
      : rule
        ? run({ type: 'changeRule', id: rule.id, was: opened.was, heading: kept, text: text.trim() }, `Changed ${name} for everyone.`)
        : run({ type: 'addRule', heading: kept, text: text.trim() }, `Added ${name} to the team's style.`);
  const close = () => {
    if (!changed) return router.back();
    Alert.alert('Discard your changes?', undefined, [
      { text: 'Keep editing', style: 'cancel' },
      { text: 'Discard', style: 'destructive', onPress: () => router.back() },
    ]);
  };
  useBack(() => {
    if (changed) close();
    return changed;
  });
  if (!team) return null;
  return (
    <KeyboardAvoidingView behavior={Platform.OS === 'ios' ? 'padding' : undefined} style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        left={<GlassButton Icon={X} label="Close" onPress={close} />}
        title={value ? opened.heading : known ? 'Rule' : 'New rule'}
        action={<Button label="Save" height={44} disabled={busy} reason={missing ?? (changed ? null : 'Nothing has changed yet.')} onPress={save} style={styles.save} />}
      />
      <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}>
        {error && (
          <Text accessibilityRole="alert" style={styles.error}>
            {error}
          </Text>
        )}
        {!value && (
          <TextInput
            value={heading}
            onChangeText={setHeading}
            placeholder="What it is about, such as Captions (optional)"
            placeholderTextColor={color.muted}
            accessibilityLabel="What the rule is about"
            maxLength={120}
            autoFocus={!known}
            keyboardAppearance="dark"
            selectionColor={color.accent}
            style={[styles.input, styles.heading]}
          />
        )}
        {look ? (
          <Text style={styles.look}>{valueText(value!.name, value!.value)}</Text>
        ) : (
          <TextInput
            value={text}
            onChangeText={setText}
            multiline={!value}
            keyboardType={form ? 'decimal-pad' : 'default'}
            placeholder="What the AI should do or not do in every video for the team"
            placeholderTextColor={color.muted}
            accessibilityLabel={value ? opened.heading : 'The rule'}
            keyboardAppearance="dark"
            selectionColor={color.accent}
            style={[styles.input, !value && styles.text]}
          />
        )}
        {form && (
          <Text style={styles.note}>
            In {UNITS[form.unit] ?? form.unit}, from {form.min} to {form.max}.
          </Text>
        )}
        <Text style={styles.note}>The AI follows it in every video for {team.team.name}, whoever makes it.</Text>
        {known && (
          <Group>
            <Row
              Icon={History}
              label="Earlier versions"
              reason={online ? null : 'Connect to the internet to see earlier versions.'}
              onPress={() => router.push({ pathname: '/team-history', params: { team: id, item: known } })}
            />
            <Row
              Icon={Trash2}
              label="Remove for everyone"
              danger
              acts
              onPress={() => void run({ type: 'delete', id: known }, `Moved ${opened.heading || 'the rule'} to the Trash.`, { type: 'restore', id: known })}
            />
          </Group>
        )}
      </ScrollView>
    </KeyboardAvoidingView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  save: { paddingHorizontal: 18 },
  content: { paddingTop: 8, paddingHorizontal: 20, gap: 12 },
  input: { ...field.box, minHeight: 48, paddingHorizontal: 16, paddingVertical: 12, color: color.fg, fontFamily: font.regular, fontSize: 16 },
  heading: { fontFamily: font.semibold },
  look: { color: color.fg, fontFamily: font.regular, fontSize: 16, paddingVertical: 12 },
  text: { minHeight: 130, paddingTop: 14, lineHeight: 22, textAlignVertical: 'top' },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingBottom: 8 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
