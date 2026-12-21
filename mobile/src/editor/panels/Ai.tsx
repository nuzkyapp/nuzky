import { useRouter } from 'expo-router';
import { ArrowUp, Check, ChevronDown, Lock, Sparkles, WifiOff, X } from 'lucide-react-native';
import { useEffect, useRef, useState, type ComponentRef, type ReactNode } from 'react';
import {
  Animated,
  Easing,
  Keyboard,
  PanResponder,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
  useWindowDimensions,
} from 'react-native';
import Svg, { Circle } from 'react-native-svg';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { create } from 'zustand';

import {
  choose,
  followProject,
  aiReady,
  isClaude,
  loadModels,
  loadStatus,
  providerName,
  send,
  stop,
  useAi,
  type AiAbout,
  type ChatItem,
  type Step,
} from '../../ai';
import { ChatGptMark, ClaudeMark } from '../../components/AiMarks';
import { ReportAnswer } from '../../components/ReportAnswer';
import { message, useEngine } from '../../engine';
import { Glass } from '../../Glass';
import { useKeyboardHeight, useReducedMotion } from '../../phone';
import { useOnline, useSettings } from '../../settings';
import { color, font, liquidGlass } from '../../theme';
import type { Job } from '../../types';
import { Button } from '../../ui';
import { openPanel } from '../state';

const STARTERS = ['Cut retakes and long pauses', 'Add captions', 'Make it 30 s'];

const JOBS: Record<string, string> = {
  transcription: 'Transcribing',
  export: 'Exporting',
  activity: 'Scanning picture and sound',
  analysis: 'Analysing',
  reframe: 'Following the face',
  matte: 'Finding the person',
  segment: 'Finding the person',
  describe: 'Describing a clip',
  track: 'Following an object',
};

/** How tall the editor's AI sheet is while it has no conversation, as it measured itself. */
const useEmptyHeight = create<{ height: number }>(() => ({ height: 0 }));

const quiet = (s: { items: ChatItem[]; turn: unknown }) => s.items.length === 0 && !s.turn;

/** The AI sheet's height; the editor keeps the video above it. Without a conversation the sheet is only as tall as
 * what it shows. */
export function useAiPanelHeight() {
  const { height } = useWindowDimensions();
  const insets = useSafeAreaInsets();
  const empty = useAi(quiet);
  const fitted = useEmptyHeight((s) => s.height);
  const full = Math.round(height * 0.44) + (liquidGlass ? 0 : insets.bottom);
  return empty && fitted > 0 ? Math.min(full, fitted) : full;
}

export function AiTool() {
  return <AiPanel />;
}

/** The AI sheet: about the open project in the editor, or about the style over Your style, which `onClose` leaves. With
 * `header` it is the AI column beside the editor with the phone held sideways. */
export function AiPanel({ about = 'project', onClose, header }: { about?: AiAbout; onClose?: () => void; header?: ReactNode }) {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const window = useWindowDimensions();
  const keyboard = useKeyboardHeight();
  const still = useReducedMotion();
  const fullHeight = useAiPanelHeight();
  const demo = useAi((s) => s.demo);
  const online = useOnline().online || demo;
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch ?? null);
  const status = useAi((s) => s.status);
  const claude = useAi((s) => s.claude);
  const items = useAi((s) => s.items);
  const turn = useAi((s) => s.turn);
  const models = useAi((s) => s.models);
  const modelsError = useAi((s) => s.modelsError);
  const model = useSettings((s) => s.aiModel);
  const job = useEngine((s) =>
    Object.values(s.jobs)
      .filter((j) => j.id.startsWith('agent:') && !j.done)
      .at(-1),
  );
  const editing = useEngine((s) => !!s.snapshot?.openRunLabel);
  const [draft, setDraft] = useState('');
  const thread = useRef<ComponentRef<typeof ScrollView>>(null);
  const close = () => (onClose ? onClose() : openPanel(null));
  const pull = useRef(new Animated.Value(0)).current;
  const drag = useRef(
    PanResponder.create({
      onMoveShouldSetPanResponder: (_, g) => g.dy > 6 && Math.abs(g.dy) > Math.abs(g.dx),
      onPanResponderMove: (_, g) => pull.setValue(Math.max(0, g.dy)),
      onPanResponderRelease: (_, g) => {
        if (g.dy > CLOSE_PT || g.vy > 0.8) {
          pull.setValue(0);
          closeRef.current();
        } else Animated.spring(pull, { toValue: 0, useNativeDriver: true }).start();
      },
      onPanResponderTerminate: () => Animated.spring(pull, { toValue: 0, useNativeDriver: true }).start(),
    }),
  ).current;
  const closeRef = useRef(close);
  closeRef.current = close;
  const ready = aiReady({ status, claude });
  const hasModels = models !== null;

  useEffect(() => followProject(epoch), [epoch]);
  useEffect(() => {
    loadStatus().catch(() => {});
  }, []);
  useEffect(() => {
    if (ready && online && !hasModels) loadModels();
  }, [ready, online, hasModels]);

  const height = keyboard ? Math.min(fullHeight, window.height - keyboard - insets.top - 24) : fullHeight;
  const fit = !header && about === 'project' && quiet({ items, turn });
  const fadeFrom = header || !liquidGlass ? color.panel : SHEET_FILL;

  const submit = () => {
    const text = draft.trim();
    if (!text || turn || !model || !online) return;
    setDraft('');
    Keyboard.dismiss();
    send(text, about);
  };

  const body = (
    <View
      style={header ? styles.flex : { height: fit ? undefined : height, width: liquidGlass ? window.width - 16 : window.width }}
      onLayout={fit ? (e) => useEmptyHeight.setState({ height: Math.round(e.nativeEvent.layout.height) }) : undefined}>
      {header ?? (
        <View {...drag.panHandlers}>
          <Pressable accessibilityRole="button" accessibilityLabel="Close AI" onPress={close} style={styles.grabberRow}>
            <View style={styles.grabber} />
          </Pressable>
          <View style={styles.head}>
            {demo && <Text style={styles.pickerLabel}>Sample edit, no AI runs</Text>}
            <Pressable
              accessibilityRole="button"
              accessibilityLabel="Choose who edits"
              hitSlop={8}
              onPress={() => router.push('/ai-picker')}
              style={[styles.picker, !online && styles.dim, demo && styles.gone]}>
              <View style={[styles.agentMark, { backgroundColor: isClaude(model) ? '#d97757' : '#10a37f' }]}>
                {isClaude(model) ? <ClaudeMark size={14} /> : <ChatGptMark size={15} />}
              </View>
              <Text style={styles.pickerLabel}>{providerName(model)}</Text>
              <ChevronDown size={16} color={color.muted} />
            </Pressable>
          </View>
        </View>
      )}
      {!online && (
        <View style={styles.offline}>
          <WifiOff size={18} color={color.muted} />
          <Text style={styles.offlineText}>AI chat needs the internet. Connect to send a message. Editing still works.</Text>
        </View>
      )}
      <View style={[!fit && styles.flex, !online && styles.dim]} pointerEvents={online ? 'auto' : 'none'}>
        <View style={fit ? undefined : styles.flex}>
          <ScrollView
            ref={thread}
            style={fit ? styles.fitted : styles.flex}
            contentContainerStyle={[styles.thread, !!header && styles.columnThread]}
            keyboardShouldPersistTaps="handled"
            onContentSizeChange={() => thread.current?.scrollToEnd({ animated: !still })}>
            {!ready && status && !demo && (
              <View style={styles.signIn}>
                <Text style={styles.agentText}>
                  {status.state === 'signedIn' && !status.plan
                    ? "ChatGPT hasn't allowed Nuzky to use your plan yet. Sign in again and allow it, or edit with Claude."
                    : status.state === 'signedOut' && status.notice === 'ended'
                      ? 'Your ChatGPT sign-in ended. Sign in again, or edit with Claude.'
                      : about === 'style'
                        ? 'Talk your style through with AI. It changes how it edits every video.'
                        : 'Tell AI what to change in your own words. It edits this video with Claude or ChatGPT.'}
                </Text>
                <Button Icon={Sparkles} label="Set up AI" onPress={() => router.push('/ai-picker')} />
              </View>
            )}
            {ready && modelsError && !models && (
              <View style={styles.signIn}>
                <Text style={styles.errorText}>{modelsError}</Text>
                <Button kind="raised" label="Try again" onPress={loadModels} />
              </View>
            )}
            {items.map((item, i) => (
              <Item key={i} item={item} about={about} onRetry={setDraft} />
            ))}
          </ScrollView>
          <View pointerEvents="none" style={[styles.fade, { backgroundImage: `linear-gradient(to bottom, ${fadeFrom}, ${fadeFrom}00)` }]} />
        </View>
        {ready && !demo && !turn && !items.length && about === 'project' && (
          <ScrollView
            horizontal={!header}
            scrollEnabled={!header}
            showsHorizontalScrollIndicator={false}
            style={styles.chipsRow}
            contentContainerStyle={[styles.chips, !!header && styles.chipsWrap]}>
            {STARTERS.map((text) => (
              <Pressable key={text} accessibilityRole="button" hitSlop={4} onPress={() => setDraft(text)} style={styles.chip}>
                <Text style={styles.chipLabel}>{text}</Text>
              </Pressable>
            ))}
          </ScrollView>
        )}
        <View
          style={[styles.composerWrap, { paddingBottom: header ? keyboard + 14 : keyboard ? 10 : liquidGlass ? 16 : insets.bottom + 8 }]}>
          {turn ? (
            <EditingBar job={job} editing={editing} />
          ) : ready && !demo ? (
            <View style={styles.composer}>
              <TextInput
                value={draft}
                onChangeText={setDraft}
                multiline
                placeholder="Tell AI what to change…"
                placeholderTextColor={color.muted}
                style={[styles.input, !!header && styles.columnInput]}
              />
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Send"
                accessibilityState={{ disabled: !draft.trim() || !model }}
                onPress={submit}
                style={[styles.send, (!draft.trim() || !model) && styles.dim]}>
                <ArrowUp size={18} color="#fff" />
              </Pressable>
            </View>
          ) : null}
        </View>
      </View>
    </View>
  );

  if (header) return body;
  const moved = { transform: [{ translateY: pull }] };
  if (!liquidGlass)
    return <Animated.View style={[styles.solid, moved, { bottom: keyboard, height: fit ? undefined : height }]}>{body}</Animated.View>;
  return (
    <Animated.View style={[styles.floating, moved, { bottom: keyboard, height: fit ? undefined : height + 16 }]}>
      <Glass radius={40} tint={SHEET_TINT} shadow={SHEET_SHADOW} fill style={styles.full}>
        {body}
      </Glass>
    </Animated.View>
  );
}

/** Over the preview while AI edits and its sheet is closed, in place of the playback row: Stop is here too. */
export function RunPill({ label }: { label: string }) {
  return (
    <View style={styles.runRow}>
      <Glass radius={22}>
        <View style={styles.runPill} accessibilityLabel={`AI is editing: ${label}`}>
          <View style={styles.liveDot} />
          <Text style={styles.runLabel}>AI is editing</Text>
          <StopButton height={36} />
        </View>
      </Glass>
    </View>
  );
}

function StopButton({ height }: { height: number }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel="Stop AI"
      onPress={() => stop().catch((e) => useEngine.setState({ error: message(e) }))}
      style={({ pressed }) => [styles.stopButton, { height, borderRadius: height / 2 }, pressed && styles.pressed]}>
      <View style={styles.stopSquare} />
      <Text style={styles.stopLabel}>Stop</Text>
    </Pressable>
  );
}

function EditingBar({ job, editing }: { job: Job | undefined; editing: boolean }) {
  const progress = job?.progress ?? null;
  const label = job
    ? `${JOBS[job.kind] ?? 'Working'}${progress !== null ? ` · ${Math.round(progress * 100)} %` : ''}`
    : editing
      ? 'Editing'
      : 'Working';
  return (
    <View style={styles.editing}>
      <View style={styles.status}>
        <View style={styles.statusLine}>
          {editing && <Lock size={13} color={color.muted} />}
          <Text numberOfLines={1} style={styles.statusLabel}>
            {label}
          </Text>
        </View>
        <View style={styles.track}>
          {progress !== null ? <View style={[styles.bar, { width: `${Math.max(0, Math.min(1, progress)) * 100}%` }]} /> : <Sweep />}
        </View>
      </View>
      <StopButton height={40} />
    </View>
  );
}

function Sweep() {
  const [width, setWidth] = useState(0);
  const at = useRef(new Animated.Value(0)).current;
  const still = useReducedMotion();
  useEffect(() => {
    if (still) return at.setValue(0.5);
    const loop = Animated.loop(
      Animated.timing(at, { toValue: 1, duration: 1400, easing: Easing.inOut(Easing.ease), useNativeDriver: true }),
    );
    loop.start();
    return () => loop.stop();
  }, [at, still]);
  const piece = width * 0.3;
  return (
    <View style={StyleSheet.absoluteFill} onLayout={(e) => setWidth(e.nativeEvent.layout.width)}>
      {width > 0 && (
        <Animated.View
          style={[
            styles.bar,
            { width: piece, transform: [{ translateX: at.interpolate({ inputRange: [0, 1], outputRange: [-piece, width] }) }] },
          ]}
        />
      )}
    </View>
  );
}

function Spinner() {
  const turn = useRef(new Animated.Value(0)).current;
  const still = useReducedMotion();
  useEffect(() => {
    if (still) return;
    const loop = Animated.loop(Animated.timing(turn, { toValue: 1, duration: 900, easing: Easing.linear, useNativeDriver: true }));
    loop.start();
    return () => loop.stop();
  }, [turn, still]);
  const r = 8.9;
  const around = 2 * Math.PI * r;
  return (
    <Animated.View
      style={[styles.mark, { transform: [{ rotate: turn.interpolate({ inputRange: [0, 1], outputRange: ['0deg', '360deg'] }) }] }]}>
      <Svg width={20} height={20}>
        <Circle
          cx={10}
          cy={10}
          r={r}
          stroke={color.accent}
          strokeWidth={2.2}
          strokeLinecap="round"
          fill="none"
          strokeDasharray={[around * (250 / 360), around]}
        />
      </Svg>
    </Animated.View>
  );
}

function Item({ item, about, onRetry }: { item: ChatItem; about: AiAbout; onRetry: (text: string) => void }) {
  if (item.kind === 'user')
    return (
      <View style={styles.userRow}>
        <View style={styles.bubble}>
          <Text style={styles.userText}>{item.text}</Text>
        </View>
      </View>
    );
  if (item.kind === 'agent')
    return (
      <View>
        <Answer text={item.text.trim()} />
        <ReportAnswer text={item.text.trim()} />
      </View>
    );
  if (item.kind === 'steps')
    return (
      <View style={styles.card}>
        {item.steps.map((step, i) => (
          <StepRow key={step.id} step={step} last={i === item.steps.length - 1} />
        ))}
      </View>
    );
  if (item.kind === 'stopped') return <Text style={styles.muted}>Stopped. Its edits so far stay; Undo removes them.</Text>;
  if (item.kind === 'error')
    return (
      <View style={styles.steps}>
        <Text style={styles.errorText}>{item.message}</Text>
        {item.retry && (
          <Pressable accessibilityRole="button" onPress={() => onRetry(item.retry!)}>
            <Text style={styles.link}>Try again</Text>
          </Pressable>
        )}
      </View>
    );
  return (
    <View style={styles.steps}>
      {item.question && <Text style={styles.agentText}>{item.question}</Text>}
      <View style={styles.options}>
        {item.options.map((option) => (
          <Pressable
            key={option.label}
            accessibilityRole="button"
            accessibilityState={{ selected: item.chosen === option.label, disabled: item.chosen !== null }}
            disabled={item.chosen !== null}
            onPress={() => choose(item.id, option.label, about)}
            style={[
              styles.chip,
              item.chosen === option.label && styles.chipChosen,
              item.chosen !== null && item.chosen !== option.label && styles.dim,
            ]}>
            <Text style={styles.chipLabel}>{option.label}</Text>
          </Pressable>
        ))}
      </View>
    </View>
  );
}

/** The AI's answer with the Markdown models write: bold, headings and bulleted or numbered lists. */
function Answer({ text }: { text: string }) {
  return (
    <View style={styles.answer}>
      {text.split(/\n+/).map((line, i) => {
        const item = line.match(/^\s*(?:[-*•]|(\d+)[.)])\s+(.*)$/);
        const heading = line.match(/^#{1,6}\s+(.*)$/);
        if (item)
          return (
            <View key={i} style={styles.listItem}>
              <Text style={styles.agentText}>{item[1] ? `${item[1]}.` : '•'}</Text>
              <Text style={[styles.agentText, styles.flex]}>{inline(item[2])}</Text>
            </View>
          );
        return (
          <Text key={i} style={[styles.agentText, heading && styles.strong]}>
            {inline(heading ? heading[1] : line)}
          </Text>
        );
      })}
    </View>
  );
}

const inline = (line: string) =>
  line.split(/(\*\*[^*]+\*\*|`[^`]+`)/).map((part, i) =>
    part.startsWith('**') && part.endsWith('**') && part.length > 4 ? (
      <Text key={i} style={styles.strong}>
        {part.slice(2, -2)}
      </Text>
    ) : part.startsWith('`') && part.endsWith('`') && part.length > 2 ? (
      part.slice(1, -1)
    ) : (
      part
    ),
  );

function StepRow({ step, last }: { step: Step; last: boolean }) {
  return (
    <View style={[styles.step, !last && styles.stepLine]}>
      {step.status === 'running' ? (
        <Spinner />
      ) : step.status === 'done' ? (
        <View style={[styles.mark, styles.markDone]}>
          <Check size={13} color={color.ok} strokeWidth={3} />
        </View>
      ) : step.status === 'failed' ? (
        <View style={[styles.mark, styles.markFailed]}>
          <X size={13} color={color.danger} strokeWidth={3} />
        </View>
      ) : (
        <View style={[styles.mark, styles.markStopped]} />
      )}
      <Text
        numberOfLines={1}
        style={[styles.stepText, step.status === 'running' && styles.stepRunning, step.status === 'stopped' && styles.stepStopped]}>
        {step.title}
      </Text>
      {step.detail && (
        <Text numberOfLines={1} style={[styles.stepMeta, /^[\d−-]/.test(step.detail) && styles.stepMono]}>
          {step.detail}
        </Text>
      )}
    </View>
  );
}

const CLOSE_PT = 80;
const FADE = 12;
const SHEET_TINT = '#1c1c20e6';
const SHEET_FILL = '#131316';
const SHEET_SHADOW = '0px -6px 30px #00000099';

const styles = StyleSheet.create({
  floating: { position: 'absolute', left: 0, right: 0, padding: 8, backgroundColor: color.bg },
  full: { width: '100%' },
  solid: {
    position: 'absolute',
    left: 0,
    right: 0,
    backgroundColor: color.panel,
    borderTopLeftRadius: 34,
    borderTopRightRadius: 34,
    borderTopWidth: 1,
    borderColor: color.rim,
  },
  flex: { flex: 1 },
  fitted: { flexGrow: 0 },
  dim: { opacity: 0.35 },
  pressed: { filter: [{ brightness: 0.9 }] },
  grabberRow: { alignItems: 'center', paddingTop: 8, paddingBottom: 10 },
  grabber: { width: 36, height: 5, borderRadius: 3, backgroundColor: '#ffffff40' },
  head: { flexDirection: 'row', alignItems: 'center', minHeight: 30, paddingLeft: 20, paddingRight: 16 },
  picker: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  gone: { display: 'none' },
  agentMark: { width: 24, height: 24, borderRadius: 7, alignItems: 'center', justifyContent: 'center', marginRight: 4 },
  pickerLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  offline: {
    flexDirection: 'row',
    gap: 12,
    alignItems: 'center',
    backgroundColor: '#ffffff0a',
    borderRadius: 16,
    padding: 12,
    marginHorizontal: 16,
    marginBottom: 10,
  },
  offlineText: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  thread: { gap: 10, paddingTop: FADE, paddingHorizontal: 16, paddingBottom: 10 },
  fade: { position: 'absolute', top: 0, left: 0, right: 0, height: FADE },
  columnThread: { paddingHorizontal: 14 },
  columnInput: { fontSize: 13 },
  signIn: { gap: 12, paddingHorizontal: 4 },
  userRow: { flexDirection: 'row', justifyContent: 'flex-end' },
  bubble: {
    maxWidth: '78%',
    backgroundColor: color.raised,
    borderTopLeftRadius: 18,
    borderTopRightRadius: 18,
    borderBottomRightRadius: 6,
    borderBottomLeftRadius: 18,
    paddingVertical: 10,
    paddingHorizontal: 14,
  },
  userText: { color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 19 },
  agentText: { color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
  answer: { gap: 6 },
  listItem: { flexDirection: 'row', gap: 8, paddingLeft: 2 },
  strong: { fontFamily: font.semibold },
  muted: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  errorText: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  steps: { gap: 8 },
  card: { backgroundColor: '#ffffff0a', borderRadius: 16, paddingHorizontal: 14, paddingVertical: 4 },
  step: { height: 36, flexDirection: 'row', alignItems: 'center', gap: 10 },
  stepLine: { borderBottomWidth: 1, borderBottomColor: '#ffffff12' },
  mark: { width: 20, height: 20, borderRadius: 10, alignItems: 'center', justifyContent: 'center' },
  markDone: { backgroundColor: '#30d15826' },
  markFailed: { backgroundColor: '#ff453a26' },
  markStopped: { borderWidth: 1.5, borderColor: '#ffffff33' },
  stepText: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  stepRunning: { fontFamily: font.semibold },
  stepStopped: { color: color.muted },
  stepMeta: { maxWidth: '45%', color: color.muted, fontFamily: font.regular, fontSize: 12 },
  stepMono: { fontFamily: font.mono },
  track: { height: 4, borderRadius: 2, backgroundColor: '#ffffff1f', overflow: 'hidden' },
  bar: { height: 4, borderRadius: 2, backgroundColor: color.accent },
  options: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  chipsRow: { flexGrow: 0 },
  chips: { gap: 8, paddingHorizontal: 16, paddingBottom: 10 },
  chipsWrap: { flexDirection: 'row', flexWrap: 'wrap' },
  chip: { height: 36, borderRadius: 18, backgroundColor: '#ffffff0f', paddingHorizontal: 14, justifyContent: 'center' },
  chipChosen: { backgroundColor: '#2997ff26' },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  composerWrap: { paddingHorizontal: 16 },
  composer: {
    minHeight: 52,
    flexDirection: 'row',
    alignItems: 'flex-end',
    gap: 10,
    borderRadius: 26,
    backgroundColor: '#ffffff0f',
    paddingVertical: 6,
    paddingRight: 6,
    paddingLeft: 16,
  },
  input: {
    flex: 1,
    maxHeight: 96,
    minHeight: 40,
    paddingTop: 10,
    paddingBottom: 10,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 15,
  },
  send: { width: 40, height: 40, borderRadius: 20, backgroundColor: color.accentStrong, alignItems: 'center', justifyContent: 'center' },
  editing: {
    height: 52,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 10,
    borderRadius: 26,
    backgroundColor: '#ffffff0f',
    paddingLeft: 16,
    paddingRight: 6,
  },
  status: { flex: 1, gap: 5 },
  statusLine: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  statusLabel: { flexShrink: 1, color: color.muted, fontFamily: font.medium, fontSize: 12 },
  runRow: { height: 48, marginBottom: 9, alignItems: 'center', justifyContent: 'center' },
  runPill: { height: 44, paddingLeft: 14, paddingRight: 4, gap: 8, flexDirection: 'row', alignItems: 'center' },
  liveDot: { width: 6, height: 6, borderRadius: 3, backgroundColor: color.accent },
  runLabel: { color: color.accent, fontFamily: font.semibold, fontSize: 12 },
  stopButton: { paddingHorizontal: 14, gap: 6, flexDirection: 'row', alignItems: 'center', backgroundColor: '#ffffff' },
  stopSquare: { width: 10, height: 10, borderRadius: 2, backgroundColor: '#000' },
  stopLabel: { color: '#000', fontFamily: font.semibold, fontSize: 14 },
});
