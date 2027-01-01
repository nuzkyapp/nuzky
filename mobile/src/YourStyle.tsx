import { useFocusEffect, useRouter } from 'expo-router';
import {
  Captions,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  FileText,
  Gauge,
  GraduationCap,
  History,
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
import { useCallback, useEffect, useRef, useState, type ComponentRef, type ReactNode } from 'react';
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';

import { LEVEL, REASON, changedRules, momentClock, ruleParts, seenIn, sourceText } from '../../src/lib/styleText';
import type { StyleConfidence, StyleView, Suggestion } from '../../src/lib/types';
import { prompt } from './ActionSheet';
import { RewrittenCard } from './components/RewrittenCard';
import { SignInCard } from './components/SignIn';
import { useEngine } from './engine';
import { projectTeam, useTeams } from './teams';
import { hourCycle } from './phone';
import { changeStyle, learningRuns, loadStyle, openLearning, useStyle } from './style';
import { useTemplate } from './template';
import { color, font, type } from './theme';
import { Button, GlassButton, Group, Progress, Row, ScreenTitle } from './ui';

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

/** The creator's style: what the AI follows, what learning suggests, and the creator's own rules. */
export function YourStyle({ bottom, onTalk, onBack }: { bottom: number; onTalk?: () => void; onBack?: () => void }) {
  const router = useRouter();
  const view = useStyle((s) => s.view);
  const error = useStyle((s) => s.error);
  const project = useEngine((s) => s.snapshot?.project);
  const team = useTeams((s) => projectTeam(s.view, project)?.team.name);
  const talk = team ? `The open video is for ${team}, so the AI works on that team's style. Open a personal video first.` : null;
  const reviews = useStyle((s) => s.reviews);
  const shown = useRef(reviews);
  const list = useRef<ComponentRef<typeof ScrollView>>(null);

  useFocusEffect(
    useCallback(() => {
      loadStyle();
    }, []),
  );
  useFocusEffect(
    useCallback(() => {
      if (shown.current === reviews) return;
      shown.current = reviews;
      list.current?.scrollTo({ y: 0, animated: false });
    }, [reviews]),
  );

  const empty = !!view && view.text === null && view.suggestions.length === 0;
  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <ScrollView ref={list} contentContainerStyle={[styles.content, { paddingBottom: bottom }]}>
        <View style={styles.header}>
          {onBack && <GlassButton Icon={ChevronLeft} label="Back" onPress={onBack} style={styles.back} />}
          <View style={styles.titleRow}>
            <ScreenTitle>Your style</ScreenTitle>
            {view && (
              <GlassButton
                Icon={History}
                label="Versions of your style"
                reason={view.versions.length > 0 ? null : 'Your style has no versions yet. Every change of it makes one.'}
                onPress={() => router.push({ pathname: '/sync-history', params: { kind: 'style' } })}
              />
            )}
          </View>
          {!empty && <Text style={styles.intro}>The AI follows your rules every time it edits.</Text>}
        </View>
        {view ? (
          <>
            <RewrittenCard view={view} />
            <SignInCard styled={view.rules.length + view.own.length > 0} />
            <LearningNow />
            {empty && <Empty />}
            {view.suggestions.length > 0 && <Suggestions suggestions={view.suggestions} />}
            <Rules view={view} />
            {!empty && <Learn kind="raised" />}
            <NotLearned view={view} />
            <LearnedFrom view={view} />
            <Group>
              {onTalk && <Row Icon={Sparkles} label="Talk it through with AI" reason={talk} onPress={onTalk} />}
              <Row Icon={FileText} label="Edit as text" onPress={() => router.push('/style-text')} />
            </Group>
          </>
        ) : error ? (
          <View style={styles.failed}>
            <Text accessibilityRole="alert" style={styles.intro}>
              Your style couldn't be read. {error}
            </Text>
            <Button kind="raised" label="Try again" onPress={loadStyle} />
          </View>
        ) : (
          <ActivityIndicator accessibilityLabel="Reading your style" color={color.muted} style={styles.failed} />
        )}
      </ScrollView>
    </SafeAreaView>
  );
}

function Learn({ kind }: { kind: 'raised' | 'prominent' }) {
  const busy = useStyle(learningRuns);
  const measuring = useTemplate((s) => s.measuring !== null);
  if (busy || measuring) return null;
  return <Button kind={kind} Icon={GraduationCap} label="Learn my style" onPress={() => openLearning('videos')} />;
}

/** Learning or measuring that goes on without its screen, and the way back to it. */
function LearningNow() {
  const learning = useStyle((s) => (learningRuns(s) ? s.learning : null));
  const measuring = useTemplate((s) => s.measuring);
  const jobId = useTemplate((s) => s.jobId);
  const progress = useEngine((s) => s.jobs[(learning ? learning.jobId : jobId) ?? '']?.progress ?? 0);
  if (!learning && measuring === null) return null;
  const label = learning ? 'Learning your style' : `Measuring ${measuring}`;
  const percent = `${Math.round(progress * 100)}%`;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityValue={{ text: percent }}
      onPress={() => openLearning(learning ? 'videos' : 'liked')}
      style={styles.card}>
      <View style={styles.learning}>
        <GraduationCap size={18} color={color.accent} />
        <Text numberOfLines={1} ellipsizeMode="middle" style={styles.rowLabel}>
          {label}
        </Text>
        <Text style={styles.percent}>{percent}</Text>
      </View>
      <View style={styles.bar}>
        <Progress value={progress} />
      </View>
    </Pressable>
  );
}

function Empty() {
  return (
    <View style={styles.card}>
      <Text style={styles.change}>Nuzky learns how you edit</Text>
      <Text style={styles.emptyText}>Export a video you cut, or show it videos you made before. Your videos stay on this phone.</Text>
      <View style={styles.buttons}>
        <View style={styles.flex}>
          <Learn kind="prominent" />
        </View>
      </View>
    </View>
  );
}

function Suggestions({ suggestions }: { suggestions: Suggestion[] }) {
  const busy = useStyle((s) => s.busy);
  const all = () =>
    changeStyle(
      { type: 'accept', titles: suggestions.map((s) => s.title), seen: suggestions.map((s) => s.text) },
      `Added ${suggestions.length} rules to your style`,
    );
  return (
    <View style={styles.section}>
      <View style={styles.sectionHead}>
        <Text accessibilityRole="header" style={styles.sectionTitle}>
          Suggestions
        </Text>
        <View style={styles.count}>
          <Text style={styles.countLabel}>{suggestions.length}</Text>
        </View>
        {suggestions.length > 1 && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Add all suggestions to my style"
            accessibilityState={{ disabled: busy }}
            disabled={busy}
            onPress={all}
            style={[styles.link, styles.all, busy && styles.off]}>
            <Text style={styles.linkLabel}>Add all</Text>
          </Pressable>
        )}
      </View>
      {suggestions.map((s) => (
        <SuggestionCard key={s.title} s={s} busy={busy} />
      ))}
    </View>
  );
}

const MOMENTS_SHOWN = 4;

function SuggestionCard({ s, busy }: { s: Suggestion; busy: boolean }) {
  const [open, setOpen] = useState(false);
  const [all, setAll] = useState(false);
  const kind = s.update ? `Changes your ${s.title} rule` : s.summary.toLowerCase().includes(s.title.toLowerCase()) ? null : s.title;
  const moments = all ? s.moments : s.moments.slice(0, MOMENTS_SHOWN);
  return (
    <View style={styles.card} accessibilityLabel={`Suggestion: ${s.title}`}>
      {kind && <Text style={styles.kind}>{kind}</Text>}
      <Text style={styles.change}>{s.summary}</Text>
      {s.update &&
        s.changes.map((c) => (
          <Text key={c.name} style={styles.seen}>
            {c.to === null ? (
              `${c.name} removed`
            ) : (
              <>
                {c.name}: <Text style={type.measure}>{c.from ?? 'none'} → </Text>
                <Text style={[type.measure, styles.to]}>{c.to}</Text>
              </>
            )}
          </Text>
        ))}
      <Confidence c={s.confidence} />
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        accessibilityLabel={`${open ? 'Hide' : 'Show'} moments of ${s.title}`}
        onPress={() => setOpen(!open)}
        style={styles.moments}>
        <Text style={styles.linkLabel}>{open ? 'Hide moments' : 'Show moments'}</Text>
        {open ? <ChevronDown size={14} color={color.accent} /> : <ChevronRight size={14} color={color.accent} />}
      </Pressable>
      {open &&
        moments.map((m, i) => (
          <View key={i} accessible style={styles.moment}>
            <View style={styles.momentHead}>
              <Text style={type.measure}>{momentClock(m.timeUs)}</Text>
              <Text numberOfLines={1} ellipsizeMode="middle" style={styles.video}>
                {m.video}
              </Text>
            </View>
            <Text style={styles.line}>{m.line}</Text>
          </View>
        ))}
      {open && s.moments.length > MOMENTS_SHOWN && (
        <Pressable accessibilityRole="button" onPress={() => setAll(!all)} style={styles.moments}>
          <Text style={styles.linkLabel}>{all ? 'Show fewer' : `Show all ${s.moments.length}`}</Text>
        </Pressable>
      )}
      <View style={styles.buttons}>
        <Button
          kind="raised"
          height={44}
          label="Reject"
          disabled={busy}
          onPress={() => changeStyle({ type: 'reject', title: s.title }, `Learning leaves ${s.title} out`)}
          style={styles.cardButton}
        />
        <Button
          kind="raised"
          Icon={Check}
          height={44}
          label="Accept"
          disabled={busy}
          onPress={() => changeStyle({ type: 'accept', titles: [s.title], seen: [s.text] }, `Added ${s.title} to your style`)}
          style={styles.cardButton}
        />
      </View>
    </View>
  );
}

/** How sure learning is, by how many of its videos and moments show it. */
export function Confidence({ c }: { c: StyleConfidence }) {
  const [label, lit] = LEVEL[c.level];
  return (
    <View accessible accessibilityLabel={`${label} confidence, ${seenIn(c)}`} style={styles.confidence}>
      <View style={styles.bars}>
        {[5, 8, 11].map((height, i) => (
          <View key={height} style={[styles.level, { height }, i < lit && styles.lit]} />
        ))}
      </View>
      <Text style={styles.seen}>
        <Text style={styles.to}>{label}</Text> · {seenIn(c)}
      </Text>
    </View>
  );
}

/** How long a rule that just changed stays lit, so a change made elsewhere is seen where it happened. */
const LIT_MS = 2400;

function useChanged(view: StyleView): Set<string> {
  const before = useRef(view);
  const [changed, setChanged] = useState<Set<string>>(new Set());
  useEffect(() => {
    if (before.current.version === view.version) return;
    setChanged(changedRules(before.current, view));
    before.current = view;
  }, [view]);
  useEffect(() => {
    if (changed.size === 0) return;
    const timer = setTimeout(() => setChanged(new Set()), LIT_MS);
    return () => clearTimeout(timer);
  }, [changed]);
  return changed;
}

function Rules({ view }: { view: StyleView }) {
  const router = useRouter();
  const changed = useChanged(view);
  return (
    <Group title="Your rules">
      {[
        ...view.rules.map((rule) => (
          <RuleRow
            key={`rule:${rule.title}`}
            Icon={ICONS[rule.title] ?? WandSparkles}
            label={rule.title}
            value={rule.byYou ? REASON.edited : rule.summary || 'As written in your style'}
            lit={changed.has(`rule:${rule.title}`)}
            onPress={() => router.push({ pathname: '/style-rule', params: { title: rule.title } })}
          />
        )),
        ...view.own.map((text, i) => (
          <RuleRow key={`own:${i}`} Icon={PenLine} about={ruleParts(text).about} label={ruleParts(text).text} lit={changed.has(`own:${text}`)} onPress={() => editOwn(i, text)} />
        )),
        <RuleRow key="add" Icon={Plus} label="Add a rule" onPress={() => editOwn(null, null)} />,
      ]}
    </Group>
  );
}

/** Asks for a rule of the creator's own, a new one or the one at `index`, which reads `was` as it is shown: one that
 * moved meanwhile is never changed instead. */
function editOwn(index: number | null, was: string | null) {
  const save = (text: string, said: string) => changeStyle({ type: 'setOwn', index, text, was }, said);
  prompt(
    index === null ? 'Add a rule' : 'Your rule',
    'Tell the AI what to do or not to do.',
    [
      { text: 'Cancel', style: 'cancel' },
      ...(index === null ? [] : [{ text: 'Delete', style: 'destructive' as const, onPress: () => save('', 'Removed your rule') }]),
      {
        text: index === null ? 'Add' : 'Save',
        isPreferred: true,
        onPress: (typed?: string) => {
          const text = typed?.trim();
          if (text && text !== was) save(text, index === null ? 'Added your rule' : 'Changed your rule');
        },
      },
    ],
    was ?? '',
  );
}

function RuleRow({
  Icon,
  about,
  label,
  value,
  lit,
  onPress,
}: {
  Icon: LucideIcon;
  /** What a rule of the creator's is about and only for. */
  about?: string | null;
  label: string;
  value?: string;
  lit?: boolean;
  onPress: () => void;
}) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={about ? `${about}: ${label}` : label}
      accessibilityValue={value ? { text: value } : undefined}
      onPress={onPress}
      style={[styles.row, lit && styles.changed]}>
      <Icon size={18} color={color.muted} />
      <Text numberOfLines={value ? 1 : 2} style={styles.rowLabel}>
        {about && <Text style={styles.about}>{about} </Text>}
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

/** A section closed at first, with how much it holds. */
function Fold({ title, count, children }: { title: string; count: number; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  if (count === 0) return null;
  return (
    <View>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`${title}, ${count}`}
        accessibilityState={{ expanded: open }}
        onPress={() => setOpen(!open)}
        style={styles.fold}>
        <Text style={styles.sectionTitle}>
          {title} <Text style={styles.foldCount}>{count}</Text>
        </Text>
        {open ? <ChevronDown size={16} color={color.muted} /> : <ChevronRight size={16} color={color.muted} />}
      </Pressable>
      {open && <Group>{children}</Group>}
    </View>
  );
}

/** The rules learning leaves alone, as the creator chose. */
function NotLearned({ view }: { view: StyleView }) {
  const busy = useStyle((s) => s.busy);
  const rules = view.notLearned.filter((n) => n.reason !== 'edited');
  return (
    <Fold title="Not learned" count={rules.length}>
      {rules.map((rule) => (
        <Row
          key={rule.title}
          label={rule.title}
          detail={REASON[rule.reason]}
          right={
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={`Learn ${rule.title} again`}
              accessibilityState={{ disabled: busy }}
              disabled={busy}
              onPress={() => changeStyle({ type: 'learnAgain', title: rule.title }, `Learning ${rule.title} again`)}
              style={[styles.link, busy && styles.off]}>
              <Text style={styles.linkLabel}>Learn again</Text>
            </Pressable>
          }
        />
      ))}
    </Fold>
  );
}

function LearnedFrom({ view }: { view: StyleView }) {
  const clock = hourCycle();
  return (
    <Fold title="Learned from" count={view.sources.length}>
      {view.sources.map((source, i) => (
        <Row key={i} label={source.title} detail={sourceText(source, clock)} />
      ))}
    </Fold>
  );
}

const styles = StyleSheet.create({
  about: { fontFamily: font.semibold },
  screen: { flex: 1, backgroundColor: color.bg },
  flex: { flex: 1 },
  off: { opacity: 0.4 },
  content: { gap: 16, paddingTop: 4, paddingHorizontal: 20 },
  header: { gap: 4 },
  back: { alignSelf: 'flex-start', marginBottom: 8 },
  titleRow: { minHeight: 44, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  intro: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  failed: { gap: 16, paddingTop: 16 },
  section: { gap: 8 },
  sectionHead: { minHeight: 32, flexDirection: 'row', flexWrap: 'wrap', alignItems: 'center', columnGap: 8 },
  sectionTitle: { color: color.muted, fontFamily: font.semibold, fontSize: 13 },
  count: {
    minHeight: 20,
    minWidth: 20,
    borderRadius: 999,
    paddingHorizontal: 6,
    backgroundColor: color.accentStrong,
    alignItems: 'center',
    justifyContent: 'center',
  },
  countLabel: { color: '#fff', fontFamily: font.bold, fontSize: 11, fontVariant: ['tabular-nums'] },
  link: { minHeight: 44, justifyContent: 'center' },
  all: { marginLeft: 'auto' },
  linkLabel: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
  card: { backgroundColor: color.panel, borderRadius: 20, padding: 16, gap: 8 },
  learning: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  bar: { flexDirection: 'row' },
  percent: { color: color.accent, fontFamily: font.semibold, fontSize: 13, fontVariant: ['tabular-nums'] },
  kind: { color: color.muted, fontFamily: font.semibold, fontSize: 13 },
  change: { color: color.fg, fontFamily: font.semibold, fontSize: 16 },
  emptyText: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  seen: { flexShrink: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  to: { color: color.fg },
  confidence: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  bars: { height: 12, flexDirection: 'row', alignItems: 'flex-end', gap: 2 },
  level: { width: 3, borderRadius: 1, backgroundColor: '#ffffff33' },
  lit: { backgroundColor: color.fg },
  moments: { minHeight: 44, flexDirection: 'row', alignItems: 'center', gap: 4 },
  moment: { gap: 2, paddingBottom: 8 },
  momentHead: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  video: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 12 },
  line: { color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  buttons: { flexDirection: 'row', gap: 8, paddingTop: 4 },
  cardButton: { flex: 1, paddingHorizontal: 12 },
  row: { minHeight: 52, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 16, paddingVertical: 8 },
  changed: { backgroundColor: color.accentTint },
  rowLabel: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  rowValue: { maxWidth: '50%', color: color.muted, fontFamily: font.regular, fontSize: 15 },
  fold: { minHeight: 44, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  foldCount: { color: color.subtle, fontVariant: ['tabular-nums'] },
});
