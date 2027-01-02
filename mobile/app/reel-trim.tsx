import { useFocusEffect, useLocalSearchParams, useRouter } from 'expo-router';
import {
  ArrowLeftToLine,
  ArrowRightToLine,
  Check,
  ChevronLeft,
  Pause,
  Play,
  Redo2,
  SkipBack,
  SkipForward,
  TriangleAlert,
  Undo2,
  type LucideIcon,
} from 'lucide-react-native';
import { useCallback, useEffect, useMemo } from 'react';
import { ActivityIndicator, PixelRatio, Pressable, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { ENDING_US, REEL_LIMIT_US, candidateOf, keptByCrop, moved, pictureAspect, runsInto } from '../../src/lib/reelRules';
import { formatDuration } from '../../src/lib/time';
import { tokenAt, type Token } from '../../src/lib/transcript';
import type { ReelCandidate, TakeGroup } from '../../src/lib/types';
import { Action, Note, Timecode } from '../src/editor/parts';
import { Words, type WordAction } from '../src/editor/panels/Words';
import { Preview, call, message, sameProject, seek, useEngine } from '../src/engine';
import { leftPageOf, useLayout, useRoom, useWhole } from '../src/layout';
import { say } from '../src/Messages';
import { setBounds, setStatus, stepMoment, useMomentSteps, useReels, useReelsLock } from '../src/reels';
import { useSettings } from '../src/settings';
import { color, font, time, type } from '../src/theme';
import { useTranscript } from '../src/transcript';
import type { Project } from '../src/types';
import { Button, GlassButton, NavBar } from '../src/ui';

const EDGE = 20;
/** The preview's share of the screen's height, which a tall video takes up. */
const PREVIEW = 0.34;
/** The width of the words beside the video on one page lying down. */
const SIDE = 356;
/** What of the half over the fold of a tall window is not the video: the bar, the transport and the fold. */
const OVER_FOLD = 140;
/** A frame this near the reel's end counts as its end, as the preview tells the time of the frame it drew. */
const AT_END_US = 100_000;
/** The playhead moved further than this at once was moved by the user, not by playing. */
const JUMP_US = 1_000_000;

const NO_KEYS: string[] = [];
const NO_TAKES: TakeGroup[] = [];
const WORD_ACTIONS: WordAction[] = [
  { name: 'start', label: 'Start the reel here' },
  { name: 'end', label: 'End the reel here' },
];

type Side = 'start' | 'end';

const tell = (error: string) => useEngine.setState({ error });

/** A moment in the long video before it is made: playing it, hearing how it ends, and moving its start and end to any word. */
export default function ReelTrim() {
  const router = useRouter();
  const { id } = useLocalSearchParams<{ id: string }>();
  const path = useReels((s) => s.source?.path);
  const project = useEngine((s) => (sameProject(s.snapshot?.path, path) ? s.snapshot?.project : undefined));
  const c = candidateOf(project, id);
  const gone = !!project && !c;
  const room = useRoom();
  const whole = useWhole();
  const page = leftPageOf(whole);
  const sideways = whole.layout === 'sideways';

  // The AI finding again takes the moment away.
  useEffect(() => {
    if (gone) router.back();
  }, [gone, router]);
  useEffect(() => () => void call('pause').catch(() => {}), []);

  return (
    <SafeAreaView edges={['top']} style={[styles.screen, page && { paddingTop: 14, paddingLeft: page.left + page.width, paddingRight: whole.insets.right }, sideways && { paddingLeft: room.width - SIDE }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back to Moments" onPress={() => router.back()} />} title={c?.title} />
      {project && c ? <Moment project={project} c={c} /> : <ActivityIndicator color={color.muted} style={styles.waiting} />}
    </SafeAreaView>
  );
}

function Moment({ project, c }: { project: Project; c: ReelCandidate }) {
  const insets = useSafeAreaInsets();
  const stacked = useLayout() === 'stacked';
  const trim = useReels((s) => s.trims[c.id]);
  const { view, error } = useTranscript();
  const lock = useReelsLock();
  const words = view?.words ?? null;
  const changed = moved(c, words);
  const { from, to } = trim ?? c;
  const said = changed ? null : words;
  const startUs = said?.[from]?.startUs ?? c.startUs;
  const endUs = said?.[to]?.endUs ?? c.endUs;
  const tokens = useMemo<Token[]>(
    () => (words ?? []).map(({ i, startUs, endUs, text }) => ({ kind: 'word', i, startUs, endUs, text })),
    [words],
  );
  const long = c.durationUs > REEL_LIMIT_US;
  const picked = c.status === 'picked';
  const rejected = c.status === 'rejected';
  const decided = c.status === 'made' ? 'This reel is made already.' : lock;

  /** Why the reel cannot start or end at word `i`, or null. */
  const why = (side: Side, i: number): string | null => {
    if (c.status === 'made') return 'A made reel keeps its words. Open it to change them.';
    if (lock) return lock;
    if (i < 0) return 'Tap a word first.';
    const [f, t] = side === 'start' ? [i, to] : [from, i];
    if (f > t) return side === 'start' ? 'The start has to come before the end.' : 'The end has to come after the start.';
    if (f === from && t === to) return `The reel ${side}s here already.`;
    return runsInto(project, c.id, f, t);
  };
  const put = (side: Side, i: number) => {
    const reason = why(side, i);
    if (reason) return tell(reason);
    setBounds(c.id, side === 'start' ? i : from, side === 'end' ? i : to);
    if (side === 'start') seek(tokens[i].startUs);
  };

  return (
    <>
      <Stage project={project} c={c} startUs={startUs} endUs={endUs} />
      <View style={[styles.facts, stacked && styles.factsUnder]}>
        <View style={styles.factsRow}>
          {long && <TriangleAlert size={13} color={color.warn} />}
          <Text style={[styles.length, long && styles.long]}>
            {formatDuration(c.durationUs)} once cut{long ? ', over a minute' : ''} · {time(startUs)}–{time(endUs)}
          </Text>
        </View>
        {!!c.why && (
          <Text numberOfLines={2} style={type.muted}>
            {c.why}
          </Text>
        )}
      </View>
      <View style={styles.words}>
        {error && <Note text={error} />}
        {!view && !error && <ActivityIndicator color={color.muted} style={styles.waiting} />}
        {changed && <Note text="The video changed since this reel was found. Use Find again." />}
        {said && (
          <>
            <Ends tokens={tokens} why={why} onPut={put} />
            <Words
              tokens={tokens}
              takes={NO_TAKES}
              keys={NO_KEYS}
              selection={{ lo: from, hi: to }}
              chooseWhy={null}
              band
              actions={WORD_ACTIONS}
              onPress={(i) => seek(tokens[i].startUs)}
              onAction={(side, i) => put(side as Side, i)}
            />
          </>
        )}
      </View>
      <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, EDGE) }]}>
        <Button
          kind="raised"
          label={rejected ? 'Restore' : 'Reject'}
          reason={decided}
          onPress={() => setStatus([c.id], rejected ? 'proposed' : 'rejected')}
          style={styles.flex}
        />
        <Button
          kind={picked ? 'raised' : 'prominent'}
          Icon={picked ? Check : undefined}
          label={picked ? 'Checked' : 'Check'}
          reason={changed ? 'Its words moved since it was found. Use Find again.' : decided}
          onPress={() => setStatus([c.id], picked ? 'proposed' : 'picked')}
          style={styles.flex}
        />
      </View>
    </>
  );
}

/** Starts or ends the reel at the word under the playhead. It listens to the playhead itself, so a played word redraws only this. */
function Ends({
  tokens,
  why,
  onPut,
}: {
  tokens: Token[];
  why: (side: Side, i: number) => string | null;
  onPut: (side: Side, i: number) => void;
}) {
  const at = useEngine((s) => tokenAt(tokens, s.transport.tUs));
  const word = tokens[at]?.kind === 'word' ? tokens[at].text : undefined;
  return (
    <View style={styles.ends}>
      <View style={styles.end}>
        <Action label="Start here" detail={word} Icon={ArrowLeftToLine} why={why('start', at)} onPress={() => onPut('start', at)} />
      </View>
      <View style={styles.end}>
        <Action label="End here" detail={word} Icon={ArrowRightToLine} why={why('end', at)} onPress={() => onPut('end', at)} />
      </View>
    </View>
  );
}

/** The long video at the reel, what Center crop leaves out of it dimmed, and the reel's transport with Undo and Redo. */
function Stage({ project, c, startUs, endUs }: { project: Project; c: ReelCandidate; startUs: number; endUs: number }) {
  const window = useRoom();
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const playing = useEngine((s) => s.transport.playing);
  const { canUndo, canRedo } = useMomentSteps();
  const lock = useReelsLock();
  const crop = useSettings((s) => s.reelFraming) === 'crop';
  const aspect = project.canvas.width / project.canvas.height;
  const whole = useWhole();
  const { layout, insets } = whole;
  const page = leftPageOf(whole);
  /** Where the video stands beside its words: the left page, or what they leave of one lying down. */
  const place = page ?? (layout === 'sideways' ? { left: 0, top: 0, width: window.width - SIDE, height: window.height } : null);
  const most = place
    ? { width: place.width - 2 * EDGE, height: place.height - 2 * EDGE }
    : { width: window.width - 2 * EDGE, height: layout === 'stacked' ? window.height / 2 - insets.top - OVER_FOLD : window.height * PREVIEW };
  const width = Math.round(Math.min(most.width, most.height * aspect));
  const height = Math.round(width / aspect);
  const picture = pictureAspect(project, c.id);
  const kept = crop && picture > 0 ? keptByCrop(aspect, picture) : null;

  useFocusEffect(
    useCallback(() => {
      const pixels = PixelRatio.get();
      if (epoch) call('view', { width: Math.round(width * pixels), height: Math.round(height * pixels) }).catch(() => {});
    }, [epoch, width, height]),
  );
  // Playback stops where the reel ends, once it gets there from inside it.
  useEffect(
    () =>
      useEngine.subscribe(({ transport: { tUs, playing } }, { transport: { tUs: before } }) => {
        if (!playing || before >= endUs || tUs < endUs || tUs - before > JUMP_US) return;
        call('pause').catch(() => {});
        seek(endUs);
      }),
    [endUs],
  );

  const run = (method: 'play' | 'pause') => call(method).catch((e) => tell(message(e)));
  const toggle = () => {
    if (playing) return run('pause');
    const { tUs } = useEngine.getState().transport;
    if (Math.abs(tUs - endUs) < AT_END_US) seek(startUs);
    run('play');
  };
  const playEnding = () => {
    seek(Math.max(startUs, endUs - ENDING_US));
    if (!playing) run('play');
  };
  const step = (verb: string, way: 'undo' | 'redo') => async () => {
    if (lock) return tell(lock);
    try {
      const done = await stepMoment(way);
      if (done) say(`${verb} ${done.ai ? 'AI run' : done.label}`);
    } catch (e) {
      tell(message(e));
    }
  };

  return (
    <>
      <Pressable accessible={false} onPress={toggle} style={[styles.stage, { width, height }, place && [styles.stageBeside, { left: place.left + (place.width - width) / 2, top: place.top + (place.height - height) / 2 }]]}>
        <Preview style={StyleSheet.absoluteFill} />
        {kept && <CropGuide {...kept} />}
      </Pressable>
      <View style={styles.controls}>
        <View style={styles.side}>
          <Text style={type.timecode}>
            <Timecode />
          </Text>
        </View>
        <Round Icon={SkipBack} label="Reel start" onPress={() => seek(startUs)} />
        <Pressable accessibilityRole="button" accessibilityLabel={playing ? 'Pause' : 'Play the reel'} onPress={toggle} style={styles.play}>
          {playing ? <Pause size={20} color="#000" fill="#000" /> : <Play size={20} color="#000" fill="#000" style={styles.playGlyph} />}
        </Pressable>
        <Round Icon={SkipForward} label="Hear the ending" onPress={playEnding} />
        <View style={[styles.side, styles.right]}>
          <Round Icon={Undo2} label="Undo" off={!canUndo} why={lock} onPress={step('Undid', 'undo')} />
          <Round Icon={Redo2} label="Redo" off={!canRedo} why={lock} onPress={step('Redid', 'redo')} />
        </View>
      </View>
    </>
  );
}

function Round({
  Icon,
  label,
  off,
  why,
  onPress,
}: {
  Icon: LucideIcon;
  label: string;
  off?: boolean;
  why?: string | null;
  onPress: () => void;
}) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityHint={why ?? undefined}
      accessibilityState={{ disabled: off || !!why }}
      disabled={off && !why}
      onPress={onPress}
      style={styles.round}>
      <Icon size={18} color={off || why ? color.subtle : color.fg} />
    </Pressable>
  );
}

const percent = (share: number) => `${share * 100}%` as const;

/** What Center crop keeps of the picture, with the rest dimmed. */
function CropGuide({ left, top, width, height }: { left: number; top: number; width: number; height: number }) {
  const [x, y] = [percent(left), percent(top)];
  return (
    <View pointerEvents="none" style={StyleSheet.absoluteFill}>
      <View style={[styles.dim, { left: 0, right: 0, top: 0, height: y }]} />
      <View style={[styles.dim, { left: 0, right: 0, bottom: 0, height: y }]} />
      <View style={[styles.dim, { left: 0, top: y, bottom: y, width: x }]} />
      <View style={[styles.dim, { right: 0, top: y, bottom: y, width: x }]} />
      <View style={[styles.kept, { left: x, top: y, width: percent(width), height: percent(height) }]} />
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  flex: { flex: 1 },
  waiting: { marginTop: 32 },
  ends: { flexDirection: 'row', gap: 8, paddingVertical: 4 },
  end: { flex: 1 },
  stage: { alignSelf: 'center', marginTop: 8, borderRadius: 10, overflow: 'hidden', backgroundColor: color.stage },
  stageBeside: { position: 'absolute', marginTop: 0 },
  dim: { position: 'absolute', backgroundColor: '#00000073' },
  kept: { position: 'absolute', borderWidth: 1, borderStyle: 'dashed', borderColor: '#f2f2f580' },
  controls: { flexDirection: 'row', alignItems: 'center', justifyContent: 'center', gap: 8, paddingVertical: 6, paddingHorizontal: EDGE },
  side: { flex: 1, flexDirection: 'row', alignItems: 'center' },
  right: { justifyContent: 'flex-end' },
  round: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  play: { width: 48, height: 48, borderRadius: 24, backgroundColor: '#fff', alignItems: 'center', justifyContent: 'center' },
  playGlyph: { marginLeft: 2 },
  facts: { gap: 4, paddingHorizontal: EDGE, paddingBottom: 8 },
  factsUnder: { paddingTop: 24 },
  factsRow: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  length: { flexShrink: 1, color: color.fg, fontFamily: font.medium, fontSize: 13, fontVariant: ['tabular-nums'] },
  long: { color: color.warn },
  words: { flex: 1, gap: 8, paddingHorizontal: EDGE },
  footer: {
    flexDirection: 'row',
    gap: 10,
    paddingTop: 12,
    paddingHorizontal: 16,
    borderTopWidth: 1,
    borderTopColor: color.hairline,
    backgroundColor: color.bg,
  },
});
