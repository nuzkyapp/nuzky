import { useFocusEffect, useRouter } from 'expo-router';
import {
  ArrowDown,
  ArrowLeft,
  Check,
  ChevronDown,
  Copy,
  Lock,
  MessagesSquare,
  Sparkles,
  SquarePen,
  WifiOff,
  type LucideIcon,
} from 'lucide-react-native';
import { Fragment, memo, useCallback, useEffect, useLayoutEffect, useRef, useState, type ComponentRef, type ReactNode } from 'react';
import {
  Animated,
  Image,
  PanResponder,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { create } from 'zustand';

import { replies, type Attachment } from '../../../../src/lib/agentSteps';
import { copyText } from '../../../modules/nuzky-engine';
import {
  CUT_LIKE,
  MAKE_COVER,
  aiReady,
  askForCover,
  followProject,
  loadModels,
  loadStatus,
  longChat,
  newChat,
  providerName,
  providerOf,
  reopenLast,
  useAi,
  type AiAbout,
  type ChatItem,
} from '../../ai';
import { AI_TINTS, AiMark } from '../../components/AiMarks';
import { ReportAnswer } from '../../components/ReportAnswer';
import { message, useEngine } from '../../engine';
import { Glass } from '../../Glass';
import { useRoom } from '../../layout';
import { say } from '../../Messages';
import { useKeyboardHeight, useReducedMotion } from '../../phone';
import { useOnline, useSettings } from '../../settings';
import { FIXED_TEXT, color, font, liquidGlass } from '../../theme';
import { WholeRow } from '../../WholeRow';
import { Button } from '../../ui';
import { Answer } from '../ai/Answer';
import { ErrorCard, FileCard, GoneCard, Options, RunCard, Steps, Stopped } from '../ai/Cards';
import { Chats, dayAndTime } from '../ai/Chats';
import { Composer, Doing, StopButton } from '../ai/Composer';
import { ModelCards, useAsking } from '../ai/Questions';
import { LooksCard, MemberView, SharedPart, TeamDone, TeamTabs, teamAtWork } from '../ai/Team';
import { PanelGlass } from '../parts';
import { openPanel, usePanelSlot } from '../state';

const STARTERS = ['Cut retakes and long pauses', 'Add captions', 'Make it 30 s', 'Make a reel and export it', CUT_LIKE, MAKE_COVER];
const STYLE_STARTERS = ['What do you cut in my videos, and why?', 'Never cut my sign-off at the end', 'Leave my pauses a bit longer'];

/** How tall the editor's AI sheet is while it has no conversation, as it measured itself. */
const useEmptyHeight = create<{ height: number }>(() => ({ height: 0 }));

const quiet = (s: { items: ChatItem[]; turn: unknown }) => s.items.length === 0 && !s.turn;

/** The AI sheet's height; the editor keeps the video above it. Without a conversation the sheet is only as tall as
 * what it shows. */
export function useAiPanelHeight() {
  const { height } = useRoom();
  const insets = useSafeAreaInsets();
  const empty = useAi(quiet);
  const fitted = useEmptyHeight((s) => s.height);
  const full = Math.round(height * 0.44) + (liquidGlass ? 0 : insets.bottom);
  return empty && fitted > 0 ? Math.min(full, fitted) : full;
}

/** The room around the floating sheet. */
const EDGE = liquidGlass ? 16 : 0;
/** The editor's bar with Back and Export, which the sheet leaves in view. */
const TOP_BAR = 54;
/** What stays of the video over the sheet and the keyboard, with the bar over it, also where the sheet then covers some. */
const TYPING_ROOM = 160;

const mostOver = (keyboard: number, window: number, top: number) =>
  keyboard ? window - keyboard - top - 24 : window - top - TOP_BAR - EDGE;

/** How much of the window the editor keeps over the AI sheet. With the keyboard up the row with Play is away, so
 * the video has all of the little room there is. */
export function useRoomOverAi() {
  const { height } = useRoom();
  const insets = useSafeAreaInsets();
  const keyboard = useKeyboardHeight();
  const sheet = useAiPanelHeight();
  if (!keyboard) return height - sheet - EDGE;
  const room = height - keyboard - Math.min(sheet, mostOver(keyboard, height, insets.top)) - EDGE;
  return Math.max(room, insets.top + TYPING_ROOM);
}

export function AiTool() {
  return <AiPanel />;
}

/** The AI sheet: about the open project in the editor, or about the style over Your style, which `onClose` leaves. With
 * `header` it is the AI column beside the editor with the phone held sideways, and in a slot it fills that. */
export function AiPanel({ about = 'project', onClose, header }: { about?: AiAbout; onClose?: () => void; header?: ReactNode }) {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const window = useRoom();
  const keyboard = useKeyboardHeight();
  const fullHeight = useAiPanelHeight();
  const online = useOnline().online;
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch ?? null);
  const status = useAi((s) => s.status);
  const keys = useAi((s) => s.keys);
  const empty = useAi(quiet);
  const working = useAi((s) => !!s.turn);
  const models = useAi((s) => s.models);
  const modelsError = useAi((s) => s.modelsError);
  const readOnly = useAi((s) => !!s.gone || longChat(s.items));
  const asking = useAsking();
  const team = useAi(teamAtWork);
  const slot = usePanelSlot();
  const beside = !!header || !!slot;
  const [listing, setListing] = useState(false);
  const close = () => (onClose ? onClose() : openPanel(null));
  const fit = !beside && about === 'project' && empty && !listing && !asking;
  const most = mostOver(keyboard, window.height, insets.top);
  const room = fit ? 0 : Math.max(0, most - fullHeight);
  /** How much taller than it opens a finger made the sheet. */
  const [lift, setLift] = useState(0);
  const height = Math.min(fullHeight + lift, most);
  const pull = useRef(new Animated.Value(0)).current;
  const now = useRef({ close, room, lift, from: 0 });
  Object.assign(now.current, { close, room, lift });
  const drag = useRef(
    PanResponder.create({
      onMoveShouldSetPanResponder: (_, g) => Math.abs(g.dy) > 6 && Math.abs(g.dy) > Math.abs(g.dx),
      onPanResponderGrant: () => {
        now.current.from = Math.min(now.current.lift, now.current.room);
      },
      onPanResponderMove: (_, g) => {
        const up = now.current.from - g.dy;
        setLift(Math.max(0, Math.min(up, now.current.room)));
        pull.setValue(Math.max(0, -up));
      },
      onPanResponderRelease: (_, g) => {
        const { from } = now.current;
        if (g.dy - from > CLOSE_PT || (from === 0 && g.vy > 0.8)) {
          pull.setValue(0);
          now.current.close();
        } else Animated.spring(pull, { toValue: 0, useNativeDriver: true }).start();
      },
      onPanResponderTerminate: () => Animated.spring(pull, { toValue: 0, useNativeDriver: true }).start(),
    }),
  ).current;
  const ready = aiReady({ status, keys });
  const hasModels = models !== null;

  useEffect(() => {
    followProject(epoch);
    // A project's own chat does not go on about every project, and none opens there.
    if (about === 'project') reopenLast();
    else if (useAi.getState().pastCount !== null) newChat();
  }, [about, epoch]);
  useEffect(() => {
    loadStatus().catch(() => {});
  }, []);
  useEffect(() => {
    if (ready && online && !hasModels) loadModels();
  }, [ready, online, hasModels]);
  // An answer that starts elsewhere brings the conversation back.
  useEffect(() => {
    if (working) setListing(false);
  }, [working]);
  useFocusEffect(
    useCallback(() => {
      if (about !== 'project') return;
      useAi.setState((s) => ({ shown: s.shown + 1 }));
      return () => useAi.setState((s) => ({ shown: s.shown - 1 }));
    }, [about]),
  );

  const fadeFrom = header || !liquidGlass ? color.panel : SHEET_FILL;

  const body = (
    <View
      style={beside ? styles.flex : { height: fit ? undefined : height, width: liquidGlass ? window.width - 16 : window.width }}
      onLayout={fit ? (e) => useEmptyHeight.setState({ height: Math.round(e.nativeEvent.layout.height) }) : undefined}>
      {header}
      {!beside && (
        <View {...drag.panHandlers}>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Close AI"
            accessibilityActions={[{ name: 'activate' }, ...(room > 0 ? [{ name: 'height', label: lift > 0 ? 'Smaller' : 'Taller' }] : [])]}
            onAccessibilityAction={(e) => (e.nativeEvent.actionName === 'height' ? setLift(lift > 0 ? 0 : room) : close())}
            onPress={close}
            style={styles.grabberRow}>
            <View style={styles.grabber} />
          </Pressable>
          <Head about={about} listing={listing} onList={setListing} />
        </View>
      )}
      {beside && (
        <View style={!!slot && styles.slotHead}>
          <Head about={about} listing={listing} onList={setListing} narrow />
        </View>
      )}
      {listing ? (
        <Chats onBack={() => setListing(false)} />
      ) : (
        <>
          {!online && (
            <View style={styles.offline}>
              <WifiOff size={18} color={color.muted} />
              <Text style={styles.offlineText}>AI chat needs the internet. Connect to send a message. Editing still works.</Text>
            </View>
          )}
          {team && about === 'project' && <TeamTabs team={team} narrow={beside} />}
          <Thread about={about} fit={fit} narrow={beside} fadeFrom={fadeFrom}>
            {!ready && status && (
              <View style={styles.signIn}>
                <Text style={styles.text}>
                  {status.state === 'signedIn' && !status.plan
                    ? "ChatGPT hasn't allowed Nuzky to use your plan yet. Sign in again and allow it, or edit with your own API key."
                    : status.state === 'signedOut' && status.notice === 'ended'
                      ? 'Your ChatGPT sign-in ended. Sign in again, or edit with your own API key.'
                      : about === 'style'
                        ? 'Talk your style through with AI. It changes how it edits every video.'
                        : 'Tell AI what to change in your own words.'}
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
          </Thread>
          {ready && empty && <Starters about={about} wrap={beside} />}
          <View
            style={[
              styles.composer,
              beside && styles.narrow,
              { paddingBottom: slot ? 14 : header ? keyboard + 14 : keyboard ? 10 : liquidGlass ? 16 : insets.bottom + 8 },
            ]}>
            <Doing />
            {ready && !readOnly && (
              <View pointerEvents={online ? 'auto' : 'none'} style={!online && styles.dim}>
                <Composer about={about} narrow={beside} />
              </View>
            )}
          </View>
        </>
      )}
    </View>
  );

  if (header) return body;
  if (slot) return <PanelGlass tint={SHEET_TINT}>{body}</PanelGlass>;
  const moved = { transform: [{ translateY: pull }] };
  if (!liquidGlass)
    return (
      <Animated.View style={[styles.solid, moved, { bottom: keyboard, height: fit ? undefined : height }]}>
        <View style={[styles.solidEdge, styles.solidFace]} />
        {body}
        <View pointerEvents="none" style={[styles.solidEdge, styles.solidRim]} />
      </Animated.View>
    );
  return (
    <Animated.View style={[styles.floating, moved, { bottom: keyboard, height: fit ? undefined : height + EDGE }]}>
      <Glass radius={40} tint={SHEET_TINT} shadow={SHEET_SHADOW} fill style={styles.full}>
        {body}
      </Glass>
    </Animated.View>
  );
}

/** Who edits, then the project's past chats and a new one; over the list of chats, the way back. */
function Head({ about, listing, onList, narrow }: { about: AiAbout; listing: boolean; onList: (on: boolean) => void; narrow?: boolean }) {
  const router = useRouter();
  const { online } = useOnline();
  const ready = useAi(aiReady);
  const working = useAi((s) => !!s.turn);
  const started = useAi((s) => s.items.length > 0);
  const kept = useAi((s) => s.chats?.length ?? 0);
  const left = useEngine((s) => Object.values(s.jobs).some((j) => j.id.startsWith('agent:') && !j.done));
  const model = useSettings((s) => s.aiModel);
  const busy = working ? 'Wait for the answer, or stop it.' : null;
  if (listing)
    return (
      <View style={[styles.head, styles.headBack]}>
        <HeadButton Icon={ArrowLeft} label="Back to the chat" onPress={() => onList(false)} />
        <Text accessibilityRole="header" style={[styles.title, styles.flex]}>
          Past chats
        </Text>
      </View>
    );
  if (!ready && !kept && !started)
    return (
      <View style={[styles.head, narrow && styles.headNarrow]}>
        <Text accessibilityRole="header" style={styles.title}>
          AI
        </Text>
      </View>
    );
  return (
    <View style={[styles.head, narrow && styles.headNarrow]}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`${providerName(model)}. Choose who edits`}
        hitSlop={{ top: 6, bottom: 6, left: 8, right: 8 }}
        onPress={() => router.push('/ai-picker')}
        style={[styles.picker, !online && styles.dim]}>
        <View style={[styles.agentMark, { backgroundColor: AI_TINTS[providerOf(model)] }]}>
          <AiMark provider={providerOf(model)} size={14} />
        </View>
        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.title}>
          {providerName(model)}
        </Text>
        <ChevronDown size={16} color={color.muted} />
      </Pressable>
      <View style={styles.flex} />
      {about === 'project' && (
        <HeadButton
          Icon={MessagesSquare}
          label="Past chats"
          reason={busy ?? (kept ? null : 'This project has no past chats yet.')}
          onPress={() => onList(true)}
        />
      )}
      <HeadButton
        Icon={SquarePen}
        label={left ? 'New chat, stops what the AI is still doing' : 'New chat'}
        reason={busy ?? (started ? null : 'This chat is new already.')}
        onPress={newChat}
      />
    </View>
  );
}

function HeadButton({ Icon, label, reason, onPress }: { Icon: LucideIcon; label: string; reason?: string | null; onPress: () => void }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityHint={reason ?? undefined}
      accessibilityState={{ disabled: !!reason }}
      hitSlop={{ top: 4, bottom: 4 }}
      onPress={() => (reason ? say(reason) : onPress())}
      style={[styles.headButton, !!reason && styles.dim]}>
      <Icon size={20} color={color.fg} />
    </Pressable>
  );
}

/** Requests to start with; one goes into the field, to send or change, but the one that needs a video first. */
function Starters({ about, wrap }: { about: AiAbout; wrap: boolean }) {
  const router = useRouter();
  const start = (text: string) => {
    if (text === MAKE_COVER) askForCover();
    else if (text === CUT_LIKE) router.push('/cut-like');
    else useAi.setState((s) => ({ draft: text, focus: s.focus + 1 }));
  };
  const chips = (about === 'style' ? STYLE_STARTERS : STARTERS).map((text) => (
    <Pressable key={text} accessibilityRole="button" hitSlop={4} onPress={() => start(text)} style={styles.chip}>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.chipLabel}>
        {text}
      </Text>
    </Pressable>
  ));
  if (!wrap)
    return (
      <WholeRow inset={16} style={styles.starters}>
        {chips}
      </WholeRow>
    );
  return (
    <ScrollView keyboardShouldPersistTaps="handled" style={styles.startersWrap} contentContainerStyle={styles.chipsWrap}>
      {chips}
    </ScrollView>
  );
}

/** How near its end the thread counts as being read there. */
const AT_END_PT = 24;

/** The conversation. It follows what comes in while it is at its end; scrolled up to read, it stays, and a button leads
 * back down. */
function Thread({
  about,
  fit,
  narrow,
  fadeFrom,
  children,
}: {
  about: AiAbout;
  fit: boolean;
  narrow: boolean;
  fadeFrom: string;
  children: ReactNode;
}) {
  const items = useAi((s) => s.items);
  const working = useAi((s) => !!s.turn);
  const startedAt = useAi((s) => s.startedAt);
  const pastCount = useAi((s) => s.pastCount);
  const gone = useAi((s) => s.gone);
  const chat = useAi((s) => s.chat);
  const team = useAi(teamAtWork);
  const member = useAi((s) => s.member);
  const still = useReducedMotion();
  const scroll = useRef<ComponentRef<typeof ScrollView>>(null);
  const atEnd = useRef(true);
  /** The finger scrolls, or its swipe still does: only that leaves the end, not the thread's own scrolling to it. */
  const byHand = useRef(false);
  const [up, setUp] = useState(false);
  const toEnd = (animated: boolean) => scroll.current?.scrollToEnd({ animated: animated && !still });
  const pin = (on: boolean) => {
    atEnd.current = on;
    if (on) byHand.current = false;
    setUp(!on);
  };
  const scrolled = ({ nativeEvent: { contentOffset, contentSize, layoutMeasurement } }: NativeSyntheticEvent<NativeScrollEvent>) => {
    const on = contentSize.height - contentOffset.y - layoutMeasurement.height < AT_END_PT;
    if (on !== atEnd.current && (on || byHand.current)) pin(on);
  };
  const lastUser = items.findLastIndex((it) => it.kind === 'user');
  // Before the thread tells how tall it is with the message just sent, which it then scrolls to.
  useLayoutEffect(() => pin(true), [chat, lastUser, member]);
  const teamAt = team ? items.indexOf(team) : -1;
  const askedAt = items.slice(0, Math.max(0, teamAt)).findLastIndex((it) => it.kind === 'user');

  const answering = working
    ? Math.max(
        0,
        items.findLastIndex((it) => it.kind === 'user' && (it.at ?? 0) <= (startedAt ?? Infinity)),
      )
    : items.length;
  const said = replies(items.slice(0, answering));
  const sentAt = (from: number) => {
    const user = items.slice(from).find((it) => it.kind === 'user');
    return user?.kind === 'user' ? (user.at ?? null) : null;
  };
  // A reopened chat says when it was, and when this visit's part of it starts.
  const dates = new Map(pastCount === null ? [] : [0, pastCount].map((at) => [at, sentAt(at)]));
  return (
    <View style={fit ? undefined : styles.flex}>
      <ScrollView
        ref={scroll}
        style={fit ? styles.fitted : styles.flex}
        contentContainerStyle={[styles.thread, narrow && styles.narrow]}
        keyboardShouldPersistTaps="handled"
        scrollEventThrottle={32}
        onScrollBeginDrag={() => (byHand.current = true)}
        onScroll={scrolled}
        onLayout={() => atEnd.current && toEnd(false)}
        onContentSizeChange={() => atEnd.current && toEnd(true)}>
        {children}
        {items.map((item, i) => {
          // While agents work, the open one's work comes first: what the first one made for all is one row.
          if (team && i > askedAt && i < teamAt)
            return i > askedAt + 1 ? null : (
              <SharedPart key={i}>
                {items.slice(i, teamAt).map((it, j) => (
                  <Item key={j} item={it} about={about} past={false} last={false} collapsed />
                ))}
              </SharedPart>
            );
          // A version in the project says what the whole message changed.
          if (item.kind === 'run' && items.some((it) => it.kind === 'looks' && it.used?.runId === item.runId && !it.used.undone)) return null;
          const date = dates.get(i);
          return (
            <Fragment key={i}>
              {date && <Text style={styles.date}>{dayAndTime(date)}</Text>}
              {item === team ? (
                <MemberView team={team} />
              ) : (
                <Item
                  item={item}
                  about={about}
                  past={pastCount !== null && i < pastCount}
                  last={i === items.length - 1}
                  collapsed={i < lastUser || (!working && items.slice(i + 1).some((it) => it.kind === 'agent' || it.kind === 'team'))}
                />
              )}
              {said.has(i) && (
                <View style={styles.replyActions}>
                  <CopyReply text={said.get(i)!} />
                  <ReportAnswer text={said.get(i)!} />
                </View>
              )}
            </Fragment>
          );
        })}
        {about === 'project' && <ModelCards />}
        {gone && <GoneCard why={gone} />}
      </ScrollView>
      <View pointerEvents="none" style={[styles.fade, { backgroundImage: `linear-gradient(to bottom, ${fadeFrom}, ${fadeFrom}00)` }]} />
      {up && !fit && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Go to the latest message"
          hitSlop={6}
          onPress={() => {
            pin(true);
            toEnd(true);
          }}
          style={styles.latest}>
          <ArrowDown size={16} color={color.fg} />
        </Pressable>
      )}
    </View>
  );
}

type ItemProps = { item: ChatItem; about: AiAbout; past: boolean; last: boolean; collapsed: boolean };

/** Only the item the AI writes now is drawn again with each word. */
const Item = memo(function Item({ item, about, past, last, collapsed }: ItemProps) {
  switch (item.kind) {
    case 'user':
      return (
        <View style={styles.user}>
          {!!item.attachments?.length && <Attached attachments={item.attachments} />}
          {!!item.text && (
            <View style={styles.bubble}>
              <Text selectable style={styles.userText}>
                {item.text}
              </Text>
            </View>
          )}
          {item.context && <Text style={styles.context}>{item.context}</Text>}
        </View>
      );
    case 'agent':
      return <Answer text={item.text.trim()} />;
    case 'steps':
      return <Steps steps={item.steps} collapsed={collapsed} />;
    case 'options':
      return <Options item={item} about={about} past={past} />;
    case 'run':
      return <RunCard item={item} past={past} />;
    case 'file':
      return <FileCard file={item} />;
    case 'team':
      return <TeamDone team={item} />;
    case 'looks':
      return <LooksCard item={item} past={past} />;
    case 'stopped':
      return <Stopped />;
    case 'error':
      return <ErrorCard item={item} about={about} last={last} />;
  }
});

/** What went with a message, as small pictures. */
function Attached({ attachments }: { attachments: Attachment[] }) {
  return (
    <View style={styles.attached}>
      {attachments.map((a) => (
        <View
          key={a.path}
          accessible
          accessibilityRole="image"
          accessibilityLabel={`${a.kind === 'video' ? 'Video' : 'Picture'} ${a.name}`}
          style={styles.thumb}>
          {a.preview ? (
            <Image source={{ uri: a.preview }} resizeMode="cover" style={styles.thumbPicture} />
          ) : (
            <Text style={styles.context}>{a.name}</Text>
          )}
        </View>
      ))}
    </View>
  );
}

/** Copies all the AI wrote after a message, as the Markdown it wrote. */
function CopyReply({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);
  const copy = () =>
    copyText(text).then(
      () => setCopied(true),
      (e) => useEngine.setState({ error: message(e) }),
    );
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={copied ? 'Copied' : 'Copy the answer'}
      hitSlop={{ top: 8, bottom: 8, left: 8, right: 8 }}
      onPress={copy}
      style={styles.copy}>
      {copied ? <Check size={15} color={color.ok} /> : <Copy size={15} color={color.muted} />}
    </Pressable>
  );
}

/** Over the preview while AI edits and its sheet is closed, in place of the playback row: Stop is here too. */
export function RunPill({ label }: { label: string }) {
  const name = providerName(useSettings((s) => s.aiModel));
  return (
    <View style={styles.runRow}>
      <Glass radius={22}>
        <View style={styles.runPill} accessibilityLabel={`${name} is editing: ${label}`}>
          <Lock size={14} color="#64b5ff" />
          <Text style={styles.runLabel}>{name} is editing</Text>
          <StopButton height={36} />
        </View>
      </Glass>
    </View>
  );
}

const CLOSE_PT = 80;
const FADE = 12;
const SHEET_TINT = '#1c1c20e6';
const SHEET_FILL = '#1b1b20';
const SHEET_SHADOW = '0px -6px 30px #00000099';

const styles = StyleSheet.create({
  replyActions: { flexDirection: 'row', alignItems: 'center', gap: 6, marginTop: -4, marginLeft: -6 },
  floating: { position: 'absolute', left: 0, right: 0, padding: 8, backgroundColor: color.bg },
  full: { width: '100%' },
  solid: { position: 'absolute', left: 0, right: 0, paddingTop: 1, backgroundColor: color.bg },
  solidEdge: { ...StyleSheet.absoluteFill, borderTopLeftRadius: 34, borderTopRightRadius: 34 },
  solidFace: { backgroundColor: color.panel },
  /** Apart from the face, which Android would draw short of the sheet's sides under a border of its own. */
  solidRim: { borderTopWidth: 1, borderColor: color.rim },
  flex: { flex: 1 },
  fitted: { flexGrow: 0 },
  dim: { opacity: 0.35 },
  grabberRow: { alignItems: 'center', paddingTop: 8, paddingBottom: 6 },
  grabber: { width: 36, height: 5, borderRadius: 3, backgroundColor: '#ffffff40' },
  head: { flexDirection: 'row', alignItems: 'center', minHeight: 36, paddingLeft: 20, paddingRight: 12 },
  slotHead: { paddingTop: 8 },
  headNarrow: { paddingLeft: 14, paddingRight: 6 },
  headBack: { paddingLeft: 6 },
  headButton: { width: 44, height: 36, alignItems: 'center', justifyContent: 'center' },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  picker: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  agentMark: { width: 24, height: 24, borderRadius: 7, alignItems: 'center', justifyContent: 'center', marginRight: 4 },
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
  narrow: { paddingHorizontal: 14 },
  fade: { position: 'absolute', top: 0, left: 0, right: 0, height: FADE },
  latest: {
    position: 'absolute',
    bottom: 8,
    alignSelf: 'center',
    width: 32,
    height: 32,
    borderRadius: 16,
    borderWidth: 1,
    borderColor: color.rim,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  signIn: { gap: 12, paddingHorizontal: 4 },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
  errorText: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  date: { alignSelf: 'center', color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  user: { alignItems: 'flex-end', gap: 4, paddingTop: 4 },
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
  context: { color: color.muted, fontFamily: font.regular, fontSize: 11, fontVariant: ['tabular-nums'] },
  attached: { flexDirection: 'row', flexWrap: 'wrap', justifyContent: 'flex-end', gap: 6 },
  thumb: {
    height: 64,
    minWidth: 48,
    borderRadius: 10,
    overflow: 'hidden',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  thumbPicture: { width: 64, height: 64 },
  copy: { width: 28, height: 28, alignItems: 'center', justifyContent: 'center' },
  starters: { marginBottom: 10 },
  startersWrap: { flexGrow: 0 },
  chipsWrap: { flexDirection: 'row', flexWrap: 'wrap', gap: 8, paddingHorizontal: 14, paddingBottom: 10 },
  chip: { height: 36, borderRadius: 18, backgroundColor: '#ffffff0f', paddingHorizontal: 14, justifyContent: 'center' },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  composer: { paddingHorizontal: 16 },
  runRow: { height: 48, marginBottom: 9, alignItems: 'center', justifyContent: 'center' },
  runPill: { height: 44, paddingLeft: 14, paddingRight: 4, gap: 8, flexDirection: 'row', alignItems: 'center' },
  runLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 12 },
});
