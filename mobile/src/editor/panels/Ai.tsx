import { useRouter } from 'expo-router';
import { ArrowUp, ChevronDown, CircleCheck, CircleSlash, CircleX, Sparkles, Square, WifiOff } from 'lucide-react-native';
import { useEffect, useRef, useState, type ComponentRef, type ReactNode } from 'react';
import {
  ActivityIndicator,
  Keyboard,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
  useWindowDimensions,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { create } from 'zustand';

import {
  choose,
  followProject,
  aiReady,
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
import { message, useEngine } from '../../engine';
import { Glass } from '../../Glass';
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

function useKeyboard() {
  const [height, setHeight] = useState(0);
  useEffect(() => {
    const shown = Keyboard.addListener('keyboardWillShow', (e) => setHeight(e.endCoordinates.height));
    const hidden = Keyboard.addListener('keyboardWillHide', () => setHeight(0));
    return () => {
      shown.remove();
      hidden.remove();
    };
  }, []);
  return height;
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
  const keyboard = useKeyboard();
  const fullHeight = useAiPanelHeight();
  const { online } = useOnline();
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
  const [draft, setDraft] = useState('');
  const thread = useRef<ComponentRef<typeof ScrollView>>(null);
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
        <View style={styles.head}>
          <Sparkles size={16} color={color.accent} />
          <Text style={styles.title}>AI</Text>
          <View style={styles.spacer} />
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Choose who edits"
            onPress={() => router.push('/ai-picker')}
            style={[styles.picker, !online && styles.dim]}>
            <Text style={styles.pickerLabel}>{ready ? providerName(model) : 'Set up'}</Text>
            <ChevronDown size={12} color={color.muted} />
          </Pressable>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Close AI"
            onPress={() => (onClose ? onClose() : openPanel(null))}
            style={styles.close}>
            <ChevronDown size={16} color={color.muted} />
          </Pressable>
        </View>
      )}
      {!online && (
        <View style={styles.offline}>
          <WifiOff size={18} color={color.muted} />
          <Text style={styles.offlineText}>AI chat needs the internet. Connect to send a message. Editing still works.</Text>
        </View>
      )}
      <View style={[!fit && styles.flex, !online && styles.dim]} pointerEvents={online ? 'auto' : 'none'}>
        <ScrollView
          ref={thread}
          style={fit ? styles.fitted : styles.flex}
          contentContainerStyle={[styles.thread, !!header && styles.columnThread]}
          keyboardShouldPersistTaps="handled"
          onContentSizeChange={() => thread.current?.scrollToEnd({ animated: true })}>
          {!ready && status && (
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
              <Button kind="white" Icon={Sparkles} label="Set up AI" onPress={() => router.push('/ai-picker')} />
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
          {turn && job && <JobRow job={job} />}
          {turn && !job && items.at(-1)?.kind === 'user' && <ActivityIndicator color={color.accent} style={styles.waiting} />}
        </ScrollView>
        {ready && !turn && !items.length && about === 'project' && (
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
          style={[styles.composerWrap, { paddingBottom: header ? keyboard + 14 : keyboard ? 10 : liquidGlass ? 14 : insets.bottom + 8 }]}>
          <View style={[styles.composer, !ready && styles.dim]}>
            <TextInput
              value={draft}
              onChangeText={setDraft}
              editable={ready}
              multiline
              placeholder="Tell AI what to change…"
              placeholderTextColor={color.muted}
              style={[styles.input, !!header && styles.columnInput]}
            />
            {turn ? (
              <Pressable accessibilityRole="button" accessibilityLabel="Stop" onPress={() => stop().catch(() => {})} style={styles.send}>
                <Square size={13} color="#fff" fill="#fff" />
              </Pressable>
            ) : (
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Send"
                accessibilityState={{ disabled: !draft.trim() || !model }}
                onPress={submit}
                style={[styles.send, (!draft.trim() || !model) && styles.dim]}>
                <ArrowUp size={17} color="#fff" />
              </Pressable>
            )}
          </View>
        </View>
      </View>
    </View>
  );

  if (header) return body;
  if (!liquidGlass) return <View style={[styles.solid, { bottom: keyboard, height: fit ? undefined : height }]}>{body}</View>;
  return (
    <View style={[styles.floating, { bottom: keyboard, height: fit ? undefined : height + 16 }]}>
      <Glass radius={40} fill style={styles.full}>
        {body}
      </Glass>
    </View>
  );
}

/** Over the preview while AI edits, in place of the playback row: the editor is locked until the run ends or Stop. */
export function RunPill({ label }: { label: string }) {
  return (
    <View style={styles.runRow}>
      <Glass radius={15} solid="#26262c73">
        <View style={styles.runPill} accessibilityLabel={`AI is editing: ${label}`}>
          <View style={styles.liveDot} />
          <Text style={styles.runLabel}>AI is editing</Text>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Stop AI"
            onPress={() => stop().catch((e) => useEngine.setState({ error: message(e) }))}
            style={styles.stopButton}>
            <View style={styles.stopSquare} />
            <Text style={styles.stopLabel}>Stop</Text>
          </Pressable>
        </View>
      </Glass>
    </View>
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
  if (item.kind === 'agent') return <Answer text={item.text.trim()} />;
  if (item.kind === 'steps')
    return (
      <View style={styles.steps}>
        {item.steps.map((step) => (
          <StepRow key={step.id} step={step} />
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

function StepRow({ step }: { step: Step }) {
  return (
    <View style={styles.step}>
      {step.status === 'running' ? (
        <ActivityIndicator size="small" color={color.accent} style={styles.stepIcon} />
      ) : step.status === 'done' ? (
        <CircleCheck size={15} color={color.ok} />
      ) : step.status === 'failed' ? (
        <CircleX size={15} color={color.danger} />
      ) : (
        <CircleSlash size={15} color={color.muted} />
      )}
      <Text style={styles.stepText}>{step.title}</Text>
      {step.detail && <Text style={styles.stepMeta}>{step.detail}</Text>}
    </View>
  );
}

function JobRow({ job }: { job: Job }) {
  const progress = job.progress ?? null;
  return (
    <View style={styles.steps}>
      <View style={styles.step}>
        <ActivityIndicator size="small" color={color.accent} style={styles.stepIcon} />
        <Text style={styles.stepText}>{JOBS[job.kind] ?? 'Working'}</Text>
        {progress !== null && <Text style={styles.stepMeta}>{Math.round(progress * 100)} %</Text>}
      </View>
      {progress !== null && (
        <View style={styles.track}>
          <View style={[styles.bar, { width: `${Math.max(0, Math.min(1, progress)) * 100}%` }]} />
        </View>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  floating: { position: 'absolute', left: 0, right: 0, padding: 8, backgroundColor: color.bg },
  full: { width: '100%' },
  solid: { position: 'absolute', left: 0, right: 0, backgroundColor: color.panel, borderTopLeftRadius: 20, borderTopRightRadius: 20 },
  flex: { flex: 1 },
  fitted: { flexGrow: 0 },
  dim: { opacity: 0.35 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 8, paddingTop: 14, paddingHorizontal: 16, paddingBottom: 10 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  spacer: { flex: 1 },
  picker: {
    height: 26,
    borderRadius: 13,
    paddingHorizontal: 10,
    gap: 4,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: '#ffffff1a',
  },
  pickerLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  close: { width: 28, height: 28, borderRadius: 14, backgroundColor: '#ffffff1a', alignItems: 'center', justifyContent: 'center' },
  offline: {
    flexDirection: 'row',
    gap: 12,
    alignItems: 'center',
    backgroundColor: color.well,
    borderRadius: 12,
    padding: 12,
    marginHorizontal: 16,
    marginBottom: 8,
  },
  offlineText: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  thread: { gap: 12, paddingTop: 4, paddingHorizontal: 16, paddingBottom: 8 },
  columnThread: { paddingHorizontal: 14 },
  columnInput: { fontSize: 13 },
  signIn: { gap: 12 },
  userRow: { flexDirection: 'row', justifyContent: 'flex-end' },
  bubble: {
    maxWidth: '78%',
    backgroundColor: color.accentStrong,
    borderTopLeftRadius: 16,
    borderTopRightRadius: 16,
    borderBottomRightRadius: 4,
    borderBottomLeftRadius: 16,
    paddingVertical: 9,
    paddingHorizontal: 12,
  },
  userText: { color: '#fff', fontFamily: font.regular, fontSize: 14, lineHeight: 19 },
  agentText: { color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
  answer: { gap: 6 },
  listItem: { flexDirection: 'row', gap: 8, paddingLeft: 2 },
  strong: { fontFamily: font.semibold },
  muted: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  errorText: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  steps: { gap: 8 },
  step: { flexDirection: 'row', alignItems: 'center', gap: 9 },
  stepIcon: { width: 15, height: 15, transform: [{ scale: 0.75 }] },
  stepText: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 13 },
  stepMeta: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  track: { height: 4, borderRadius: 2, backgroundColor: color.raised, overflow: 'hidden' },
  bar: { height: 4, borderRadius: 2, backgroundColor: color.accent },
  waiting: { alignSelf: 'flex-start' },
  options: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  chipsRow: { flexGrow: 0 },
  chips: { gap: 8, paddingHorizontal: 16, paddingBottom: 10 },
  chipsWrap: { flexDirection: 'row', flexWrap: 'wrap' },
  chip: { height: 36, borderRadius: 18, borderWidth: 1, borderColor: '#ffffff24', paddingHorizontal: 12, justifyContent: 'center' },
  chipChosen: { borderColor: color.accent },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  composerWrap: { borderTopWidth: 1, borderTopColor: '#ffffff12', paddingTop: 6, paddingHorizontal: 10 },
  composer: {
    flexDirection: 'row',
    alignItems: 'flex-end',
    gap: 8,
    borderRadius: 22,
    backgroundColor: liquidGlass ? '#ffffff14' : color.raised,
    borderWidth: liquidGlass ? 1 : 0,
    borderColor: '#ffffff30',
    paddingVertical: 6,
    paddingRight: 6,
    paddingLeft: 14,
  },
  input: {
    flex: 1,
    maxHeight: 96,
    minHeight: 32,
    paddingTop: 7,
    paddingBottom: 7,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 15,
  },
  runRow: { alignItems: 'center', paddingBottom: 12 },
  runPill: { height: 30, paddingLeft: 12, paddingRight: 4, gap: 8, flexDirection: 'row', alignItems: 'center' },
  liveDot: { width: 7, height: 7, borderRadius: 4, backgroundColor: color.accent },
  runLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  stopButton: {
    height: 22,
    borderRadius: 11,
    paddingHorizontal: 9,
    gap: 4,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: '#ffffff1f',
  },
  stopSquare: { width: 8, height: 8, borderRadius: 1.5, backgroundColor: color.fg },
  stopLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 11 },
  send: { width: 32, height: 32, borderRadius: 16, backgroundColor: color.accentStrong, alignItems: 'center', justifyContent: 'center' },
});
