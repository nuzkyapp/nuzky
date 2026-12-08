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
import { ActionSheetIOS, Alert, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';

import { message } from './engine';
import { changeStyle, loadStyle, useStyle } from './style';
import { color, font } from './theme';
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

const LEVELS = {
  high: { label: 'High', fg: color.ok, bg: '#30d15826' },
  medium: { label: 'Medium', fg: color.warn, bg: '#ff9f0a26' },
  low: { label: 'Low', fg: color.muted, bg: '#ffffff14' },
};

const act = (action: Parameters<typeof changeStyle>[0]) =>
  changeStyle(action).catch((e) => Alert.alert("Couldn't change your style", message(e)));

/** Your style: what the AI follows every time it edits, and what it learned from the user's own edits. */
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
    Alert.prompt(index === null ? 'Add a rule' : 'Your rule', 'Tell the AI what to do or not to do.', buttons, 'plain-text', was ?? '');
  };

  const removeRule = (title: string, summary: string) =>
    ActionSheetIOS.showActionSheetWithOptions(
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
          <Text style={styles.title}>Your style</Text>
          <Text style={styles.intro}>The AI follows these rules every time it edits.</Text>
        </View>
        {view && view.suggestions.length > 0 && (
          <View style={styles.section}>
            <View style={styles.sectionHead}>
              <Text style={styles.sectionTitle}>Learned from your edits</Text>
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
          <View style={styles.section}>
            <Text style={styles.groupTitle}>Your rules</Text>
            <View style={styles.rows}>
              {view.rules.map((rule) => (
                <RuleRow
                  key={`rule:${rule.title}`}
                  Icon={ICONS[rule.title] ?? WandSparkles}
                  label={rule.title}
                  value={rule.summary}
                  onPress={() => removeRule(rule.title, rule.summary)}
                />
              ))}
              {view.own.map((text, i) => (
                <RuleRow key={`own:${i}`} Icon={PenLine} label={text} onPress={() => editOwn(i)} />
              ))}
              <RuleRow Icon={Plus} label="Add a rule" last onPress={() => editOwn(null)} />
            </View>
          </View>
        )}
        {onTalk && (
          <Pressable accessibilityRole="button" onPress={onTalk} style={styles.talk}>
            <Sparkles size={16} color={color.accent} />
            <Text style={styles.talkLabel}>Talk it through with AI</Text>
          </Pressable>
        )}
      </ScrollView>
    </SafeAreaView>
  );
}

function SuggestionCard({ s, busy }: { s: Suggestion; busy: boolean }) {
  const level = LEVELS[s.confidence.level];
  const change =
    s.update && s.changes.length > 0
      ? s.changes.map((c) => (c.to === null ? `${c.name} removed` : `${c.name}: ${c.from ?? 'none'} → ${c.to}`)).join(' · ')
      : s.summary;
  const videos = s.confidence.videos;
  return (
    <View style={styles.card} accessibilityLabel={`Suggestion: ${s.title}`}>
      <View style={styles.cardTop}>
        <Text style={styles.kind}>{s.title}</Text>
        <View style={[styles.level, { backgroundColor: level.bg }]}>
          <Text style={[styles.levelLabel, { color: level.fg }]}>{level.label}</Text>
        </View>
      </View>
      <Text style={styles.change}>{change}</Text>
      <Text style={styles.seen}>
        Seen in {videos} {videos === 1 ? 'video' : 'videos'}
      </Text>
      <View style={styles.buttons}>
        <CardButton label="Not my style" disabled={busy} onPress={() => act({ type: 'reject', title: s.title })} />
        <CardButton
          label="Add to my style"
          prominent
          disabled={busy}
          onPress={() => act({ type: 'accept', titles: [s.title], seen: [s.text] })}
        />
      </View>
    </View>
  );
}

function CardButton({
  label,
  prominent,
  disabled,
  onPress,
}: {
  label: string;
  prominent?: boolean;
  disabled: boolean;
  onPress: () => void;
}) {
  return (
    <Pressable
      accessibilityRole="button"
      disabled={disabled}
      onPress={onPress}
      style={[styles.cardButton, { backgroundColor: prominent ? color.accentStrong : color.raised }, disabled && styles.dim]}>
      <Text style={[styles.cardButtonLabel, { color: prominent ? '#fff' : color.fg }]}>{label}</Text>
    </Pressable>
  );
}

function RuleRow({
  Icon,
  label,
  value,
  last,
  onPress,
}: {
  Icon: LucideIcon;
  label: string;
  value?: string;
  last?: boolean;
  onPress: () => void;
}) {
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={label} onPress={onPress} style={[styles.row, !last && styles.rowLine]}>
      <Icon size={18} color={color.muted} />
      <Text numberOfLines={value ? 1 : 2} style={styles.rowLabel}>
        {label}
      </Text>
      {value ? (
        <Text numberOfLines={1} style={styles.rowValue}>
          {value}
        </Text>
      ) : null}
      <ChevronRight size={14} color="#6e6e75" />
    </Pressable>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { gap: 20, paddingTop: 8, paddingHorizontal: 16 },
  header: { gap: 6 },
  title: { color: color.fg, fontFamily: font.bold, fontSize: 28, letterSpacing: -0.4 },
  intro: { color: color.muted, fontFamily: font.regular, fontSize: 14 },
  section: { gap: 8 },
  sectionHead: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  sectionTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  count: {
    height: 20,
    minWidth: 20,
    borderRadius: 10,
    paddingHorizontal: 7,
    backgroundColor: color.accent,
    alignItems: 'center',
    justifyContent: 'center',
  },
  countLabel: { color: '#000', fontFamily: font.bold, fontSize: 11 },
  card: { backgroundColor: color.panel, borderRadius: 14, padding: 14, gap: 10 },
  cardTop: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  kind: { color: color.muted, fontFamily: font.semibold, fontSize: 12 },
  level: { height: 20, borderRadius: 6, paddingHorizontal: 7, justifyContent: 'center' },
  levelLabel: { fontFamily: font.semibold, fontSize: 11 },
  change: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  seen: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  buttons: { flexDirection: 'row', gap: 8 },
  cardButton: { flex: 1, height: 36, borderRadius: 10, alignItems: 'center', justifyContent: 'center' },
  cardButtonLabel: { fontFamily: font.semibold, fontSize: 13 },
  dim: { opacity: 0.4 },
  groupTitle: { color: color.muted, fontFamily: font.semibold, fontSize: 13 },
  rows: { backgroundColor: color.panel, borderRadius: 14, overflow: 'hidden' },
  row: { minHeight: 48, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 14, paddingVertical: 8 },
  rowLine: { borderBottomWidth: 1, borderBottomColor: '#ffffff0d' },
  rowLabel: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  rowValue: { maxWidth: '50%', color: color.muted, fontFamily: font.regular, fontSize: 13 },
  talk: {
    height: 46,
    borderRadius: 14,
    backgroundColor: color.raised,
    flexDirection: 'row',
    gap: 8,
    alignItems: 'center',
    justifyContent: 'center',
  },
  talkLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
});
