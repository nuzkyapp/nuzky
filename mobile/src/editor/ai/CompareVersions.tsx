import { Pause, Play } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { Animated, Image, PanResponder, PixelRatio, Pressable, StyleSheet, Text, View, type StyleProp, type ViewStyle } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import type { Look } from '../../../../src/lib/agentTeam';
import { useAi } from '../../ai';
import { Preview, call, useEngine } from '../../engine';
import { leftPageOf, rightPage, useRoom, useWhole } from '../../layout';
import { useReducedMotion } from '../../phone';
import { Screen } from '../../Screen';
import { FIXED_TEXT, color, font, time } from '../../theme';
import { WholeRow } from '../../WholeRow';
import type { Project } from '../../types';
import { Button } from '../../ui';
import { PlayheadSlider } from '../panels/Slider';
import { togglePlay } from '../playback';
import { Still, lookLine } from './Team';
import { closeVersions, showVersion, stillKey, takeVersion, useVersions } from './versions';

/** Between the version that plays and the ones beside it, of which an edge shows. */
const GAP = 14;
const EDGE = 40;
/** How far, or how fast, a finger goes to switch. */
const SWITCH_PT = 56;
const SWITCH_SPEED = 0.4;
const SLIDE_MS = 200;
/** How long the player takes to draw a version it has just got. */
const DRAWN_MS = 80;

const run = (animation: Animated.CompositeAnimation) => new Promise<void>((done) => animation.start(() => done()));

/** The versions the agents made, over the editor: one plays, and a swipe or its picture switches to another at the same
 * moment. */
export function CompareVersions(props: { project: Project; looks: Look[] }) {
  return (
    <View accessibilityViewIsModal style={styles.screen}>
      <Screen uses="pages">
        <Compared {...props} />
      </Screen>
    </View>
  );
}

function Compared({ project, looks }: { project: Project; looks: Look[] }) {
  const insets = useSafeAreaInsets();
  const room = useRoom();
  const whole = useWhole();
  /** The page of the version that plays; the rest then has the right one. */
  const page = leftPageOf(whole);
  const sides = page ? { left: 0, right: 0 } : insets;
  const sideways = !page && room.width > room.height;
  const shown = useVersions((s) => s.shown);
  const using = useVersions((s) => s.using);
  const used = useVersions((s) => s.used);
  const at = Math.max(
    0,
    looks.findIndex((l) => l.version === shown),
  );
  const look = looks[at];
  const inUse = look.version === used;
  useEffect(() => {
    useAi.setState({ covered: true });
    return () => useAi.setState({ covered: false });
  }, []);
  const still = useReducedMotion();
  const x = useRef(new Animated.Value(0)).current;
  /** The version whose picture covers the player until the player has it. */
  const [covering, setCovering] = useState<number | null>(null);
  const width = useRef(0);
  const busy = useRef(false);

  const go = async (to: number) => {
    if (!looks[to] || to === at || busy.current) return;
    busy.current = true;
    const { version } = looks[to];
    const showing = showVersion(version);
    if (!still && Math.abs(to - at) === 1) {
      await run(Animated.timing(x, { toValue: (at - to) * (width.current + GAP), duration: SLIDE_MS, useNativeDriver: true }));
      setCovering(version);
      x.setValue(0);
      if (await showing) await new Promise((done) => setTimeout(done, DRAWN_MS));
      setCovering(null);
    } else await showing;
    busy.current = false;
  };
  const several = looks.length > 1;
  const place = [
    several && `${at + 1} of ${looks.length}`,
    !look.finished && 'not finished',
    // With the pictures under it the line has room for one of the two.
    several && (look.finished || sideways) && 'swipe to switch',
    !several && look.finished && look.about,
  ].filter(Boolean);
  return (
    <View style={[styles.flex, { paddingTop: insets.top + 6, paddingBottom: Math.max(insets.bottom, 12) }, page && rightPage(whole)]}>
      <View style={[styles.top, { paddingLeft: sides.left + 16, paddingRight: sides.right + 16 }]}>
        <View style={styles.side}>
          <Pressable accessibilityRole="button" accessibilityHint="The versions stay in the chat" hitSlop={8} onPress={closeVersions}>
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.none}>
              {used !== null ? 'Close' : several ? 'Use none' : "Don't use"}
            </Text>
          </Pressable>
        </View>
        <View
          accessible
          accessibilityRole="adjustable"
          accessibilityLabel="Version"
          accessibilityValue={{ text: `${look.name}, ${at + 1} of ${looks.length}. ${look.about}` }}
          accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }]}
          onAccessibilityAction={(e) => go(at + (e.nativeEvent.actionName === 'increment' ? 1 : -1))}
          style={styles.titles}>
          <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.title}>
            {look.name}
          </Text>
          <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.place}>
            {place.join(' · ')}
          </Text>
        </View>
        <View style={[styles.side, styles.sideEnd]}>
          <Button label={inUse ? 'In use' : using ? 'Using…' : 'Use'} height={44} disabled={using || inUse} onPress={takeVersion} />
        </View>
      </View>
      <Stage
        project={project}
        looks={looks}
        at={at}
        x={x}
        covering={covering}
        style={page ? [styles.stageBeside, page] : whole.layout === 'stacked' && { flex: 0, height: room.height / 2 - 20 - insets.top - 68 }}
        onStep={go}
        onWidth={(w) => {
          width.current = w;
        }}
      />
      <Transport left={sides.left} right={sides.right} style={page ? styles.transportBeside : whole.layout === 'stacked' && styles.transportUnder} />
      {!sideways && several && (
        <WholeRow role="radiogroup" gap={14} inset={16} align="center" style={styles.row}>
          {looks.map((l, i) => (
            <Pressable
              key={l.version}
              accessibilityRole="radio"
              accessibilityLabel={lookLine(l)}
              accessibilityState={{ selected: i === at }}
              onPress={() => go(i)}
              style={styles.version}>
              <View style={[styles.ring, i === at && styles.ringOn]}>
                <Still version={l.version} height={84} />
              </View>
              <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.name, i === at && styles.nameOn]}>
                {l.name}
              </Text>
            </Pressable>
          ))}
        </WholeRow>
      )}
    </View>
  );
}

/** The version that plays between the pictures of the ones beside it, which slide in its place. The picture that
 * came covers the player until that has the version. */
function Stage({
  project,
  looks,
  at,
  x,
  covering,
  style,
  onStep,
  onWidth,
}: {
  project: Project;
  looks: Look[];
  at: number;
  /** How far the finger or the switch moved them. */
  x: Animated.Value;
  covering: number | null;
  style?: StyleProp<ViewStyle>;
  onStep: (to: number) => void;
  onWidth: (width: number) => void;
}) {
  const [box, setBox] = useState({ width: 0, height: 0 });
  const { width: cw, height: ch } = project.canvas;
  const inset = 2 * Number(StyleSheet.flatten(style)?.paddingVertical ?? 0);
  const room = looks.length > 1 ? box.width - 2 * EDGE : box.width - 32;
  const k = Math.max(0, Math.min(room / cw, (box.height - inset) / ch));
  const width = Math.round(cw * k);
  const height = Math.round(ch * k);
  const now = useRef({ at, count: looks.length, onStep });
  now.current = { at, count: looks.length, onStep };

  useEffect(() => {
    if (!width || !height) return;
    const pixels = PixelRatio.get();
    call('view', { width: Math.round(width * pixels), height: Math.round(height * pixels) }).catch(() => {});
  }, [width, height]);
  useEffect(() => onWidth(width));

  const responder = useRef(
    PanResponder.create({
      onMoveShouldSetPanResponder: (_, g) => now.current.count > 1 && Math.abs(g.dx) > 8 && Math.abs(g.dx) > Math.abs(g.dy),
      onPanResponderMove: (_, g) => {
        const { at, count } = now.current;
        const end = (g.dx > 0 && at === 0) || (g.dx < 0 && at === count - 1);
        x.setValue(end ? g.dx / 4 : g.dx);
      },
      onPanResponderRelease: (_, g) => {
        const { at, count, onStep } = now.current;
        const to = at + (g.dx < 0 ? 1 : -1);
        const far = Math.abs(g.dx) > SWITCH_PT || Math.abs(g.vx) > SWITCH_SPEED;
        if (far && to >= 0 && to < count) onStep(to);
        else Animated.spring(x, { toValue: 0, useNativeDriver: true }).start();
      },
      onPanResponderTerminate: () => Animated.spring(x, { toValue: 0, useNativeDriver: true }).start(),
    }),
  ).current;

  const frame = { width, height };
  return (
    <View style={[styles.stage, style]} onLayout={(e) => setBox(e.nativeEvent.layout)} {...responder.panHandlers}>
      {width > 0 && (
        <Animated.View style={[frame, { transform: [{ translateX: x }] }]}>
          <Preview style={StyleSheet.absoluteFill} />
          {covering !== null && (
            <View pointerEvents="none" style={StyleSheet.absoluteFill}>
              <Picture version={covering} />
            </View>
          )}
          {[-1, 1].map(
            (side) =>
              looks[at + side] && (
                <Pressable
                  key={side}
                  accessible={false}
                  onPress={() => onStep(at + side)}
                  style={[styles.beside, frame, { left: side * (width + GAP) }]}>
                  <Picture version={looks[at + side].version} />
                </Pressable>
              ),
          )}
        </Animated.View>
      )}
    </View>
  );
}

function Picture({ version }: { version: number }) {
  const uri = useVersions((s) => s.stills[stillKey(version)]);
  return uri ? (
    <Image source={{ uri }} resizeMode="cover" style={StyleSheet.absoluteFill} />
  ) : (
    <View style={[StyleSheet.absoluteFill, styles.blank]} />
  );
}

function Transport({ left, right, style }: { left: number; right: number; style?: StyleProp<ViewStyle> }) {
  const { tUs, playing } = useEngine((s) => s.transport);
  const durationUs = useVersions((s) => s.durationUs);
  const Icon = playing ? Pause : Play;
  return (
    <View style={[styles.transport, { paddingLeft: left + 8, paddingRight: right + 20 }, style]}>
      <Pressable accessibilityRole="button" accessibilityLabel={playing ? 'Pause' : 'Play'} onPress={() => togglePlay()} style={styles.play}>
        <Icon size={24} color={color.fg} fill={color.fg} />
      </Pressable>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.time}>
        {time(tUs)}
      </Text>
      <View style={styles.scrub}>
        <PlayheadSlider durationUs={durationUs} />
      </View>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={[styles.time, styles.total]}>
        {time(durationUs)}
      </Text>
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { ...StyleSheet.absoluteFill, backgroundColor: '#000' },
  flex: { flex: 1 },
  // The version is placed on the left page from the screen's own corner.
  stageBeside: { position: 'absolute', flex: 0, marginTop: 0, paddingVertical: 20 },
  transportBeside: { marginTop: 'auto' },
  transportUnder: { marginTop: 40 },
  top: { minHeight: 52, flexDirection: 'row', alignItems: 'center', gap: 8 },
  side: { width: 92, alignItems: 'flex-start' },
  sideEnd: { alignItems: 'flex-end' },
  none: { color: color.accent, fontFamily: font.regular, fontSize: 16 },
  titles: { flex: 1, alignItems: 'center', gap: 1 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  place: { color: color.muted, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
  stage: { flex: 1, marginTop: 10, overflow: 'hidden', alignItems: 'center', justifyContent: 'center' },
  beside: { position: 'absolute', top: 0, opacity: 0.35 },
  blank: { backgroundColor: color.panel },
  transport: { height: 56, flexDirection: 'row', alignItems: 'center', gap: 10 },
  play: { width: 48, height: 48, alignItems: 'center', justifyContent: 'center' },
  time: { color: color.fg, fontFamily: font.medium, fontSize: 13, fontVariant: ['tabular-nums'] },
  total: { color: color.muted },
  scrub: { flex: 1 },
  row: { paddingBottom: 4 },
  version: { alignItems: 'center', gap: 5, maxWidth: 96 },
  ring: { padding: 2, borderWidth: 2, borderColor: 'transparent' },
  ringOn: { borderColor: color.accent },
  name: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  nameOn: { color: color.fg, fontFamily: font.semibold },
});
