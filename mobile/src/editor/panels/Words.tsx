import { AudioLines, Gauge, Pause, type LucideIcon } from 'lucide-react-native';
import { memo, useEffect, useEffectEvent, useMemo, useRef, useState, type ComponentRef, type ReactNode } from 'react';
import { FlatList, Pressable, StyleSheet, Text, View, type FlatListProps } from 'react-native';

import { keyAsText, keyLine } from '../../../../src/lib/keywords';
import { formatDuration, formatTime } from '../../../../src/lib/time';
import {
  MAYBE_FILLER,
  cutLabel,
  layout,
  speedText,
  startedAt,
  takeIssues,
  takeRows,
  tokenAt,
  type Block,
  type Run,
  type TakeRows,
  type Token,
} from '../../../../src/lib/transcript';
import { joinWords } from '../../../../src/lib/writing';
import type { TakeGroup } from '../../../../src/lib/types';
import { useEngine } from '../../engine';
import { sayWhy } from '../../Messages';
import { color, font, type } from '../../theme';

type Paragraph = { from: number; to: number; blocks: Block[] };

/** The room under the text that the bar of a selection covers. */
const BAR = 120;
/** How many paragraphs before the first one of the list join it when the user scrolls up to it. */
const EARLIER = 12;
/** The system keeps what it has drawn in place when paragraphs join before it, so they wait until a new list, which may
 * come with a new screen, has been drawn. */
const DRAWN_MS = 600;

/** What a screen reader offers on a word besides pressing it. */
export type WordAction = { name: string; label: string };

const CORRECT: WordAction[] = [{ name: 'correct', label: 'Correct the word' }];

type Hands = {
  press: (i: number) => void;
  hold: (i: number) => void;
  act: (action: string, i: number) => void;
  choose: (group: number, take: number) => void;
  /** The word that plays now, once it shows. */
  playing: (word: ComponentRef<typeof View>) => void;
};

/**
 * The transcript as text: paragraphs led by their time, with pauses and hesitations as chips and what cuts took out
 * struck through. Only the paragraphs near the screen are drawn, and playing redraws the word that plays. While the
 * video plays the list keeps that word in view, until the user scrolls or selects. As a `band` the selection is one mark
 * over the text, which the list starts at, and the words outside it are `muted` whatever was said.
 */
export function Words({
  tokens,
  takes,
  keys,
  selection,
  chooseWhy,
  onPress,
  onHold,
  onChoose,
  band = false,
  actions = CORRECT,
  onAction,
}: {
  tokens: Token[];
  takes: TakeGroup[];
  /** The key word colour of each token that a caption shows as a key word. */
  keys: (string | null)[];
  /** The first and the last token selected. */
  selection: { lo: number; hi: number } | null;
  /** Why no take can be chosen now, or null. */
  chooseWhy: string | null;
  onPress: (i: number) => void;
  onHold?: (i: number) => void;
  onChoose?: (group: number, take: number) => void;
  band?: boolean;
  actions?: WordAction[];
  /** Runs the action named, holding a word when left out. */
  onAction?: (action: string, i: number) => void;
}) {
  const paragraphs = useMemo(() => layout(tokens, takeRows(tokens)), [tokens]);
  const list = useRef<ComponentRef<typeof FlatList<Paragraph>>>(null);
  const frame = useRef<ComponentRef<typeof View>>(null);
  /** The list's place on the screen, how far it is scrolled, the tokens it shows, whether the user moved it, and when it
   * was made. */
  const seen = useRef({ top: 0, height: 0, offset: 0, from: 0, to: Infinity, free: false, made: Date.now() });
  const at = useEngine((s) => paragraphAt(paragraphs, startedAt(tokens, s.transport.tUs)));
  const playing = useEngine((s) => s.transport.playing);
  const scrubbing = useEngine((s) => s.scrubbing);
  /**
   * The paragraph the list starts with. How far down a paragraph lies is known only once all before it were drawn, so
   * the list goes to one far away by starting anew with it, as list number `list`.
   */
  const [start, setStart] = useState(() => ({
    first: Math.max(0, band && selection ? paragraphAt(paragraphs, selection.lo) : at),
    list: 0,
  }));
  const first = Math.min(start.first, Math.max(0, paragraphs.length - 1));
  const shown = useMemo(() => paragraphs.slice(first), [paragraphs, first]);

  const joinEarlier = () => {
    if (first === 0) return;
    const join = () => setStart((s) => (s.list === start.list ? { ...s, first: Math.max(0, first - EARLIER) } : s));
    setTimeout(join, Math.max(0, seen.current.made + DRAWN_MS - Date.now()));
  };

  const latest = useRef({ onPress, onHold, onChoose, onAction });
  latest.current = { onPress, onHold, onChoose, onAction };
  const hands = useMemo<Hands>(
    () => ({
      press: (i) => {
        seen.current.free = true;
        latest.current.onPress(i);
      },
      hold: (i) => latest.current.onHold?.(i),
      act: (action, i) => (latest.current.onAction ? latest.current.onAction(action, i) : latest.current.onHold?.(i)),
      choose: (group, take) => latest.current.onChoose?.(group, take),
      playing: (word) => {
        const { top, height, free } = seen.current;
        if (free || !height || !useEngine.getState().transport.playing) return;
        word.measureInWindow((_x, y, _width, h) => {
          if (y >= top && y + h <= top + height) return;
          list.current?.scrollToOffset({ offset: Math.max(0, seen.current.offset + y - top - height / 4), animated: true });
        });
      },
    }),
    [],
  );

  const show = useEffectEvent(() => {
    const paragraph = paragraphs[at];
    const { from, to } = seen.current;
    if (!paragraph || (paragraph.to > from && paragraph.from <= to)) return;
    Object.assign(seen.current, { offset: 0, from: paragraph.from, to: paragraph.to, made: Date.now() });
    setStart((s) => ({ first: at, list: s.list + 1 }));
  });
  const follow = useEffectEvent(() => {
    if (playing && !seen.current.free) show();
  });
  useEffect(() => {
    if (playing) seen.current.free = false;
    follow();
  }, [playing]);
  useEffect(() => follow(), [at]);
  const scrubbed = useRef(false);
  useEffect(() => {
    if (scrubbed.current && !scrubbing) show();
    scrubbed.current = scrubbing;
  }, [scrubbing]);

  const onViewable = useRef<NonNullable<FlatListProps<Paragraph>['onViewableItemsChanged']>>(({ viewableItems }) => {
    const visible = viewableItems.map(({ item }) => item);
    if (visible.length > 0)
      Object.assign(seen.current, { from: Math.min(...visible.map((p) => p.from)), to: Math.max(...visible.map((p) => p.to)) });
  }).current;

  return (
    <View
      ref={frame}
      style={styles.frame}
      onLayout={() => frame.current?.measureInWindow((_x, top, _width, height) => Object.assign(seen.current, { top, height }))}>
      <FlatList
        key={start.list}
        ref={list}
        data={shown}
        extraData={[tokens, takes, keys, selection, chooseWhy]}
        keyExtractor={(_, i) => String(first + i)}
        renderItem={({ item }) => {
          const chosen = selection && selection.hi >= item.from && selection.lo < item.to ? selection : null;
          return (
            <ParagraphView
              tokens={tokens}
              paragraph={item}
              takes={takes}
              keys={keys}
              lo={chosen?.lo ?? -1}
              hi={chosen?.hi ?? -1}
              chooseWhy={chooseWhy}
              hands={hands}
              band={band}
              actions={actions}
            />
          );
        }}
        initialNumToRender={6}
        maxToRenderPerBatch={4}
        windowSize={7}
        showsVerticalScrollIndicator={false}
        contentContainerStyle={{ paddingBottom: selection && !band ? BAR : 24 }}
        scrollEventThrottle={16}
        onScroll={(e) => {
          seen.current.offset = e.nativeEvent.contentOffset.y;
        }}
        onScrollBeginDrag={() => {
          seen.current.free = true;
        }}
        onViewableItemsChanged={onViewable}
        maintainVisibleContentPosition={{ minIndexForVisible: 0 }}
        onStartReached={joinEarlier}
      />
    </View>
  );
}

/** The paragraph token `i` is in, or -1 before the first. */
function paragraphAt(paragraphs: Paragraph[], i: number) {
  let lo = 0;
  let hi = paragraphs.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (paragraphs[mid].to <= i) lo = mid + 1;
    else if (paragraphs[mid].from > i) hi = mid - 1;
    else return mid;
  }
  return -1;
}

/** One paragraph. It listens to the playhead itself and draws again only when another of its words plays. */
const ParagraphView = memo(function ParagraphView({
  tokens,
  paragraph: { from, to, blocks },
  takes,
  keys,
  lo,
  hi,
  chooseWhy,
  hands,
  band,
  actions,
}: {
  tokens: Token[];
  paragraph: Paragraph;
  takes: TakeGroup[];
  keys: (string | null)[];
  lo: number;
  hi: number;
  chooseWhy: string | null;
  hands: Hands;
  band: boolean;
  actions: WordAction[];
}) {
  const started = useEngine((s) => Math.max(from - 1, Math.min(to - 1, startedAt(tokens, s.transport.tUs))));
  const now = useEngine((s) => {
    const i = tokenAt(tokens, s.transport.tUs);
    return i >= from && i < to ? i : -1;
  });
  const run = (part: Run) =>
    tokens.slice(part.from, part.to + 1).map((token, n) => {
      const i = part.from + n;
      const on = i >= lo && i <= hi;
      return (
        <TokenView
          key={i}
          i={i}
          token={token}
          now={i === now}
          said={band ? on : i <= started}
          on={on}
          keyed={keys[i]}
          hands={hands}
          edge={band ? (on ? edgeOf(i === lo, i === hi) : 'outside') : null}
          actions={actions}
        />
      );
    });
  return (
    <View style={styles.paragraph}>
      <Text style={type.ruler}>{formatTime(tokens[from].startUs, false)}</Text>
      {blocks.map((block) =>
        'g' in block ? (
          <Takes key={`g${block.g}`} block={block} group={takes[block.g]} why={chooseWhy} onChoose={hands.choose} run={run} />
        ) : (
          <View key={block.from} style={[styles.words, band && styles.close]}>
            {run(block)}
          </View>
        ),
      )}
    </View>
  );
});

/** A sentence said more than once: a row per take, with a radio button that keeps it and cuts the others. */
function Takes({
  block,
  group,
  why,
  onChoose,
  run,
}: {
  block: TakeRows;
  group: TakeGroup | undefined;
  why: string | null;
  onChoose: (group: number, take: number) => void;
  run: (part: Run) => ReactNode;
}) {
  if (!group) return null;
  const chosen = group.kept ?? group.best;
  return (
    <View accessibilityRole="radiogroup" accessibilityLabel={`Takes of “${group.takes[group.best].text}”`} style={styles.takes}>
      {block.rows.map((row) => {
        const best = row.k === group.best;
        const issues = takeIssues(group.takes[row.k]);
        const note = best ? `Best · ${group.why}` : issues;
        const press = () => {
          if (why) sayWhy(why);
          else if (row.k !== group.kept) onChoose(block.g, row.k);
        };
        return (
          <View key={row.k} style={styles.take}>
            <Pressable
              accessibilityRole="radio"
              accessibilityLabel={`Take ${row.k + 1} of ${group.takes.length}${note ? `, ${note}` : ''}`}
              accessibilityHint={why ?? undefined}
              accessibilityState={{ checked: row.k === chosen, disabled: !!why }}
              hitSlop={11}
              onPress={press}
              style={[styles.radio, row.k === chosen && styles.radioOn, !!why && styles.off]}
            />
            <View style={[styles.words, styles.takeWords]}>
              {run(row)}
              {!!note && <Text style={[styles.note, best && styles.best]}>{note}</Text>}
            </View>
          </View>
        );
      })}
    </View>
  );
}

/** Where a word stands in a band over the text. */
type Edge = 'outside' | 'inside' | 'first' | 'last' | 'only';

const edgeOf = (first: boolean, last: boolean): Edge => (first ? (last ? 'only' : 'first') : last ? 'last' : 'inside');

const TokenView = memo(function TokenView({
  i,
  token,
  now,
  said,
  on,
  keyed,
  hands,
  edge,
  actions,
}: {
  i: number;
  token: Token;
  now: boolean;
  said: boolean;
  on: boolean;
  keyed: string | null | undefined;
  hands: Hands;
  edge: Edge | null;
  actions: WordAction[];
}) {
  const ref = useRef<ComponentRef<typeof View>>(null);
  useEffect(() => {
    if (now && ref.current) hands.playing(ref.current);
  }, [now, hands]);
  const common = { ref, accessibilityRole: 'button', accessibilityState: { selected: on }, onPress: () => hands.press(i) } as const;
  if (token.kind === 'word') {
    const label = [token.text, token.original && `recognised as “${token.original}”`, keyed && 'key word', token.maybeFiller && MAYBE_FILLER].filter(Boolean).join(', ');
    const own = keyed && keyAsText(keyed);
    const line = keyed && !own && { ...styles.keyLine, textDecorationColor: keyLine(keyed) === 'currentColor' ? color.fg : keyed };
    return (
      <Pressable
        {...common}
        accessibilityLabel={label}
        accessibilityActions={actions}
        onAccessibilityAction={(e) => hands.act(e.nativeEvent.actionName, i)}
        onLongPress={() => hands.hold(i)}
        style={[
          styles.word,
          edge && [styles.flush, edge !== 'outside' && [styles.band, bandEnds[edge]]],
          now && styles.wordNow,
          on && !edge && (now ? styles.pickedNow : styles.picked),
        ]}>
        <Text
          style={[
            styles.wordText,
            !!token.maybeFiller && styles.maybe,
            !!token.original && styles.corrected,
            line,
            { color: now ? '#000' : own ? keyed : said ? color.fg : color.muted },
          ]}>
          {token.text}
        </Text>
      </Pressable>
    );
  }
  if (token.kind === 'cut') {
    const { cut } = token;
    const label = cutLabel(cut);
    if (cut.words.length > 0) {
      return (
        <Pressable {...common} accessibilityLabel={label} style={[styles.word, on && styles.picked]}>
          <Text style={[styles.wordText, styles.struck]}>{joinWords(cut.words)}</Text>
        </Pressable>
      );
    }
    const Icon = cut.kind === 'hesitation' ? AudioLines : Pause;
    return <Chip common={common} label={label} text={formatDuration(cut.durationUs)} Icon={Icon} tint={color.muted} on={on} struck />;
  }
  if (token.kind === 'sped') {
    const label = `Pause sped up ${speedText(token.speed)}, ${formatDuration(token.wasUs)}`;
    return <Chip common={common} label={label} text={speedText(token.speed)} Icon={Gauge} tint={color.muted} on={on} now={now} />;
  }
  if (token.kind === 'pause') {
    const length = formatDuration(token.gapUs);
    return <Chip common={common} label={`Pause, ${length}`} text={length} Icon={Pause} tint={color.warn} on={on} now={now} />;
  }
  const length = formatDuration(token.endUs - token.startUs);
  return (
    <Chip
      common={common}
      label={`Hesitation, ${length}`}
      text={`Hesitation ${length}`}
      Icon={AudioLines}
      tint={color.warn}
      on={on}
      now={now}
    />
  );
});

/** A pause, a hesitation or a pause sped up, between the words; `struck` once a cut took it. */
function Chip({
  common,
  label,
  text,
  Icon,
  tint,
  on,
  now,
  struck,
}: {
  common: object;
  label: string;
  text: string;
  Icon: LucideIcon;
  tint: string;
  on: boolean;
  now?: boolean;
  struck?: boolean;
}) {
  return (
    <Pressable
      {...common}
      accessibilityLabel={label}
      hitSlop={3}
      style={[styles.chip, { borderColor: tint }, now && styles.chipNow, on && styles.picked]}>
      <Icon size={11} color={tint} />
      <Text style={[styles.chipLabel, { color: tint }, struck && styles.line]}>{text}</Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  frame: { flex: 1 },
  paragraph: { gap: 4, paddingBottom: 16 },
  words: { flexDirection: 'row', flexWrap: 'wrap', alignItems: 'center', columnGap: 5, rowGap: 6 },
  word: { borderRadius: 4, borderWidth: 1.5, borderColor: 'transparent', paddingHorizontal: 2 },
  wordNow: { backgroundColor: color.accent },
  close: { columnGap: 0 },
  flush: { borderWidth: 0, borderRadius: 0, paddingHorizontal: 4.5, paddingVertical: 1.5 },
  band: { backgroundColor: '#2997ff40' },
  picked: { backgroundColor: '#2997ff33', borderColor: color.accent, borderStyle: 'solid' },
  pickedNow: { borderColor: color.fg },
  wordText: { fontFamily: font.regular, fontSize: 17, lineHeight: 24 },
  maybe: { textDecorationLine: 'underline', textDecorationStyle: 'dashed', textDecorationColor: color.muted },
  corrected: { textDecorationLine: 'underline', textDecorationStyle: 'dotted', textDecorationColor: color.muted },
  keyLine: { textDecorationLine: 'underline', textDecorationStyle: 'solid' },
  struck: { color: color.muted, textDecorationLine: 'line-through' },
  line: { textDecorationLine: 'line-through' },
  chip: {
    height: 24,
    borderRadius: 12,
    borderWidth: 1,
    borderStyle: 'dashed',
    paddingHorizontal: 8,
    gap: 5,
    flexDirection: 'row',
    alignItems: 'center',
  },
  chipNow: { backgroundColor: '#ff9f0a26' },
  chipLabel: { fontFamily: font.medium, fontSize: 11, fontVariant: ['tabular-nums'] },
  takes: { gap: 10, paddingVertical: 4 },
  take: { flexDirection: 'row', alignItems: 'flex-start', gap: 10 },
  takeWords: { flex: 1 },
  radio: { width: 22, height: 22, marginTop: 3, borderRadius: 11, borderWidth: 1.5, borderColor: color.subtle },
  radioOn: { borderWidth: 6, borderColor: color.accent },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  best: { color: color.accent },
  off: { opacity: 0.4 },
});

const LEFT = { borderTopLeftRadius: 5, borderBottomLeftRadius: 5 };
const RIGHT = { borderTopRightRadius: 5, borderBottomRightRadius: 5 };
const bandEnds = StyleSheet.create({ inside: {}, first: LEFT, last: RIGHT, only: { ...LEFT, ...RIGHT } });
