import * as Haptics from 'expo-haptics';
import { useEffect, useMemo, useRef, useState, type ComponentRef } from 'react';
import { Animated, Easing, Image, PanResponder, StyleSheet, Text, View, type GestureResponderEvent } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import Svg, { Path } from 'react-native-svg';

import { SNAP_PX, useLift, type LiftHandlers } from '../editor/timeline/gestures';
import { Handle, type TrimHandlers } from '../editor/timeline/Lane';
import { useRoom } from '../layout';
import { useReducedMotion } from '../phone';
import { setSettings, useSettings } from '../settings';
import { FIXED_TEXT, LARGE_TEXT, color, font, type } from '../theme';
import { Continue, GLIDE, Heading, Quiet, Rise, holdSidesAround } from './parts';

type Id = 'a' | 'b' | 'c';
/** A clip of the main track in seconds: where in its file it starts, how long it is and how long its file is. */
type Piece = { id: Id; from: number; long: number; file: number };
type Gesture = 'drag' | 'trim' | 'pinch';

const START: Piece[] = [
  { id: 'a', from: 0, long: 0.917, file: 1.5 },
  { id: 'b', from: 0.371, long: 1, file: 2 },
  { id: 'c', from: 0.28, long: 1.083, file: 2 },
];
const PICTURES: Record<Id, number> = { a: 0, b: 1, c: 2 };
const ZOOM = 220;
const NEAREST = 460;
const FARTHEST = 110;
const PLAYHEAD = 1.436;
const SHORTEST = 0.25;
const TILE = { width: 120, height: 114, divider: 1 };
/** Two frames of each clip, one after the other, so a clip reads as film. */
const FRAMES = 2;
const TOP = 34;
/** How far a gesture has to go to count as tried. */
const TRIED = { drag: 24, trim: 0.06, pinch: 0.12 };

const HINTS: Record<Gesture, [string, string]> = {
  drag: ['Hold a clip and drag it', 'It lifts once your finger rests on it.'],
  trim: ['Now pull to trim', 'Pull a white side of the selected clip.'],
  pinch: ['Now pinch to zoom', 'Put two fingers on the clip and spread them.'],
};
const ALL_TRIED: [string, string] = ["That's how you edit here", 'Every timeline in Nuzky moves like this one.'];

/** Where each clip starts, back to back as on the main track. */
function starts(pieces: Piece[]) {
  let at = 0;
  return Object.fromEntries(pieces.map((piece) => [piece.id, (at += piece.long) - piece.long])) as Record<Id, number>;
}

/** A piece of the editor's timeline to try with the fingers: hold and drag, pull a side, pinch. */
export function FingersQuestion({ onNext }: { onNext: () => void }) {
  const insets = useSafeAreaInsets();
  const width = useRoom().width - insets.left - insets.right;
  const calm = useReducedMotion();
  const [done, setDone] = useState<Record<Gesture, boolean>>({ drag: false, trim: false, pinch: false });
  const [scrolledFirst, setScrolledFirst] = useState(false);
  const [pieces, setPieces] = useState(START);
  const [zoom, setZoom] = useState(ZOOM);
  const [head, setHead] = useState(PLAYHEAD);
  const [selected, setSelected] = useState<Id>('b');
  const [lifted, setLifted] = useState<Id | null>(null);
  const [touched, setTouched] = useState(false);
  const rests = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** The drawn fingers give way to a real one, and come back a moment after it lifts. */
  const touch = (on: boolean) => {
    if (rests.current) clearTimeout(rests.current);
    if (on) setTouched(true);
    else rests.current = setTimeout(() => setTouched(false), 700);
  };
  useEffect(() => () => clearTimeout(rests.current ?? undefined), []);
  const live = useRef({ pieces, zoom, head });
  live.current = { pieces, zoom, head };
  const timeline = useRef<ComponentRef<typeof View>>(null);
  const [middle, setMiddle] = useState<number | null>(null);
  useEffect(() => (middle === null ? undefined : holdSidesAround(middle)), [middle]);
  const half = width / 2;
  const x = (s: number) => half + (s - live.current.head) * live.current.zoom;

  const [at] = useState(() => {
    const make = () => ({ x: new Animated.Value(0), y: new Animated.Value(0), lift: new Animated.Value(0) });
    return { a: make(), b: make(), c: make() };
  });

  const finish = (gesture: Gesture) => {
    setDone((before) => {
      if (before[gesture]) return before;
      Haptics.selectionAsync().catch(() => {});
      return { ...before, [gesture]: true };
    });
    if (!useSettings.getState().gesturesTried) setSettings({ gesturesTried: true });
  };

  const trim = useRef<{ piece: Piece; side: 'left' | 'right'; edge: number; snapped: boolean } | null>(null);
  /** Where each clip is now by the state alone: back to back, but behind a start being pulled nothing closes up yet. */
  const places = () => {
    const { pieces } = live.current;
    const begin = starts(pieces);
    const t = trim.current;
    const pulled = t?.side === 'left' ? pieces.findIndex((p) => p.id === t.piece.id) : -1;
    const by = pulled >= 0 ? t!.piece.long - pieces[pulled].long : 0;
    return Object.fromEntries(pieces.map((p, i) => [p.id, x(begin[p.id] + (pulled >= 0 && i >= pulled ? by : 0))])) as Record<Id, number>;
  };
  /** Moving by themselves: until they rest, the clips are where the springs have them. */
  const [gliding, setGliding] = useState(false);
  const glides = useRef(0);
  const take = () => {
    const now = places();
    for (const { id } of live.current.pieces) at[id].x.setValue(now[id]);
    setGliding(true);
  };
  const rest = () => {
    glides.current++;
    for (const { id } of live.current.pieces) at[id].x.stopAnimation();
    setGliding(false);
  };
  /** Lets the clips slide to where they belong, all but the one a finger holds. */
  const settle = (held: Id | null = null) => {
    const round = ++glides.current;
    const to = places();
    const springs = live.current.pieces
      .filter(({ id }) => id !== held)
      .map(({ id }) => Animated.spring(at[id].x, { toValue: to[id], stiffness: 420, damping: 34, mass: 1, useNativeDriver: false }));
    Animated.parallel(springs).start(() => {
      if (round === glides.current && !held) setGliding(false);
    });
  };
  const change = (next: Piece[]) => {
    live.current.pieces = next;
    setPieces(next);
  };

  const drag = useRef<{ id: Id; x: number; far: number } | null>(null);
  const lifts: LiftHandlers = {
    onTap: (id) => {
      setSelected(id as Id);
      Haptics.selectionAsync().catch(() => {});
    },
    onLift: (clip) => {
      const id = clip as Id;
      drag.current = { id, x: places()[id], far: 0 };
      take();
      setLifted(id);
      setSelected(id);
      touch(true);
      Animated.spring(at[id].lift, { toValue: 1, stiffness: 500, damping: 30, mass: 1, useNativeDriver: false }).start();
      return true;
    },
    onDrag: (dx, dy) => {
      const d = drag.current;
      if (!d) return;
      d.far = Math.max(d.far, Math.abs(dx));
      at[d.id].x.setValue(d.x + dx);
      at[d.id].y.setValue(Math.max(-70, Math.min(70, dy)));
      const { pieces } = live.current;
      const mine = pieces.find((p) => p.id === d.id)!;
      const middle = d.x + dx + (mine.long * live.current.zoom) / 2;
      const others = pieces.filter((p) => p.id !== d.id);
      let place = 0;
      let begin = 0;
      for (const other of others) {
        if (middle > x(begin + other.long / 2) + (place >= pieces.indexOf(mine) ? mine.long * live.current.zoom : 0)) place++;
        begin += other.long;
      }
      if (place === pieces.indexOf(mine)) return;
      Haptics.selectionAsync().catch(() => {});
      const next = [...others.slice(0, place), mine, ...others.slice(place)];
      change(next);
      settle(d.id);
    },
    onDrop: () => {
      const d = drag.current;
      drag.current = null;
      setLifted(null);
      touch(false);
      if (!d) return;
      const lands = { stiffness: 380, damping: 27, mass: 1, useNativeDriver: false };
      Animated.spring(at[d.id].y, { toValue: 0, ...lands }).start();
      Animated.spring(at[d.id].lift, { toValue: 0, ...lands }).start();
      settle();
      Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light).catch(() => {});
      if (d.far >= TRIED.drag) finish('drag');
    },
    onCancel: () => lifts.onDrop(),
  };

  const trimTo = (seconds: number) => {
    const t = trim.current;
    if (!t) return;
    const { piece, side } = t;
    const low = side === 'left' ? -piece.from : SHORTEST - piece.long;
    const high = side === 'left' ? piece.long - SHORTEST : piece.file - piece.from - piece.long;
    let by = Math.max(low, Math.min(high, seconds));
    const edge = t.edge;
    const near = Math.abs(edge + by - live.current.head) * live.current.zoom < SNAP_PX;
    if (near) by = live.current.head - edge;
    if (near && !t.snapped) Haptics.selectionAsync().catch(() => {});
    t.snapped = near;
    const trimmed = side === 'left' ? { ...piece, from: piece.from + by, long: piece.long - by } : { ...piece, long: piece.long + by };
    const next = live.current.pieces.map((p) => (p.id === piece.id ? trimmed : p));
    change(next);
  };
  const trimming: TrimHandlers = {
    onTrim: (clip, side) => {
      const piece = live.current.pieces.find((p) => p.id === clip)!;
      rest();
      const edge = starts(live.current.pieces)[piece.id] + (side === 'right' ? piece.long : 0);
      trim.current = { piece, side, edge, snapped: false };
      touch(true);
      return true;
    },
    onTrimMove: (dx) => trimTo(dx / live.current.zoom),
    onTrimEnd: (keep) => {
      const t = trim.current;
      if (!keep) trimTo(0);
      touch(false);
      take();
      trim.current = null;
      settle();
      const now = live.current.pieces.find((p) => p.id === t?.piece.id);
      if (t && now && Math.abs(now.long - t.piece.long) >= TRIED.trim) finish('trim');
    },
    onTrimStep: (clip, side, dir) => {
      trimming.onTrim(clip, side);
      trimTo(dir / 10);
      trimming.onTrimEnd(true);
    },
  };

  const moves = useRef<{ kind: 'pinch' | 'scroll'; apart: number; zoom: number; head: number } | null>(null);
  const now = useRef({ finish, rest, touch });
  now.current = { finish, rest, touch };
  const responder = useRef(
    (() => {
      const apart = ({ nativeEvent: { touches } }: GestureResponderEvent) =>
        Math.max(1, Math.hypot(touches[0].pageX - touches[1].pageX, touches[0].pageY - touches[1].pageY));
      const two = (e: GestureResponderEvent) => e.nativeEvent.touches.length === 2 && !drag.current && !trim.current;
      const begin = (e: GestureResponderEvent) => {
        const pinches = e.nativeEvent.touches.length === 2;
        moves.current = { kind: pinches ? 'pinch' : 'scroll', apart: pinches ? apart(e) : 0, zoom: live.current.zoom, head: live.current.head };
        now.current.touch(true);
        now.current.rest();
      };
      const end = () => {
        const m = moves.current;
        moves.current = null;
        now.current.touch(false);
        if (m?.kind === 'pinch' && Math.abs(live.current.zoom / m.zoom - 1) >= TRIED.pinch) now.current.finish('pinch');
        else if (m?.kind === 'scroll') setScrolledFirst(true);
      };
      return PanResponder.create({
        onStartShouldSetPanResponderCapture: two,
        onMoveShouldSetPanResponderCapture: two,
        onStartShouldSetPanResponder: () => true,
        onMoveShouldSetPanResponder: (_, g) => !drag.current && !trim.current && Math.abs(g.dx) > 8,
        onPanResponderTerminationRequest: () => false,
        onPanResponderGrant: begin,
        onPanResponderMove: (e, g) => {
          const m = moves.current;
          if (!m) return;
          if (e.nativeEvent.touches.length === 2) {
            if (m.kind !== 'pinch') return begin(e);
            live.current.zoom = Math.max(FARTHEST, Math.min(NEAREST, m.zoom * (apart(e) / m.apart)));
            setZoom(live.current.zoom);
          } else if (m.kind === 'scroll') {
            const end = live.current.pieces.reduce((sum, piece) => sum + piece.long, 0);
            live.current.head = Math.max(0, Math.min(end, m.head - g.dx / live.current.zoom));
            setHead(live.current.head);
          }
        },
        onPanResponderRelease: end,
        onPanResponderTerminate: end,
      });
    })(),
  ).current;

  const next: Gesture | null = (['drag', 'trim', 'pinch'] as const).find((gesture) => !done[gesture]) ?? null;
  const [title, detail] = next ? HINTS[next] : ALL_TRIED;
  const chosen = pieces.find((p) => p.id === selected)!;
  const wide = chosen.long * zoom - 4;
  const inside = Math.min(17, wide / 4);
  const shown = places();
  /** How much a finger has pulled off the start of a clip, whose frames stay where they are until it lets go. */
  const pulledBy = (piece: Piece) => (trim.current?.side === 'left' && trim.current.piece.id === piece.id ? piece.from - trim.current.piece.from : 0);
  const edge = shown[selected] + chosen.long * zoom;
  return (
    <>
      <Rise order={0}>
        <Heading>Try it with your fingers.</Heading>
      </Rise>
      <Rise order={1} style={styles.stage}>
        <View>
          <View style={styles.names}>
            <Name label="Drag to move" done={done.drag} />
            <Name label="Pull to trim" done={done.trim} />
          </View>
          <View
            ref={timeline}
            onLayout={() => timeline.current?.measureInWindow((_, y, __, height) => setMiddle(Math.round(y + height / 2)))}
            accessibilityLabel="A piece of the timeline to try. Hold a clip and drag it, pull its side, or pinch."
            style={styles.timeline}
            {...responder.panHandlers}>
            <Ruler width={width} zoom={zoom} head={head} />
            <View style={styles.sound}>
              <Wave width={width} zoom={zoom} head={head} />
            </View>
            {pieces.map((piece) => (
              <Clip key={piece.id} piece={piece} pulled={pulledBy(piece)} zoom={zoom} x={gliding ? at[piece.id].x : shown[piece.id]} at={at[piece.id]} lifted={lifted === piece.id} handlers={lifts} />
            ))}
            <Animated.View
              pointerEvents="box-none"
              style={[
                styles.selection,
                { width: wide, zIndex: lifted ? 3 : 1, transform: [{ translateX: gliding ? at[selected].x : shown[selected] }, { translateY: at[selected].y }] },
              ]}>
              <View pointerEvents="none" style={styles.frame} />
              {(['left', 'right'] as const).map((side) => (
                <View key={side} pointerEvents={lifted ? 'none' : 'box-none'} style={StyleSheet.absoluteFill}>
                  <View pointerEvents="none" style={[styles.grip, side === 'left' ? { left: -6 } : { right: -6 }]} />
                  <Handle
                    side={side}
                    clipId={selected}
                    left={side === 'left' ? -10 : wide}
                    hitSlop={{ left: side === 'left' ? 34 - inside : inside, right: side === 'left' ? inside : 34 - inside, top: 6, bottom: 6 }}
                    atUs={(starts(pieces)[selected] + (side === 'right' ? chosen.long : 0)) * 1e6}
                    trimming={trimming}
                  />
                </View>
              ))}
            </Animated.View>
            <View pointerEvents="none" style={[styles.playhead, { left: half - 1 }]} />
            <View pointerEvents="none" style={[styles.playheadGrip, { left: half - 6 }]} />
            <Fingers next={next} done={done} half={half} edge={edge} calm={calm} away={touched} key={next} />
          </View>
          <View pointerEvents="none" style={[styles.leader, { left: DRAGS_AT }]} />
          <View pointerEvents="none" style={[styles.leader, { left: Math.max(half, Math.min(width - 24, edge + 5)) }]} />
        </View>
        <View accessibilityLiveRegion="polite" style={styles.now}>
          <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.title}>
            {title}
          </Text>
          <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.detail}>
            {next === 'drag' && scrolledFirst ? 'That scrolls. Rest your finger on a clip until it lifts.' : detail}
          </Text>
        </View>
      </Rise>
      <Rise order={2}>
        <Continue onPress={onNext} />
        <Quiet label="Not now" onPress={onNext} />
      </Rise>
    </>
  );
}

const Check = Animated.createAnimatedComponent(Path);
const CHECK = 'M4 12.5l5 5L20 6.5';

/** The name of a gesture, whose tick draws itself once it was tried. */
function Name({ label, done }: { label: string; done: boolean }) {
  const [drawn] = useState(() => new Animated.Value(0));
  useEffect(() => {
    Animated.timing(drawn, { toValue: done ? 1 : 0, duration: 300, easing: GLIDE, useNativeDriver: false }).start();
  }, [done, drawn]);
  return (
    <View accessible accessibilityLabel={`${label}${done ? ', tried' : ''}`} style={styles.name}>
      <Svg width={16} height={16} viewBox="0 0 24 24">
        <Path d={CHECK} stroke={color.fg} strokeOpacity={0.16} strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" fill="none" />
        <Check
          d={CHECK}
          stroke={color.muted}
          strokeWidth={2}
          strokeLinecap="round"
          strokeLinejoin="round"
          fill="none"
          strokeDasharray={[24, 24]}
          strokeDashoffset={drawn.interpolate({ inputRange: [0, 1], outputRange: [24, 0] })}
        />
      </Svg>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.nameLabel}>
        {label}
      </Text>
    </View>
  );
}

type Place = { x: Animated.Value; y: Animated.Value; lift: Animated.Value };

function Clip({ piece, pulled, zoom, x, at, lifted, handlers }: { piece: Piece; pulled: number; zoom: number; x: Animated.Value | number; at: Place; lifted: boolean; handlers: LiftHandlers }) {
  const touches = useLift(handlers, piece.id);
  const wide = piece.long * zoom - 4;
  const ahead = pulled * zoom;
  const first = Math.floor(ahead / TILE.width);
  const tiles = Math.ceil((ahead + wide) / TILE.width) - first;
  const scale = at.lift.interpolate({ inputRange: [0, 1], outputRange: [1, 1.04] });
  return (
    <Animated.View
      {...touches}
      accessible
      accessibilityLabel={`Clip, ${piece.long.toFixed(1)} seconds`}
      style={[styles.clip, { width: wide, zIndex: lifted ? 2 : 0, transform: [{ translateX: x }, { translateY: at.y }, { scale }] }]}>
      {Array.from({ length: tiles }, (_, i) => (
        <View key={i} pointerEvents="none" style={[styles.tile, { left: (first + i) * TILE.width - ahead }]}>
          <Image
            source={require('../../assets/welcome/frames.jpg')}
            style={{ width: TILE.width * 3 * FRAMES, height: TILE.height, marginLeft: -(PICTURES[piece.id] * FRAMES + (((first + i) % FRAMES) + FRAMES) % FRAMES) * TILE.width }}
          />
        </View>
      ))}
    </Animated.View>
  );
}

function Ruler({ width, zoom, head }: { width: number; zoom: number; head: number }) {
  const step = zoom >= 170 ? 0.1 : 0.2;
  const per = Math.round(1 / step);
  const from = Math.max(0, Math.floor((head - width / 2 / zoom) / step));
  const to = Math.ceil((head + width / 2 / zoom) / step);
  return (
    <View pointerEvents="none" style={styles.ruler}>
      {Array.from({ length: to - from + 1 }, (_, k) => {
        const i = from + k;
        const whole = i % per === 0;
        return (
          <View key={i} style={[styles.tick, whole && styles.second, { left: width / 2 + (i * step - head) * zoom }]}>
            {whole && (
              <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[type.ruler, styles.time]}>
                00:0{i / per}
              </Text>
            )}
          </View>
        );
      })}
    </View>
  );
}

const BARS = 220;
/** The sound under the clips, about four seconds of it. */
function Wave({ width, zoom, head }: { width: number; zoom: number; head: number }) {
  const path = useMemo(() => {
    let d = '';
    for (let i = 0; i < BARS; i++) {
      const loud = Math.abs(Math.sin(i * 0.19) * Math.sin(i * 0.047 + 1)) * 0.75 + 0.18 * Math.abs(Math.sin(i * 2.7));
      const h = 5 + 24 * loud;
      d += `M${i * 3} ${38 - h}h2v${h}h-2z`;
    }
    return d;
  }, []);
  const long = 3 * zoom;
  return (
    <Svg width={long} height={38} viewBox={`0 0 ${BARS * 3} 38`} preserveAspectRatio="none" style={{ position: 'absolute', left: width / 2 - head * zoom }}>
      <Path d={path} fill={color.soundBars} />
    </Svg>
  );
}

/** Where a finger drags in the drawing, from the left. */
const DRAGS_AT = 38;

/** Drawn fingers: the next gesture moves until a real finger takes over, and the ones tried stay as a quiet reminder. */
function Fingers({ next, done, half, edge, calm, away }: { next: Gesture | null; done: Record<Gesture, boolean>; half: number; edge: number; calm: boolean; away: boolean }) {
  const [moved] = useState(() => new Animated.Value(calm ? 0.6 : 0));
  const [seen] = useState(() => new Animated.Value(1));
  useEffect(() => {
    if (calm) return;
    const ease = Easing.inOut(Easing.cubic);
    const loop = Animated.loop(
      Animated.sequence([
        Animated.delay(500),
        Animated.timing(moved, { toValue: 1, duration: 760, easing: ease, useNativeDriver: true }),
        Animated.delay(380),
        Animated.timing(moved, { toValue: 0, duration: 560, easing: ease, useNativeDriver: true }),
      ]),
    );
    loop.start();
    return () => loop.stop();
  }, [moved, calm]);
  useEffect(() => {
    Animated.timing(seen, { toValue: away ? 0 : 1, duration: 180, useNativeDriver: true }).start();
  }, [away, seen]);
  const by = (x: number, y = 0) => ({
    transform: [
      { translateX: moved.interpolate({ inputRange: [0, 1], outputRange: [0, x] }) },
      { translateY: moved.interpolate({ inputRange: [0, 1], outputRange: [0, y] }) },
    ],
  });
  return (
    <Animated.View pointerEvents="none" style={[StyleSheet.absoluteFill, { opacity: seen, zIndex: 4 }]}>
      {next && done.drag && <Tip x={DRAGS_AT} y={112} arrow="M24 22h9m-4.5 4.5l4.5-4.5-4.5-4.5M20 22h-9m4.5-4.5l-4.5 4.5 4.5 4.5" />}
      {next && done.trim && <Tip x={edge + 5} y={120} arrow="M22 22H9m4.5-4.5L9 22l4.5 4.5" />}
      {next === 'drag' && <Finger x={DRAGS_AT} y={112} style={by(58)} arrow="M11 27h32m-6-6l6 6-6 6" />}
      {next === 'trim' && <Finger x={edge + 5} y={112} style={by(-44)} arrow="M43 27H11m6-6l-6 6 6 6" />}
      {next === 'pinch' && (
        <>
          <Finger x={half + 32} y={75} style={by(26, -11)} arrow="M18.6 30.3l16.8-6.6m-3.7 8.4l3.7-8.4-8.4-3.7" />
          <Finger x={half - 36} y={107} style={by(-26, 11)} arrow="M35.4 23.7l-16.8 6.6m3.7-8.4l-3.7 8.4 8.4 3.7" />
        </>
      )}
    </Animated.View>
  );
}

function Finger({ x, y, style, arrow }: { x: number; y: number; style: object; arrow: string }) {
  return (
    <Animated.View style={[styles.finger, { left: x - 27, top: y - 27 }, style]}>
      <Svg width={54} height={54} style={styles.arrow}>
        <Path d={arrow} stroke="#fff" strokeWidth={2.5} strokeLinecap="round" strokeLinejoin="round" fill="none" />
      </Svg>
    </Animated.View>
  );
}

function Tip({ x, y, arrow }: { x: number; y: number; arrow: string }) {
  return (
    <View style={[styles.tip, { left: x - 22, top: y - 22 }]}>
      <Svg width={44} height={44} style={styles.arrow}>
        <Path d={arrow} stroke="#fff" strokeWidth={1.75} strokeLinecap="round" strokeLinejoin="round" fill="none" />
      </Svg>
    </View>
  );
}

const styles = StyleSheet.create({
  stage: { flexGrow: 1, marginHorizontal: -20, justifyContent: 'center', paddingBottom: 12 },
  names: { flexDirection: 'row', justifyContent: 'space-between', paddingHorizontal: 20, paddingTop: 14, paddingBottom: 26 },
  name: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  nameLabel: { color: color.muted, fontFamily: font.medium, fontSize: 14 },
  timeline: { height: 204, backgroundColor: color.well, borderTopWidth: 1, borderBottomWidth: 1, borderColor: color.hairline, overflow: 'hidden' },
  ruler: { position: 'absolute', left: 0, right: 0, top: 8, height: 20 },
  tick: { position: 'absolute', top: 10, width: 1, height: 4, backgroundColor: '#ffffff26' },
  second: { top: 3, height: 12, backgroundColor: '#ffffff4d' },
  time: { position: 'absolute', left: 6, top: -1, width: 60 },
  clip: { position: 'absolute', left: 2, top: TOP, height: TILE.height, borderRadius: 6, overflow: 'hidden', backgroundColor: color.well },
  tile: { position: 'absolute', top: 0, width: TILE.width - TILE.divider, height: TILE.height, overflow: 'hidden' },
  selection: { position: 'absolute', left: 2, top: TOP, height: TILE.height },
  frame: {
    position: 'absolute',
    left: -10,
    right: -10,
    top: -2,
    bottom: -2,
    borderColor: '#fff',
    borderTopWidth: 2,
    borderBottomWidth: 2,
    borderLeftWidth: 10,
    borderRightWidth: 10,
    borderRadius: 8,
  },
  grip: { position: 'absolute', top: (TILE.height - 22) / 2, width: 2, height: 22, borderRadius: 1, backgroundColor: color.well },
  sound: { position: 'absolute', left: 0, right: 0, top: 154, height: 38, backgroundColor: color.sound, overflow: 'hidden' },
  playhead: { position: 'absolute', top: 6, width: 2, height: 192, backgroundColor: color.playhead, zIndex: 4 },
  playheadGrip: { position: 'absolute', top: 2, width: 12, height: 9, borderRadius: 3, backgroundColor: color.playhead, zIndex: 4 },
  finger: { position: 'absolute', width: 54, height: 54, borderRadius: 27, borderWidth: 2, borderColor: '#fff', backgroundColor: '#00000073' },
  tip: { position: 'absolute', width: 44, height: 44, borderRadius: 22, borderWidth: 2, borderColor: '#ffffffb3', backgroundColor: '#00000073' },
  arrow: { position: 'absolute', left: -2, top: -2 },
  leader: { position: 'absolute', top: 39, width: 1, height: 108, backgroundColor: '#ffffff59' },
  now: { alignItems: 'center', gap: 6, paddingTop: 22, paddingHorizontal: 20 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 20, lineHeight: 24, letterSpacing: -0.4, textAlign: 'center' },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 20, textAlign: 'center' },
});
