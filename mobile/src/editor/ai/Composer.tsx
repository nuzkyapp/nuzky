import { router } from 'expo-router';
import {
  ArrowUp,
  Camera,
  CircleAlert,
  Crosshair,
  Film,
  GraduationCap,
  Image as ImageIcon,
  Lock,
  Plus,
  Users,
  X,
  type LucideIcon,
} from 'lucide-react-native';
import { useEffect, useRef, useState, type ComponentRef, type ReactNode } from 'react';
import {
  ActivityIndicator,
  Alert,
  Animated,
  Easing,
  Image,
  Keyboard,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';

import { jobTitle } from '../../../../src/lib/agentSteps';
import { MODE_NAMES } from '../../../../src/lib/agentTeam';
import { showActionSheet } from '../../ActionSheet';
import { CUT_LIKE, MAKE_COVER, attach, chosenClips, detach, providerName, send, steer, stop, teamBlocked, useAi, type AiAbout } from '../../ai';
import { message, useEngine } from '../../engine';
import { say } from '../../Messages';
import { useReducedMotion } from '../../phone';
import { useSettings } from '../../settings';
import { stopUsing } from '../../template';
import { FIXED_TEXT, color, font, gallery, timecode } from '../../theme';
import type { ProjectTemplate } from '../../../../src/lib/types';
import type { Job } from '../../types';
import { useEditor, useLock } from '../state';
import { useAsking } from './Questions';
import { atWork, teamAtWork } from './Team';

const tell = (e: unknown) => useEngine.setState({ error: message(e) });

/** Something that goes with the message, with × to leave it out. */
function Chip({
  Icon,
  picture,
  label,
  name,
  removeLabel = `Don't send ${name}`,
  reason,
  on,
  onPress,
  onRemove,
}: {
  Icon: LucideIcon;
  picture?: string | null;
  label: string;
  /** What × leaves out, for a screen reader. */
  name: string;
  removeLabel?: string;
  /** Why × cannot act now. */
  reason?: string | null;
  on?: boolean;
  /** Says more about it. */
  onPress?: () => void;
  onRemove: () => void;
}) {
  return (
    <View style={[styles.chip, on && styles.chipOn]}>
      <Pressable
        accessibilityRole={onPress ? 'button' : undefined}
        disabled={!onPress}
        hitSlop={{ top: 6, bottom: 6, left: 6 }}
        onPress={onPress}
        style={styles.chipBody}>
        {picture ? <Image source={{ uri: picture }} style={styles.picture} /> : <Icon size={14} color={on ? color.accent : color.muted} />}
        <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.chipLabel, on && styles.chipLabelOn]}>
          {label}
        </Text>
      </Pressable>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={removeLabel}
        accessibilityHint={reason ?? undefined}
        accessibilityState={{ disabled: !!reason }}
        hitSlop={{ top: 6, bottom: 6, left: 6, right: 8 }}
        onPress={() => (reason ? useEngine.setState({ error: reason }) : onRemove())}
        style={[styles.remove, !!reason && styles.dim]}>
        <X size={13} color={color.muted} />
      </Pressable>
    </View>
  );
}

/** How many agents the next message goes to; pressed, it opens their sheet. */
function Agents() {
  const count = useAi((s) => s.agentCount);
  const mode = useAi((s) => s.teamMode);
  const cover = useAi((s) => s.cover);
  const model = useSettings((s) => s.aiModel);
  const reason = teamBlocked(model) ?? (cover ? "A cover is one agent's work." : null);
  const several = !reason && count > 1;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={several ? `${count} agents, ${MODE_NAMES[mode]}` : '1 agent'}
      accessibilityHint={reason ?? 'Chooses how many agents work on this message'}
      accessibilityState={{ disabled: !!reason }}
      hitSlop={6}
      onPress={() => (reason ? say(reason) : router.push('/ai-agents'))}
      style={[styles.chip, styles.agents, several && styles.chipOn, !!reason && styles.dim]}>
      <Users size={14} color={several ? color.accent : color.fg} />
      <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.chipLabel, several && styles.chipLabelOn]}>
        {several ? `${count} · ${MODE_NAMES[mode]}` : '1 agent'}
      </Text>
    </Pressable>
  );
}

/** What goes with the next message: how many agents it goes to, what is attached, the clips selected or picked, the playhead and its frame. */
function Goes({ about, working }: { about: AiAbout; working: boolean }) {
  const { attachments, attaching, cover, dropSelection, dropPlayhead, frame } = useAi();
  const selection = useEditor((s) => s.selection);
  const picked = useEditor((s) => s.picked);
  const project = useEngine((s) => s.snapshot?.project ?? null);
  const lock = useLock();
  // Whole seconds, so playing does not redraw it every frame.
  const playhead = useEngine((s) => timecode(s.transport.tUs, false));
  const clips = about === 'project' && !dropSelection ? chosenClips(project, { selection, picked }) : [];
  if (about === 'style' && attachments.length === 0 && attaching === 0) return null;
  const from = Math.min(...clips.map((c) => c.startUs));
  const to = Math.max(...clips.map((c) => c.startUs + c.durationUs));
  return (
    <ScrollView
      horizontal
      keyboardShouldPersistTaps="handled"
      showsHorizontalScrollIndicator={false}
      style={styles.chipsRow}
      contentContainerStyle={styles.chips}>
      {about === 'project' && !working && <Agents />}
      {attachments.map((a) => (
        <Chip
          key={a.path}
          Icon={a.kind === 'video' ? Film : ImageIcon}
          picture={a.preview}
          label={a.name}
          name={a.name}
          onRemove={() => detach(a.path)}
        />
      ))}
      {attaching > 0 && (
        <View accessibilityLiveRegion="polite" style={[styles.chip, styles.adding]}>
          <ActivityIndicator size="small" color={color.muted} />
          <Text style={styles.chipLabel}>Adding…</Text>
        </View>
      )}
      {about === 'project' && (
        <>
          {project?.template && (
            <Chip
              Icon={GraduationCap}
              label={`Like ${project.template.name}`}
              name="the video to cut like"
              removeLabel={`Stop cutting like ${project.template.name}`}
              reason={lock}
              onPress={() => tellTemplate(project.template!)}
              onRemove={stopUsing}
            />
          )}
          {cover && (
            <Chip Icon={ImageIcon} label={MAKE_COVER} name="the request for a cover" onRemove={() => useAi.setState({ cover: false })} />
          )}
          {clips.length > 0 && (
            <Chip
              Icon={Film}
              label={`${clips.length === 1 ? '1 clip' : `${clips.length} clips`} · ${timecode(from, false)}–${timecode(to, false)}`}
              name="the selected clips"
              onRemove={() => useAi.setState({ dropSelection: true })}
            />
          )}
          {frame ? (
            <Chip on Icon={Camera} label={`Frame ${playhead}`} name="the frame" onRemove={() => useAi.setState({ frame: false })} />
          ) : (
            <>
              {!dropPlayhead && (
                <Chip
                  Icon={Crosshair}
                  label={`Playhead ${playhead}`}
                  name="the playhead"
                  onRemove={() => useAi.setState({ dropPlayhead: true })}
                />
              )}
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Show the AI the frame at the playhead"
                hitSlop={6}
                onPress={() => useAi.setState({ frame: true, dropPlayhead: false })}
                style={[styles.chip, styles.camera]}>
                <Camera size={16} color={color.fg} />
              </Pressable>
            </>
          )}
        </>
      )}
    </ScrollView>
  );
}

/** What the AI follows while it cuts the project like a video. */
const tellTemplate = ({ name, summaries }: ProjectTemplate) => Alert.alert(`The AI cuts this project like ${name}`, summaries.join('\n'));

/** Attaches to the message, or for a project picks a video to cut it like, which the starters offer only in a new chat. */
function pickAttachments(about: AiAbout) {
  const like = about === 'project' ? [`${CUT_LIKE}…`] : [];
  const options = [gallery, 'Files', ...like, 'Cancel'];
  showActionSheet(
    { options, cancelButtonIndex: options.length - 1, title: 'Show the AI a picture or a video', userInterfaceStyle: 'dark' },
    (i) => {
      if (i < 2) attach(i === 0 ? 'photos' : 'files');
      else if (i < options.length - 1) router.push('/cut-like');
    },
  );
}

/** The focus asked for last, so a sheet that opens takes the keyboard only when something asked it to. */
let focused = 0;

/** The message field with what goes with the message over it. While the AI works it stays, and what is sent then reaches
 * the AI after its current step. */
export function Composer({ about, narrow }: { about: AiAbout; narrow: boolean }) {
  const draft = useAi((s) => s.draft);
  const attached = useAi((s) => s.attachments.length > 0 || s.attaching > 0);
  const cover = useAi((s) => s.cover);
  const working = useAi((s) => !!s.turn);
  const started = useAi((s) => s.items.length > 0);
  const focus = useAi((s) => s.focus);
  const name = useSettings((s) => providerName(s.aiModel));
  const agents = useAi((s) => teamAtWork(s)?.members.length ?? 0);
  const left = useAi((s) => atWork(s).length);
  const [typing, setTyping] = useState(false);
  const field = useRef<ComponentRef<typeof TextInput>>(null);
  useEffect(() => {
    if (focus === focused) return;
    focused = focus;
    const timer = setTimeout(() => field.current?.focus(), 60);
    return () => clearTimeout(timer);
  }, [focus]);
  const something = !!draft.trim() || attached || (cover && !working);
  const submit = () => {
    if (!something) return;
    Keyboard.dismiss();
    (working ? steer(about) : send(undefined, about)).catch(tell);
  };
  const placeholder = working
    ? agents
      ? left === agents
        ? `Tell all ${agents} agents more…`
        : `Tell the ${left === 1 ? 'agent' : `${left} agents`} still working…`
      : `Tell ${name} more…`
    : cover
      ? 'Add a wish, such as the hook'
      : about === 'style'
        ? 'What should change in how you edit?'
        : started
          ? 'Ask for changes…'
          : 'Tell AI what to change…';
  return (
    <>
      {(!working || typing || something) && <Goes about={about} working={working} />}
      <View style={styles.composer}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Attach pictures or videos"
          onPress={() => pickAttachments(about)}
          style={styles.plus}>
          <Plus size={20} color={color.fg} />
        </Pressable>
        <TextInput
          ref={field}
          value={draft}
          onChangeText={(draft) => useAi.setState({ draft })}
          onFocus={() => setTyping(true)}
          onBlur={() => setTyping(false)}
          multiline
          accessibilityLabel={`Message to ${name}`}
          placeholder={placeholder}
          placeholderTextColor={color.muted}
          keyboardAppearance="dark"
          selectionColor={color.accent}
          style={[styles.input, narrow && styles.narrow]}
        />
        {(!working || something) && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={working ? 'Send now' : 'Send'}
            accessibilityState={{ disabled: !something }}
            onPress={submit}
            style={[styles.send, !something && styles.dim]}>
            <ArrowUp size={18} color="#fff" />
          </Pressable>
        )}
      </View>
    </>
  );
}

/** What the AI does while it answers, or what it left running after that, with how far it is and Stop. */
export function Doing() {
  const turn = useAi((s) => s.turn);
  const started = useAi((s) => s.startedAt);
  const stopping = useAi((s) => !!s.stopping && s.stopping === s.turn);
  const failed = useAi((s) => s.failedJob);
  const asking = useAsking();
  const agents = useAi((s) => atWork(s).length);
  const waiting = useAi((s) => atWork(s).filter((m) => m.state === 'waiting').length);
  const editing = useEngine((s) => !!s.snapshot?.openRunLabel);
  const job = useEngine((s) =>
    Object.values(s.jobs)
      .filter((j) => j.id.startsWith('agent:') && !j.done)
      .at(-1),
  );
  if (!turn && !job)
    return failed ? (
      <View accessibilityLiveRegion="polite" style={styles.failed}>
        <CircleAlert size={14} color={color.danger} />
        <Text numberOfLines={2} style={styles.failedText}>
          {jobTitle(failed.kind)} failed. {message(failed.error)}
        </Text>
      </View>
    ) : null;
  const progress = job?.progress || null;
  const label = stopping
    ? 'Stopping…'
    : asking
      ? 'Waiting for your answer'
      : agents
        ? waiting > 0 && waiting < agents
          ? `${agents - waiting} working, ${waiting} waiting`
          : agents === 1
            ? '1 agent works'
            : `${agents} agents work`
        : job
        ? [jobTitle(job.kind), progress && `${Math.round(progress * 100)} %`].filter(Boolean).join(' · ')
        : editing
          ? 'Editing'
          : 'Working';
  return (
    <Bar label={label} progress={agents ? null : progress} lock={editing} still={asking} all={agents > 0}>
      {turn && started && !asking && !stopping && <Elapsed start={started} />}
    </Bar>
  );
}

function Bar({
  label,
  progress,
  lock,
  still,
  all,
  children,
}: {
  label: string;
  progress: Job['progress'] | null;
  lock: boolean;
  still: boolean;
  /** Stop ends several agents. */
  all: boolean;
  children: ReactNode;
}) {
  return (
    <View style={styles.doing}>
      <View style={styles.status}>
        <View style={styles.statusLine}>
          {lock && <Lock size={13} color={color.muted} />}
          <Text numberOfLines={1} accessibilityLiveRegion="polite" style={styles.statusLabel}>
            {label}
          </Text>
          {children}
        </View>
        {!still && (
          <View style={styles.track}>
            {progress ? <View style={[styles.bar, { width: `${Math.min(1, progress) * 100}%` }]} /> : <Sweep />}
          </View>
        )}
      </View>
      <StopButton height={40} label={all ? 'Stop all' : 'Stop'} />
    </View>
  );
}

/** How long the AI has worked on the message. */
function Elapsed({ start }: { start: number }) {
  const [, tick] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(timer);
  }, []);
  const s = Math.max(0, Math.floor((Date.now() - start) / 1000));
  return (
    <Text accessibilityElementsHidden importantForAccessibility="no" style={styles.elapsed}>
      {Math.floor(s / 60)}:{String(s % 60).padStart(2, '0')}
    </Text>
  );
}

export function StopButton({ height, label = 'Stop' }: { height: number; label?: string }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label === 'Stop' ? 'Stop AI' : 'Stop all agents'}
      hitSlop={(44 - height) / 2}
      onPress={() => stop().catch(tell)}
      style={({ pressed }) => [styles.stopButton, { height, borderRadius: height / 2 }, pressed && styles.pressed]}>
      <View style={styles.stopSquare} />
      <Text style={styles.stopLabel}>{label}</Text>
    </Pressable>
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

const styles = StyleSheet.create({
  dim: { opacity: 0.35 },
  pressed: { filter: [{ brightness: 0.9 }] },
  chipsRow: { flexGrow: 0, marginHorizontal: -16 },
  chips: { gap: 8, paddingHorizontal: 16, paddingBottom: 8 },
  chip: {
    height: 32,
    borderRadius: 16,
    paddingLeft: 10,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: '#ffffff0f',
  },
  chipBody: { height: 32, flexDirection: 'row', alignItems: 'center', gap: 6 },
  chipOn: { backgroundColor: '#2997ff26' },
  chipLabel: { maxWidth: 190, color: color.fg, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
  chipLabelOn: { color: color.accent },
  picture: { width: 20, height: 20, borderRadius: 5 },
  remove: { width: 28, height: 32, alignItems: 'center', justifyContent: 'center' },
  adding: { paddingRight: 12 },
  agents: { paddingRight: 12 },
  camera: { width: 40, paddingLeft: 0, justifyContent: 'center' },
  composer: {
    minHeight: 52,
    flexDirection: 'row',
    alignItems: 'flex-end',
    borderRadius: 26,
    backgroundColor: '#ffffff0f',
    paddingVertical: 4,
    paddingRight: 6,
    paddingLeft: 4,
  },
  plus: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  input: {
    flex: 1,
    maxHeight: 96,
    minHeight: 44,
    paddingTop: 12,
    paddingBottom: 12,
    paddingRight: 8,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 15,
  },
  narrow: { fontSize: 13 },
  send: {
    width: 40,
    height: 40,
    marginVertical: 2,
    borderRadius: 20,
    backgroundColor: color.accentStrong,
    alignItems: 'center',
    justifyContent: 'center',
  },
  doing: {
    height: 48,
    marginBottom: 8,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 10,
    borderRadius: 24,
    backgroundColor: '#ffffff0f',
    paddingLeft: 16,
    paddingRight: 4,
  },
  status: { flex: 1, gap: 5 },
  statusLine: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  statusLabel: { flex: 1, color: color.muted, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
  elapsed: { color: color.muted, fontFamily: font.mono, fontSize: 12 },
  track: { height: 4, borderRadius: 2, backgroundColor: '#ffffff1f', overflow: 'hidden' },
  bar: { height: 4, borderRadius: 2, backgroundColor: color.accent },
  failed: { flexDirection: 'row', alignItems: 'center', gap: 8, paddingHorizontal: 4, paddingBottom: 8 },
  failedText: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  stopButton: { paddingHorizontal: 14, gap: 6, flexDirection: 'row', alignItems: 'center', backgroundColor: '#ffffff' },
  stopSquare: { width: 10, height: 10, borderRadius: 2, backgroundColor: '#000' },
  stopLabel: { color: '#000', fontFamily: font.semibold, fontSize: 14 },
});
