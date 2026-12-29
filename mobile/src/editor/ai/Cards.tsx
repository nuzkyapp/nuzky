import { File } from 'expo-file-system';
import { useRouter } from 'expo-router';
import {
  AudioLines,
  Check,
  ChevronDown,
  ChevronRight,
  CircleAlert,
  CircleStop,
  Clapperboard,
  Film,
  Image as ImageIcon,
  Info,
  TriangleAlert,
  Undo2,
  X,
  type LucideIcon,
} from 'lucide-react-native';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Animated, Easing, Image, Linking, Pressable, StyleSheet, Text, View } from 'react-native';
import Svg, { Circle } from 'react-native-svg';

import { grouped, rowDetail, type RunChange, type Step } from '../../../../src/lib/agentSteps';
import { findClip } from '../../../../src/lib/project';
import {
  NAMES,
  PROVIDERS,
  WAIT,
  answer,
  askInstead,
  exportRecap,
  exportedPath,
  moveToNewChat,
  newChat,
  providerOf,
  providerReady,
  signIn,
  tryAgain,
  undoRun,
  useAi,
  type AiAbout,
  type AiFile,
  type ChatItem,
  type KeyProvider,
} from '../../ai';
import { ChatGptMark } from '../../components/AiMarks';
import { copyCredits } from '../../credits';
import { call, fail as tell, fileUri, seek, useEngine } from '../../engine';
import { say } from '../../Messages';
import { useReducedMotion } from '../../phone';
import { useSettings } from '../../settings';
import { color, font, gallery, time } from '../../theme';
import { addToPhotos, creditsOf, photosError, post, saveToFiles } from '../ExportDone';
import { select, useEditor, useLock } from '../state';
import { madeName, madeSize, openMade } from './made';

const CHATGPT_USAGE = 'https://chatgpt.com/settings/usage';
const BILLING: Record<KeyProvider, { label: string; url: string }> = {
  claude: { label: 'Claude Console', url: 'https://platform.claude.com' },
  openrouter: { label: 'OpenRouter credit', url: 'https://openrouter.ai/settings/credits' },
};

const signInAgain = () => signIn().then((why) => why && useEngine.setState({ error: why }), tell);

/** A small button in a card, as wide as its label; `reason`: why it cannot act, which pressing it says. */
export function CardButton({
  label,
  Icon,
  prominent,
  reason,
  busy,
  onPress,
}: {
  label: string;
  Icon?: LucideIcon;
  prominent?: boolean;
  reason?: string | null;
  busy?: boolean;
  onPress: () => void;
}) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ disabled: !!reason, busy }}
      accessibilityHint={reason ?? undefined}
      hitSlop={{ top: 5, bottom: 5 }}
      onPress={() => (reason ? say(reason) : onPress())}
      style={({ pressed }) => [styles.button, prominent && styles.prominent, !!reason && styles.dim, pressed && !reason && styles.pressed]}>
      {Icon && <Icon size={14} color={color.fg} />}
      <Text numberOfLines={1} style={styles.buttonLabel}>
        {label}
      </Text>
    </Pressable>
  );
}

/** What happened, with its icon, and what can be done about it. */
export function Card({ icon, title, right, children }: { icon: ReactNode; title: string; right?: ReactNode; children?: ReactNode }) {
  return (
    <View style={styles.card}>
      <View style={styles.cardHead}>
        {icon}
        <Text style={styles.cardTitle}>{title}</Text>
        {right}
      </View>
      {children}
    </View>
  );
}

/** The steps of an answer: each kind of work one row, and once the AI has answered after them, all behind their count. */
export function Steps({ steps, collapsed }: { steps: Step[]; collapsed: boolean }) {
  const [open, setOpen] = useState(!collapsed);
  useEffect(() => setOpen(!collapsed), [collapsed]);
  const rows = grouped(steps);
  if (collapsed && !open)
    return (
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: false }}
        onPress={() => setOpen(true)}
        hitSlop={6}
        style={styles.folded}>
        <ChevronRight size={14} color={color.muted} />
        <Text style={styles.muted}>{rows.length === 1 ? '1 step' : `${rows.length} steps`}</Text>
      </Pressable>
    );
  return (
    <View style={styles.steps}>
      {rows.map((step, i) => (
        <View key={step.id} style={[styles.step, i < rows.length - 1 && styles.stepLine]}>
          <Mark status={step.status} />
          <Text
            numberOfLines={1}
            style={[
              styles.stepText,
              step.status === 'running' && styles.semibold,
              (step.status === 'stopped' || step.status === 'interrupted') && styles.quiet,
            ]}>
            {step.title}
          </Text>
          {rowDetail(step) && (
            <Text numberOfLines={1} style={[styles.stepMeta, /^[\d−-]/.test(rowDetail(step)!) && styles.mono]}>
              {rowDetail(step)}
            </Text>
          )}
        </View>
      ))}
    </View>
  );
}

function Mark({ status }: { status: Step['status'] }) {
  if (status === 'running') return <Spinner />;
  if (status === 'done')
    return (
      <View style={[styles.mark, styles.markDone]}>
        <Check size={13} color={color.ok} strokeWidth={3} />
      </View>
    );
  if (status === 'failed')
    return (
      <View style={[styles.mark, styles.markFailed]}>
        <X size={13} color={color.danger} strokeWidth={3} />
      </View>
    );
  return <View style={[styles.mark, styles.markStopped]} />;
}

export function Spinner({ size = 20 }: { size?: number }) {
  const turn = useRef(new Animated.Value(0)).current;
  const still = useReducedMotion();
  useEffect(() => {
    if (still) return;
    const loop = Animated.loop(Animated.timing(turn, { toValue: 1, duration: 900, easing: Easing.linear, useNativeDriver: true }));
    loop.start();
    return () => loop.stop();
  }, [turn, still]);
  const r = size / 2 - 1.1;
  const around = 2 * Math.PI * r;
  return (
    <Animated.View
      style={[styles.mark, { width: size, height: size }, { transform: [{ rotate: turn.interpolate({ inputRange: [0, 1], outputRange: ['0deg', '360deg'] }) }] }]}>
      <Svg width={size} height={size}>
        <Circle
          cx={size / 2}
          cy={size / 2}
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

/** The choices the AI offers, each with what it does; `past`: from an earlier visit, when nobody waits for the answer. */
export function Options({ item, about, past }: { item: Extract<ChatItem, { kind: 'options' }>; about: AiAbout; past: boolean }) {
  const busy = useAi((s) => !!s.turn);
  const why =
    item.chosen !== null ? 'You answered this already.' : past ? 'This is from an earlier visit. Write your answer.' : busy ? WAIT : null;
  return (
    <View style={styles.options}>
      {item.question && (
        <Text selectable style={styles.text}>
          {item.question}
        </Text>
      )}
      {item.options.map((option) => {
        const chosen = item.chosen === option.label;
        return (
          <Pressable
            key={option.label}
            accessibilityRole="button"
            accessibilityState={{ selected: chosen, disabled: !!why }}
            accessibilityHint={(!chosen && why) || undefined}
            onPress={() => (why ? !chosen && say(why) : answer(item.id, option.label, about).catch(tell))}
            style={[styles.option, chosen ? styles.chosen : !!why && styles.dim]}>
            <View style={styles.flex}>
              <Text style={styles.optionLabel}>{option.label}</Text>
              {option.detail && <Text style={styles.detail}>{option.detail}</Text>}
            </View>
            {chosen && <Check size={16} color={color.accent} strokeWidth={2.5} />}
          </Pressable>
        );
      })}
    </View>
  );
}

/** Shows on the timeline what a line of a run is about, in the AI sheet's place. */
function show(change: RunChange) {
  const project = useEngine.getState().snapshot?.project;
  const found = project ? change.clipIds.flatMap((id) => findClip(project, id) ?? []) : [];
  if (change.atUs !== null) seek(change.atUs);
  if (found.length === 1) return select({ trackId: found[0].track.id, clipId: found[0].clip.id });
  select(null);
  if (found.length > 1) useEditor.setState({ picked: found.map(({ clip }) => clip.id) });
}

/** What changed, a line each; one about clips shows them on the timeline, unless it was `undone` or is from an earlier visit. */
export function Changes({ changes, past, undone }: { changes: RunChange[]; past: boolean; undone?: boolean }) {
  const project = useEngine((s) => s.snapshot?.project);
  const shows = (change: RunChange) =>
    !undone && !past && !!project && (change.atUs !== null || change.clipIds.some((id) => findClip(project, id)));
  return (
    <View style={styles.changes}>
      {changes.map((change, i) => {
        const go = shows(change);
        return (
          <Pressable
            key={i}
            accessibilityRole={go ? 'button' : 'text'}
            accessibilityHint={go ? 'Shows it on the timeline' : undefined}
            disabled={!go}
            onPress={() => show(change)}
            style={[styles.change, go && styles.changeGoes]}>
            <Text style={[styles.changeText, undone && styles.quiet]}>{change.text}</Text>
            {change.atUs !== null && change.atUs >= 500_000 && <Text style={styles.at}>{time(change.atUs)}</Text>}
            {go && <ChevronRight size={14} color={color.subtle} />}
          </Pressable>
        );
      })}
    </View>
  );
}

/** Takes back all that a run changed, while nothing newer is on top of it. */
export function UndoRun({ runId }: { runId: string }) {
  const newest = useEngine((s) => s.snapshot?.undoRun === runId);
  const lock = useLock();
  const [undoing, setUndoing] = useState(false);
  const undo = async () => {
    if (undoing) return;
    setUndoing(true);
    await undoRun(runId).catch(tell);
    setUndoing(false);
  };
  const reason = lock ?? (newest ? null : 'Later changes are on top of this. Undo them first.');
  return <CardButton label="Undo" Icon={Undo2} busy={undoing} reason={reason} onPress={undo} />;
}

/** What a run of the AI changed, from comparing the project before and after it, with Undo for all of it. `past`: from an
 * earlier visit, which Undo cannot take back any more; Versions can. */
export function RunCard({ item, past }: { item: Extract<ChatItem, { kind: 'run' }>; past: boolean }) {
  const Icon = item.undone ? Undo2 : item.stopped ? CircleStop : Check;
  const label = item.undone ? `Undone: ${item.label}` : item.stopped ? `Stopped: ${item.label}` : item.label;
  return (
    <Card
      icon={<Icon size={16} color={item.undone || item.stopped ? color.muted : color.ok} strokeWidth={2.5} />}
      title={label}
      right={item.changed && !item.undone && !past ? <UndoRun runId={item.runId} /> : undefined}>
      {item.changes.length > 0 ? (
        <Changes changes={item.changes} past={past} undone={item.undone} />
      ) : (
        !item.changed && !past && <Text style={styles.muted}>Nothing in the project changed.</Text>
      )}
      {item.cut && !item.undone && <Recap runId={item.runId} />}
    </Card>
  );
}

/** Makes a short vertical video of how the run cut the video, which then shows under the card. */
function Recap({ runId }: { runId: string }) {
  const recap = useAi((s) => s.recap);
  const progress = useEngine((s) => (recap?.runId === runId && recap.job ? (s.jobs[recap.job]?.progress ?? 0) : 0));
  if (recap?.runId !== runId)
    return (
      <View style={styles.buttons}>
        <CardButton
          label="Export recap"
          Icon={Clapperboard}
          reason={recap ? 'Another recap is being made.' : null}
          onPress={() => exportRecap(runId).then((file) => file && openMade(file))}
        />
      </View>
    );
  return (
    <View style={styles.buttons}>
      <Text style={[styles.muted, styles.flex, styles.tabular]}>Making the recap · {Math.round(progress * 100)} %</Text>
      <CardButton label="Stop" onPress={() => recap.job && call('cancel', { id: recap.job }).catch(tell)} />
    </View>
  );
}

const FILE_ICON: Record<AiFile['what'], LucideIcon> = { video: Film, cover: ImageIcon, sound: AudioLines };

/** A file the AI exported: a tap opens it, and it goes to Photos or Files or to another app from here. */
export function FileCard({ file }: { file: AiFile }) {
  const path = exportedPath(file.name);
  const [here] = useState(() => new File(fileUri(path)).exists);
  const [credits] = useState(() => (here ? creditsOf(path) : null));
  const [saving, setSaving] = useState<'no' | 'now' | 'done'>('no');
  const Icon = FILE_ICON[file.what];
  const sound = file.what === 'sound';
  const save = async () => {
    if (saving !== 'no') return;
    setSaving('now');
    try {
      if (sound) setSaving((await saveToFiles({ path })) ? 'done' : 'no');
      else {
        await addToPhotos(path);
        setSaving('done');
      }
    } catch (e) {
      setSaving('no');
      useEngine.setState({ error: photosError(e) });
    }
  };
  const place = sound ? 'Files' : gallery;
  return (
    <View style={styles.card}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`${madeName(file.name)}, ${madeSize(file)}`}
        accessibilityState={{ disabled: !here || sound }}
        disabled={!here || sound}
        onPress={() => openMade(file)}
        style={styles.file}>
        <View style={styles.fileIcon}>
          {here && file.what === 'cover' ? (
            <Image source={{ uri: fileUri(path) }} style={StyleSheet.absoluteFill} resizeMode="cover" />
          ) : (
            <Icon size={18} color={color.fg} />
          )}
        </View>
        <View style={styles.flex}>
          <Text numberOfLines={1} style={styles.cardTitle}>
            {madeName(file.name)}
          </Text>
          <Text numberOfLines={1} style={[styles.detail, styles.tabular]}>
            {here ? madeSize(file) : 'No longer kept. Ask the AI to export it again.'}
          </Text>
        </View>
        {here && !sound && <ChevronRight size={16} color={color.subtle} />}
      </Pressable>
      {here && (
        <View style={styles.buttons}>
          <CardButton
            prominent={saving === 'no'}
            label={saving === 'done' ? `Saved to ${place}` : saving === 'now' ? 'Saving…' : `Save to ${place}`}
            Icon={saving === 'done' ? Check : undefined}
            busy={saving === 'now'}
            onPress={save}
          />
          <CardButton label="Share" onPress={() => post('more', { path }).catch(tell)} />
          {credits && <CardButton label="Copy credits" onPress={() => copyCredits(credits)} />}
        </View>
      )}
    </View>
  );
}

/** Why a message failed and the way on. `last`: the conversation ends with it. */
export function ErrorCard({ item, about, last }: { item: Extract<ChatItem, { kind: 'error' }>; about: AiAbout; last: boolean }) {
  const router = useRouter();
  const provider = useSettings((s) => providerOf(s.aiModel));
  const other = useAi((s) => PROVIDERS.find((p) => p !== provider && providerReady(p, s)));
  const busy = useAi((s) => !!s.turn);
  const name = NAMES[provider];
  const visit = (url: string) => Linking.openURL(url).catch(tell);
  const reason = busy ? WAIT : null;
  const retry = <CardButton label="Try again" reason={reason} onPress={() => tryAgain(item, about).catch(tell)} />;
  const instead = other && (
    <CardButton label={`Ask ${NAMES[other]} instead`} reason={reason} onPress={() => askInstead(item, other)} />
  );
  const main = (label: string, onPress: () => void) => <CardButton prominent label={label} onPress={onPress} />;
  const kept = item.retry ? item.message : `${item.message} Your message is still here.`;
  const danger = <CircleAlert size={16} color={color.danger} />;
  const warn = <TriangleAlert size={16} color={color.warn} />;

  const [icon, title, text, buttons]: [ReactNode, string, string, ReactNode] =
    item.code === 'SESSION_GONE'
      ? [warn, `This chat is too long for ${name}`, item.message, main('New chat with this message', () => moveToNewChat(item))]
      : item.code === 'NOT_SIGNED_IN'
        ? [
            danger,
            provider === 'chatgpt' ? "ChatGPT isn't signed in" : `${name} needs a working API key`,
            kept,
            <>
              {provider === 'chatgpt'
                ? main('Sign in', signInAgain)
                : main('API key', () => router.push({ pathname: '/ai-key', params: { provider } }))}
              {retry}
              {instead}
            </>,
          ]
        : item.code === 'USAGE_LIMIT'
          ? [
              // OpenAI asks to keep ChatGPT's identity on its usage limit.
              provider === 'chatgpt' ? <ChatGptMark size={16} /> : warn,
              provider === 'chatgpt' ? "ChatGPT can't run on your plan right now" : `${name} reached a limit of your account`,
              kept,
              <>
                {provider === 'chatgpt'
                  ? main('Manage usage', () => visit(CHATGPT_USAGE))
                  : main(BILLING[provider].label, () => visit(BILLING[provider].url))}
                {retry}
                {instead}
              </>,
            ]
          : item.code === 'PLAN_UNAVAILABLE'
            ? [
                warn,
                "Nuzky can't use your ChatGPT plan",
                kept,
                <>
                  {main('ChatGPT account', () => router.push('/ai-picker'))}
                  {instead}
                </>,
              ]
            : [danger, `${name} stopped with an error`, '', retry];
  return (
    <Card icon={icon} title={title}>
      {text ? (
        <Text selectable style={styles.detail}>
          {text}
        </Text>
      ) : (
        <Failure text={item.message} />
      )}
      {last && <View style={styles.buttons}>{buttons}</View>}
    </Card>
  );
}

/** The first line of what went wrong; the rest, for a report, behind Details. */
function Failure({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  const [first, ...rest] = text.trim().split('\n');
  return (
    <>
      <Text selectable numberOfLines={open ? undefined : 3} style={styles.detail}>
        {first}
      </Text>
      {rest.length > 0 && (
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ expanded: open }}
          onPress={() => setOpen(!open)}
          hitSlop={8}
          style={styles.more}>
          <Text style={styles.link}>Details</Text>
          {open ? <ChevronDown size={14} color={color.accent} /> : <ChevronRight size={14} color={color.accent} />}
        </Pressable>
      )}
      {open && (
        <Text selectable style={styles.code}>
          {rest.join('\n')}
        </Text>
      )}
    </>
  );
}

/** Under a chat that can only be read. */
export function GoneCard({ why }: { why: 'forgotten' | 'notSetUp' }) {
  const router = useRouter();
  return (
    <Card
      icon={<Info size={16} color={color.accent} />}
      title={why === 'forgotten' ? 'The AI no longer remembers this chat' : 'The AI of this chat is not set up'}>
      <View style={styles.buttons}>
        <CardButton prominent label="New chat" onPress={newChat} />
        {why === 'notSetUp' && <CardButton label="Set up AI" onPress={() => router.push('/ai-picker')} />}
      </View>
    </Card>
  );
}

export const Stopped = () => (
  <Card icon={<CircleStop size={16} color={color.muted} />} title="Stopped">
    <Text style={styles.muted}>Nothing changed.</Text>
  </Card>
);

const styles = StyleSheet.create({
  flex: { flex: 1 },
  dim: { opacity: 0.4 },
  pressed: { filter: [{ brightness: 0.9 }] },
  semibold: { fontFamily: font.semibold },
  tabular: { fontVariant: ['tabular-nums'] },
  mono: { fontFamily: font.mono },
  quiet: { color: color.muted },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
  muted: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  more: { flexDirection: 'row', alignItems: 'center', gap: 2 },
  code: { color: color.muted, fontFamily: font.mono, fontSize: 11, lineHeight: 16 },
  card: { backgroundColor: '#ffffff0a', borderRadius: 16, padding: 14, gap: 10 },
  cardHead: { flexDirection: 'row', alignItems: 'center', gap: 10, minHeight: 20 },
  cardTitle: { flexShrink: 1, flexGrow: 1, color: color.fg, fontFamily: font.semibold, fontSize: 14, lineHeight: 19 },
  buttons: { flexDirection: 'row', flexWrap: 'wrap', alignItems: 'center', gap: 8 },
  button: {
    height: 34,
    borderRadius: 17,
    paddingHorizontal: 14,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: color.raised,
  },
  prominent: { backgroundColor: color.accentStrong },
  buttonLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  steps: { backgroundColor: '#ffffff0a', borderRadius: 16, paddingHorizontal: 14, paddingVertical: 4 },
  folded: { minHeight: 32, flexDirection: 'row', alignItems: 'center', gap: 4, alignSelf: 'flex-start', paddingRight: 12 },
  step: { height: 36, flexDirection: 'row', alignItems: 'center', gap: 10 },
  stepLine: { borderBottomWidth: 1, borderBottomColor: '#ffffff12' },
  stepText: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  stepMeta: { maxWidth: '45%', color: color.muted, fontFamily: font.regular, fontSize: 12 },
  mark: { width: 20, height: 20, borderRadius: 10, alignItems: 'center', justifyContent: 'center' },
  markDone: { backgroundColor: '#30d15826' },
  markFailed: { backgroundColor: '#ff453a26' },
  markStopped: { borderWidth: 1.5, borderColor: '#ffffff33' },
  options: { gap: 8 },
  option: {
    minHeight: 44,
    borderRadius: 14,
    paddingVertical: 10,
    paddingHorizontal: 14,
    gap: 10,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: '#ffffff0f',
  },
  chosen: { backgroundColor: '#2997ff26' },
  optionLabel: { color: color.fg, fontFamily: font.medium, fontSize: 14 },
  changes: { marginVertical: -4 },
  change: { minHeight: 28, flexDirection: 'row', alignItems: 'center', gap: 8, paddingVertical: 4 },
  changeGoes: { minHeight: 44 },
  changeText: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  at: { color: color.muted, fontFamily: font.mono, fontSize: 12 },
  file: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  fileIcon: {
    width: 36,
    height: 36,
    borderRadius: 10,
    overflow: 'hidden',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
});
