import { useFocusEffect } from 'expo-router';
import {
  Captions,
  ChevronRight,
  Gauge,
  Music,
  PenLine,
  Plus,
  Scissors,
  Sparkles,
  SpellCheck,
  WandSparkles,
  ZoomIn,
  type LucideIcon,
} from 'lucide-react-native';
import { useCallback } from 'react';
import { Alert, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';

import { prompt, showActionSheet } from './ActionSheet';
import { SignInCard } from './components/SignIn';
import { message } from './engine';
import { changeStyle, loadStyle, useStyle } from './style';
import { color, font } from './theme';
import { Button, Group, ScreenTitle } from './ui';
import type { Suggestion } from '../../src/lib/types';

const ICONS: Record<string, LucideIcon> = {
  Pauses: Scissors,
  Cuts: Scissors,
  Captions,
  Zoom: ZoomIn,
  Zooms: ZoomIn,
  Music,
  Pace: Gauge,
  Spelling: SpellCheck,
};

const act = (action: Parameters<typeof changeStyle>[0]) =>
  changeStyle(action).catch((e) => Alert.alert("Couldn't change your style", message(e)));

export function YourStyle({ bottom, onTalk }: { bottom: number; onTalk?: () => void }) {
  const view = useStyle((s) => s.view);
  const busy = useStyle((s) => s.busy);

  useFocusEffect(
    useCallback(() => {
      loadStyle().catch((e) => Alert.alert("Couldn't read your style", message(e)));
    }, []),
  );

  const editOwn = (index: number | null) => {
    const was = index === null ? null : view!.own[index];
    const buttons = [
      { text: 'Cancel', style: 'cancel' as const },
      ...(index === null
        ? []
        : [{ text: 'Delete', style: 'destructive' as const, onPress: () => act({ type: 'setOwn', index, text: '', was }) }]),
      {
        text: index === null ? 'Add' : 'Save',
        isPreferred: true,
        onPress: (text?: string) => text?.trim() && act({ type: 'setOwn', index, text: text.trim(), was }),
      },
    ];
    prompt(index === null ? 'Add a rule' : 'Your rule', 'Tell the AI what to do or not to do.', buttons, was ?? '');
  };

  const removeRule = (title: string, summary: string) =>
    showActionSheet(
      {
        title: summary,
        options: ['Remove from my style', 'Cancel'],
        destructiveButtonIndex: 0,
        cancelButtonIndex: 1,
        userInterfaceStyle: 'dark',
      },
      (i) => i === 0 && act({ type: 'remove', title }),
    );

  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <ScrollView contentContainerStyle={[styles.content, { paddingBottom: bottom }]}>
        <View style={styles.header}>
          <View style={styles.titleRow}>
            <ScreenTitle large>Your style</ScreenTitle>
          </View>
          <Text style={styles.intro}>The AI follows your rules every time it edits.</Text>
        </View>
        <SignInCard styled={!!view && view.rules.length + view.own.length > 0} />
        {view && view.suggestions.length > 0 && (
          <View style={styles.section}>
            <View style={styles.sectionHead}>
              <Text style={styles.sectionTitle}>Suggestions</Text>
              <View style={styles.count}>
                <Text style={styles.countLabel}>{view.suggestions.length}</Text>
              </View>
            </View>
            {view.suggestions.map((s) => (
              <SuggestionCard key={s.title} s={s} busy={busy} />
            ))}
          </View>
        )}
        {view && (
          <Group title="Your rules">
            {[
              ...view.rules.map((rule) => (
                <RuleRow
                  key={`rule:${rule.title}`}
                  Icon={ICONS[rule.title] ?? WandSparkles}
                  label={rule.title}
                  value={rule.summary}
                  onPress={() => removeRule(rule.title, rule.summary)}
                />
              )),
              ...view.own.map((text, i) => <RuleRow key={`own:${i}`} Icon={PenLine} label={text} onPress={() => editOwn(i)} />),
              <RuleRow key="add" Icon={Plus} label="Add a rule" onPress={() => editOwn(null)} />,
            ]}
          </Group>
        )}
        {onTalk && <Button kind="raised" Icon={Sparkles} label="Talk it through with AI" onPress={onTalk} />}
      </ScrollView>
    </SafeAreaView>
  );
}

function SuggestionCard({ s, busy }: { s: Suggestion; busy: boolean }) {
  const kind = s.update ? `Changes your ${s.title} rule` : s.summary.toLowerCase().includes(s.title.toLowerCase()) ? null : s.title;
  const videos = s.confidence.videos;
  return (
    <View style={styles.card} accessibilityLabel={`Suggestion: ${s.title}`}>
      {kind && <Text style={styles.kind}>{kind}</Text>}
      <Text style={styles.change}>{s.summary}</Text>
      <Text style={styles.seen}>
        Seen in {videos} {videos === 1 ? 'video' : 'videos'}
      </Text>
      <View style={styles.buttons}>
        <Button
          kind="raised"
          height={40}
          label="Not my style"
          disabled={busy}
          onPress={() => act({ type: 'reject', title: s.title })}
          style={styles.cardButton}
        />
        <Button
          height={40}
          label="Add to my style"
          disabled={busy}
          onPress={() => act({ type: 'accept', titles: [s.title], seen: [s.text] })}
          style={styles.cardButton}
        />
      </View>
    </View>
  );
}

function RuleRow({ Icon, label, value, onPress }: { Icon: LucideIcon; label: string; value?: string; onPress: () => void }) {
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={label} onPress={onPress} style={styles.row}>
      <Icon size={18} color={color.muted} />
      <Text numberOfLines={value ? 1 : 2} style={styles.rowLabel}>
        {label}
      </Text>
      {value ? (
        <Text numberOfLines={1} style={styles.rowValue}>
          {value}
        </Text>
      ) : null}
      <ChevronRight size={14} color={color.subtle} />
    </Pressable>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { gap: 16, paddingTop: 4, paddingHorizontal: 20 },
  header: { gap: 4 },
  titleRow: { minHeight: 44, justifyContent: 'center' },
  intro: { color: color.muted, fontFamily: font.regular, fontSize: 15 },
  section: { gap: 8 },
  sectionHead: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  sectionTitle: { color: color.muted, fontFamily: font.semibold, fontSize: 13 },
  count: {
    height: 20,
    minWidth: 20,
    borderRadius: 10,
    paddingHorizontal: 6,
    backgroundColor: color.accentStrong,
    alignItems: 'center',
    justifyContent: 'center',
  },
  countLabel: { color: '#fff', fontFamily: font.bold, fontSize: 11, fontVariant: ['tabular-nums'] },
  card: { backgroundColor: color.panel, borderRadius: 20, padding: 16, gap: 8 },
  kind: { color: color.muted, fontFamily: font.semibold, fontSize: 13 },
  change: { color: color.fg, fontFamily: font.semibold, fontSize: 16 },
  seen: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  buttons: { flexDirection: 'row', gap: 8, paddingTop: 4 },
  cardButton: { flex: 1, paddingHorizontal: 12 },
  row: { minHeight: 52, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 16, paddingVertical: 8 },
  rowLabel: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  rowValue: { maxWidth: '50%', color: color.muted, fontFamily: font.regular, fontSize: 15 },
});
