import { ArrowUp, Check, Lock, SquareSplitHorizontal, type LucideIcon } from 'lucide-react-native';
import { Image } from 'expo-image';
import { useEffect, useState } from 'react';
import { Animated, Easing, PixelRatio, Pressable, StyleSheet, Text, View } from 'react-native';
import Svg, { Path } from 'react-native-svg';

import { CAPTION_STYLES } from '../../../src/lib/presets';
import { captionPlace } from '../../../src/lib/project';
import { SPEECH_LANGUAGES } from '../../../src/lib/transcript';
import { mainClips, projectDuration } from '../editor/state';
import { useFrame } from '../editor/panels/CaptionLook';
import { Waveform } from '../editor/panels/Waveform';
import { useEngine } from '../engine';
import { Glass } from '../Glass';
import { backToIntro, chooseWhileListening, inWords, seconds, useIntro, waitingAt, type Handed, type Waiting } from '../intro';
import { sayWhy } from '../Messages';
import { chooseLanguage } from '../models';
import { useAnnounced, useReducedMotion } from '../phone';
import { providerName } from '../ai';
import { useSettings } from '../settings';
import { FIXED_TEXT, color, font, liquidGlass, type } from '../theme';
import type { Project } from '../types';
import { Dashed } from './GhostLayer';
import { COMPOSER, DOCK, PILL, SPLIT, STEM, STEPS, STOP, TILES } from './layout';
import { Arrive, Slide, useBreath, type Rect } from './motion';

const PANEL_TINT = '#1c1c20e6';
const PANEL_SHADOW = '0px 10px 28px #00000099';
const DOCK_TINT = '#1e1e22b3';
const DOCK_SHADOW = '0px 10px 28px #000000a0';

/** What to do now and why, under the preview or beside the small one. */
export function NextMove({ title, why, side, after }: { title: string; why?: string; side?: boolean; after: number }) {
  useAnnounced(why ? `${title}. ${why}` : title);
  return (
    <Arrive key={title} after={after} style={side ? styles.sideMove : styles.move}>
      <Text
        accessibilityRole="header"
        numberOfLines={side ? 2 : 1}
        adjustsFontSizeToFit={!side}
        maxFontSizeMultiplier={FIXED_TEXT}
        style={side ? styles.sideTitle : styles.title}>
        {title}
      </Text>
      {why && (
        <Text
          numberOfLines={side ? 4 : 1}
          adjustsFontSizeToFit={!side}
          maxFontSizeMultiplier={FIXED_TEXT}
          style={side ? styles.sideWhy : styles.why}>
          {why}
        </Text>
      )}
    </Arrive>
  );
}

/** The one tool there is at first, with the playhead running into it. */
export function SplitButton({ onPress }: { onPress: () => void }) {
  const breath = useBreath(true, 1800);
  return (
    <Arrive style={styles.splitPlace}>
      <Stem />
      <Animated.View style={{ transform: [{ scale: breath.interpolate({ inputRange: [0, 1], outputRange: [1.025, 1] }) }] }}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Split"
          accessibilityHint="Cuts the video at the playhead"
          onPress={onPress}
          style={({ pressed }) => [styles.split, pressed && styles.pressed]}>
          <SquareSplitHorizontal size={22} color="#fff" />
          <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.splitLabel}>
            Split
          </Text>
        </Pressable>
      </Animated.View>
    </Arrive>
  );
}

const Stem = () => (
  <Svg width={40} height={STEM + 1} viewBox="0 0 40 19" preserveAspectRatio="none" style={styles.stem}>
    <Path d="M19 0h2v6c0 8 6 12 19 12v1h-40v-1c13 0 19-4 19-12z" fill={color.accentStrong} />
  </Svg>
);

export type DockTool = {
  id: string;
  label: string;
  Icon: LucideIcon;
  /** Its step is open. */
  on?: boolean;
  /** It is the next move. */
  main?: boolean;
  /** Why it cannot act now. */
  why?: string | null;
  onPress: () => void;
};

const MAIN = 132;

/** The dock with as many tools as the person met so far; a new one arrives beside the others, which make room for it. */
export function GrowingDock({ tools, width, foot, locked }: { tools: DockTool[]; width: number; foot: number; locked?: boolean }) {
  const each = tools.length > 3 ? 76 : 78;
  const wide = (tool: DockTool) => (tool.main ? MAIN : each);
  const inside = tools.reduce((sum, tool) => sum + wide(tool), 0) + (locked ? 40 : 0);
  const across = liquidGlass ? inside + 12 : width;
  let left = (across - inside) / 2;
  const row = (
    <View accessibilityRole="toolbar" style={{ width: across, height: DOCK }}>
      {locked && (
        <View accessible accessibilityLabel="Tools are locked while the AI edits" style={[styles.lock, { left }]}>
          <Lock size={18} color={color.fg} />
        </View>
      )}
      {(left += locked ? 40 : 0) > 0 &&
        tools.map((tool, i) => {
          const rect = { left, top: 6, width: wide(tool), height: 50 };
          left += wide(tool);
          return <Tool key={tool.id} tool={tool} rect={rect} order={i} />;
        })}
    </View>
  );
  return liquidGlass ? (
    <Glass radius={DOCK / 2} tint={DOCK_TINT} shadow={DOCK_SHADOW} style={[styles.dock, { bottom: foot }]}>
      {row}
    </Glass>
  ) : (
    <View style={[styles.solidDock, { paddingBottom: foot }]}>{row}</View>
  );
}

function Tool({ tool: { label, Icon, on, main, why, onPress }, rect, order }: { tool: DockTool; rect: Rect; order: number }) {
  const tint = main ? '#fff' : on ? color.accent : why ? color.subtle : color.fg;
  return (
    <Slide base={{ ...rect, left: 0 }} rect={rect} style={[styles.toolPlace, rect, { left: 0 }]}>
      {() => (
        <Arrive order={order} after={main ? 0 : 120} style={styles.fill}>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={label}
            accessibilityHint={why ?? undefined}
            accessibilityState={{ selected: on, disabled: !!why }}
            onPress={() => (why ? sayWhy(why) : onPress())}
            style={({ pressed }) => [styles.tool, on && styles.toolOn, main && styles.toolMain, pressed && styles.pressed]}>
            <Icon size={22} color={tint} />
            <Text
              numberOfLines={1}
              maxFontSizeMultiplier={FIXED_TEXT}
              style={[main ? styles.mainLabel : styles.toolLabel, { color: on ? color.fg : tint }, on && styles.toolLabelOn]}>
              {label}
            </Text>
          </Pressable>
        </Arrive>
      )}
    </Slide>
  );
}

const phoneLanguage = () => Intl.DateTimeFormat().resolvedOptions().locale.slice(0, 2).toLowerCase();

/** The language spoken in the video, which the captions need; until one is chosen it is taken for the phone's, and Nuzky
 * still tells it from the sound. */
export function LanguagePill({ foot }: { foot: number }) {
  const chosen = useSettings((s) => s.speechLanguage);
  const code = chosen === 'auto' ? phoneLanguage() : chosen;
  const name = SPEECH_LANGUAGES.find(([id]) => id === code && id !== 'auto')?.[1];
  const change = () => {
    chooseWhileListening(true);
    chooseLanguage(() => chooseWhileListening(false));
  };
  return (
    <Arrive order={2} style={[styles.over, { bottom: foot }]}>
      <Glass radius={PILL / 2} tint={PANEL_TINT} shadow={PANEL_SHADOW} fill>
        <View style={styles.pill}>
          <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.pillText}>
            {name ? `You speak ${name}` : 'Nuzky hears the language'}
          </Text>
          <Quiet label="Change" name="Change the spoken language" onPress={change} />
        </View>
      </Glass>
    </Arrive>
  );
}

function Quiet({ label, name, onPress }: { label: string; name?: string; onPress: () => void }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={name ?? label}
      onPress={onPress}
      style={({ pressed }) => [styles.quiet, pressed && styles.pressed]}>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.quietLabel}>
        {label}
      </Text>
    </Pressable>
  );
}

/** The whole video as its sound, with the pauses it would lose. */
function Overview({ project, ghosts, width, height }: { project: Project; ghosts: Handed[]; width: number; height: number }) {
  const zoom = width / Math.max(0.1, projectDuration(project) / 1e6);
  const x = (us: number) => (us / 1e6) * zoom;
  return (
    <View style={[styles.overview, { width, height }]}>
      {mainClips(project).map((clip) => (
        <View key={clip.id} style={[styles.overPart, { left: x(clip.startUs) }]}>
          <Waveform project={project} clip={clip} from={0} to={x(clip.durationUs)} height={height} zoom={zoom} bars={color.muted} pulse />
        </View>
      ))}
      {ghosts.map((ghost) => {
        const wide = Math.max(5, x(ghost.endUs - ghost.startUs));
        return (
          <View key={ghost.key} style={[styles.overPart, styles.overPause, { left: x(ghost.startUs), width: wide, height }]}>
            <Dashed width={wide} height={height} radius={3} thick={1.5} dash="3 2.5" />
          </View>
        );
      })}
    </View>
  );
}

/** The request to the AI, written already. */
export function Composer({
  project,
  ghosts,
  text,
  width,
  bottom,
  busy,
  onSend,
}: {
  project: Project;
  ghosts: Handed[];
  text: string;
  width: number;
  bottom: number;
  busy: boolean;
  onSend: () => void;
}) {
  return (
    <Arrive order={1} style={[styles.over, { bottom }]}>
      <Glass radius={28} tint={PANEL_TINT} shadow={PANEL_SHADOW} fill>
        <View style={styles.composer}>
          <Overview project={project} ghosts={ghosts} width={width - 64} height={28} />
          <View style={styles.message}>
            <Text numberOfLines={1} adjustsFontSizeToFit maxFontSizeMultiplier={FIXED_TEXT} style={styles.messageText}>
              {text}
            </Text>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={`Send: ${text}`}
              accessibilityState={{ disabled: busy, busy }}
              disabled={busy}
              onPress={onSend}
              style={({ pressed }) => [styles.send, pressed && styles.pressed, busy && styles.dimmed]}>
              <ArrowUp size={22} color="#fff" />
            </Pressable>
          </View>
        </View>
      </Glass>
    </Arrive>
  );
}

const SHOWN_STEPS = 5;

/** The pauses the AI was given, ticked off as they leave the timeline. It is asked to go from the last one to the first. */
export function Steps({ handed, left }: { handed: Handed[]; left: string[] }) {
  const done = handed.filter((pause) => !left.includes(pause.key)).length;
  const at = handed.findLastIndex((pause) => left.includes(pause.key));
  const from = Math.max(0, Math.min(at - 2, handed.length - SHOWN_STEPS));
  const count = `${done} of ${handed.length} ${handed.length === 1 ? 'pause' : 'pauses'}`;
  const name = providerName(useSettings((s) => s.aiModel));
  useAnnounced(`${name} is editing. ${count}`);
  return (
    <Arrive style={styles.steps}>
      <View style={styles.stepsHead}>
        <Text accessibilityRole="header" numberOfLines={1} adjustsFontSizeToFit maxFontSizeMultiplier={FIXED_TEXT} style={styles.stepsTitle}>
          {name} is editing
        </Text>
        <Text maxFontSizeMultiplier={FIXED_TEXT} style={type.measure}>
          {count}
        </Text>
      </View>
      <View accessible accessibilityLabel={count} style={styles.marks}>
        {handed.slice(from, from + SHOWN_STEPS).map((pause, i) => {
          const gone = !left.includes(pause.key);
          const now = from + i === at;
          return (
            <View key={pause.key} style={styles.mark}>
              {gone ? (
                <View style={styles.markDone}>
                  <Check size={13} color={color.ok} strokeWidth={2.5} />
                </View>
              ) : now ? (
                <Turning />
              ) : (
                <View style={styles.markWaits} />
              )}
              <Text maxFontSizeMultiplier={FIXED_TEXT} style={[type.measure, now && styles.markNow]}>
                {seconds(pause.endUs - pause.startUs)}
              </Text>
            </View>
          );
        })}
      </View>
    </Arrive>
  );
}

function Turning() {
  const still = useReducedMotion();
  const [turn] = useState(() => new Animated.Value(0));
  useEffect(() => {
    if (still) return;
    const loop = Animated.loop(Animated.timing(turn, { toValue: 1, duration: 900, easing: Easing.linear, useNativeDriver: true }));
    loop.start();
    return () => loop.stop();
  }, [turn, still]);
  return (
    <Animated.View
      style={[styles.markTurns, { transform: [{ rotate: turn.interpolate({ inputRange: [0, 1], outputRange: ['0deg', '360deg'] }) }] }]}
    />
  );
}

export function StopBlock({ bottom, stopping, onStop }: { bottom: number; stopping: boolean; onStop: () => void }) {
  return (
    <Arrive order={1} style={[styles.over, styles.stopPlace, { bottom }]}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel="Stop the AI"
        accessibilityHint="Keeps what is already cut"
        accessibilityState={{ disabled: stopping, busy: stopping }}
        disabled={stopping}
        onPress={onStop}
        style={({ pressed }) => [styles.stop, pressed && styles.pressed, stopping && styles.dimmed]}>
        <View style={styles.stopSquare} />
        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.stopLabel}>
          {stopping ? 'Stopping…' : 'Stop'}
        </Text>
      </Pressable>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.stopWords}>
        Stop keeps what is already cut.{'\n'}Undo takes it all back.
      </Text>
    </Arrive>
  );
}

const OFFERED = ['Nuzky', 'Yellow', 'Karaoke', 'Clean'].flatMap((name) => CAPTION_STYLES.filter((preset) => preset.name === name));

/** How much of a karaoke style's name is sung already. */
const SUNG = 4;

/** Four of the caption styles, each named in its own look over the frame under the playhead. */
export function StyleRow({
  project,
  width,
  bottom,
  chosen,
  busy,
  onPick,
}: {
  project: Project;
  width: number;
  bottom: number;
  chosen: string | null;
  busy: boolean;
  onPick: (name: string) => void;
}) {
  const frame = useFrame(project);
  return (
    <View accessibilityRole="radiogroup" accessibilityLabel="Caption style" style={[styles.tiles, { width, bottom }]}>
      {OFFERED.map(({ name, style }, i) => {
        const on = name === (chosen ?? OFFERED[0].name);
        return (
          <Arrive key={name} order={i} after={80} style={styles.tilePlace}>
            <Pressable
              accessibilityRole="radio"
              accessibilityLabel={name}
              accessibilityState={{ selected: on, disabled: busy }}
              disabled={busy}
              onPress={() => onPick(name)}
              style={({ pressed }) => [styles.tile, pressed && styles.pressed]}>
              {frame && <Image source={{ uri: frame }} style={StyleSheet.absoluteFill} contentFit="cover" contentPosition="top" transition={160} />}
              <Text maxFontSizeMultiplier={FIXED_TEXT} style={[styles.tileLabel, { color: style.color }]}>
                {style.highlight ? <Text style={{ color: style.highlight }}>{name.slice(0, SUNG)}</Text> : null}
                {style.highlight ? name.slice(SUNG) : name}
              </Text>
              <View pointerEvents="none" style={[styles.tileEdge, on && styles.tileEdgeOn]} />
            </Pressable>
          </Arrive>
        );
      })}
    </View>
  );
}

/** How far what the captions wait for is, with what can be done about it. */
export function ComingRow({ label, value, action }: { label: string; value: number | null; action?: { label: string; run: () => void } }) {
  return (
    <View style={styles.coming}>
      <View style={styles.comingHead}>
        <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.comingLabel}>
          {label}
        </Text>
        {action && <Quiet label={action.label} onPress={action.run} />}
      </View>
      {value !== null && (
        <View accessibilityRole="progressbar" accessibilityValue={{ now: Math.round(value * 100), min: 0, max: 100 }} style={styles.track}>
          <View style={[styles.bar, { width: `${Math.min(1, Math.max(0, value)) * 100}%` }]} />
        </View>
      )}
    </View>
  );
}

const SHOW_MS = 200;
const HIDE_MS = 160;

/**
 * The caption that waits, on the picture where it will be: drawn by the engine, so it has the same lines, place and size as
 * the real one it turns into. It hides while the playhead travels and shows where that comes to rest.
 */
export function CaptionOnVideo({ project, video, coming }: { project: Project; video: Rect; coming: boolean }) {
  const words = useIntro((s) => !!s.words?.length);
  const preset = useIntro((s) => s.chosen) ?? OFFERED[0].name;
  const drawn = useIntro((s) => s.drawn);
  const made = useIntro((s) => s.held === 'captions');
  const rests = useEngine((s) => !s.scrubbing && !s.transport.playing);
  const tUs = useEngine((s) => (s.scrubbing || s.transport.playing ? null : s.transport.tUs));
  const [caption, setCaption] = useState<Waiting | null>(null);
  const [opacity] = useState(() => new Animated.Value(0));
  const px = PixelRatio.getPixelSizeForLayoutSize(video.width);
  const asks = words && !coming && !made && tUs !== null;
  useEffect(() => {
    if (!asks) return;
    let live = true;
    waitingAt(preset, tUs, px).then((found) => live && setCaption(found));
    return () => {
      live = false;
    };
  }, [asks, preset, tUs, px]);
  const here = !!caption && tUs !== null && caption.startUs <= tUs && tUs < caption.endUs;
  const shown = made ? !drawn : rests && here;
  useEffect(() => {
    Animated.timing(opacity, { toValue: shown ? 1 : 0, duration: shown ? SHOW_MS : HIDE_MS, useNativeDriver: true }).start();
  }, [shown, opacity]);
  if (coming) {
    const [width, height] = [video.width * 0.83, Math.min(video.width * 0.3, video.height * 0.3)];
    const top = (0.5 + captionPlace(project.canvas).y) * video.height - height / 2;
    return (
      <View pointerEvents="none" style={[styles.caption, { left: (video.width - width) / 2, top, width, height }]}>
        <Dashed width={width} height={height} radius={7} thick={1.5} />
      </View>
    );
  }
  if (!caption) return null;
  const [width, height] = [caption.width * video.width, caption.height * video.height];
  const place = { left: (0.5 + caption.x) * video.width - width / 2, top: (0.5 + caption.y) * video.height - height / 2, width, height };
  return (
    <Animated.View
      pointerEvents="none"
      accessible
      accessibilityLabel={`Caption waiting: ${caption.text}`}
      style={[styles.caption, styles.captionDark, place, { opacity }]}>
      <Image source={{ uri: `file://${caption.path}` }} style={[StyleSheet.absoluteFill, styles.captionWords]} contentFit="fill" />
      <Dashed width={width} height={height} radius={7} thick={1.5} />
    </Animated.View>
  );
}

/** After Skip: what stays, and the way back. */
export function SkippedToast({ kept, bottom }: { kept: boolean; bottom: number }) {
  useAnnounced('Intro skipped. Back to intro is over the tools.');
  return (
    <Arrive style={[styles.over, { bottom }]}>
      <Glass radius={PILL / 2} tint={PANEL_TINT} shadow={PANEL_SHADOW} fill>
        <View style={[styles.pill, styles.toast]}>
          <View style={styles.toastWords}>
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.toastTitle}>
              Intro skipped
            </Text>
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={type.muted}>
              {kept ? 'Your cut is still here.' : 'Your video is ready to edit.'}
            </Text>
          </View>
          <Quiet label="Back to intro" onPress={backToIntro} />
        </View>
      </Glass>
    </Arrive>
  );
}

export const others = (n: number, first: string) => (n === 1 ? `${first} the last one` : `${first} the other ${inWords(n)}`);

const styles = StyleSheet.create({
  fill: { flex: 1 },
  dimmed: { opacity: 0.4 },
  pressed: { filter: [{ brightness: 0.9 }] },
  over: { position: 'absolute', left: 16, right: 16 },
  move: { alignItems: 'center', gap: 3, marginTop: 12 },
  title: { color: color.fg, fontFamily: font.bold, fontSize: 22, lineHeight: 27, letterSpacing: -0.3 },
  why: { color: color.muted, fontFamily: font.regular, fontSize: 14, lineHeight: 17 },
  sideMove: { gap: 8 },
  sideTitle: { color: color.fg, fontFamily: font.bold, fontSize: 26, lineHeight: 29, letterSpacing: -0.9 },
  sideWhy: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  splitPlace: { alignItems: 'center' },
  stem: { marginBottom: -1 },
  split: {
    width: 200,
    height: SPLIT,
    borderRadius: SPLIT / 2,
    backgroundColor: color.accentStrong,
    flexDirection: 'row',
    gap: 10,
    alignItems: 'center',
    justifyContent: 'center',
  },
  splitLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 17 },
  dock: { position: 'absolute', alignSelf: 'center' },
  solidDock: {
    position: 'absolute',
    left: 0,
    right: 0,
    bottom: 0,
    backgroundColor: color.panel,
    borderTopWidth: 1,
    borderTopColor: color.hairline,
  },
  lock: { position: 'absolute', top: 6, width: 40, height: 50, alignItems: 'center', justifyContent: 'center' },
  toolPlace: { position: 'absolute' },
  tool: { flex: 1, borderRadius: 25, alignItems: 'center', justifyContent: 'center', gap: 4 },
  toolOn: { backgroundColor: color.accentTint },
  toolMain: { flexDirection: 'row', gap: 9, marginLeft: 4, backgroundColor: color.accentStrong },
  toolLabel: { fontFamily: font.medium, fontSize: 11 },
  toolLabelOn: { fontFamily: font.semibold },
  mainLabel: { fontFamily: font.semibold, fontSize: 16 },
  pill: {
    height: PILL,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: 12,
    paddingLeft: 20,
    paddingRight: 10,
  },
  pillText: { flexShrink: 1, color: color.fg, fontFamily: font.medium, fontSize: 16 },
  quiet: { height: 44, borderRadius: 22, paddingHorizontal: 16, justifyContent: 'center', backgroundColor: '#ffffff14' },
  quietLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
  overview: { borderRadius: 6, overflow: 'hidden', backgroundColor: '#ffffff0f' },
  overPart: { position: 'absolute', top: 0 },
  overPause: { backgroundColor: color.bg, borderRadius: 3 },
  composer: { height: COMPOSER, paddingTop: 12, paddingHorizontal: 16 },
  message: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12, marginTop: 5, marginRight: -11 },
  messageText: { flexShrink: 1, color: color.fg, fontFamily: font.medium, fontSize: 16 },
  send: { width: 44, height: 44, borderRadius: 22, backgroundColor: color.accentStrong, alignItems: 'center', justifyContent: 'center' },
  steps: {
    height: STEPS,
    marginTop: 6,
    borderRadius: 16,
    paddingHorizontal: 14,
    gap: 8,
    justifyContent: 'center',
    backgroundColor: '#ffffff0a',
  },
  stepsHead: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 8 },
  stepsTitle: { flexShrink: 1, color: color.fg, fontFamily: font.bold, fontSize: 20, letterSpacing: -0.3 },
  marks: { flexDirection: 'row', justifyContent: 'space-between' },
  mark: { alignItems: 'center', gap: 4 },
  markDone: { width: 20, height: 20, borderRadius: 10, backgroundColor: '#30d15826', alignItems: 'center', justifyContent: 'center' },
  markWaits: { width: 20, height: 20, borderRadius: 10, borderWidth: 1.5, borderColor: '#ffffff33' },
  markTurns: { width: 20, height: 20, borderRadius: 10, borderWidth: 2, borderColor: color.accent, borderRightColor: 'transparent' },
  markNow: { color: color.fg, fontFamily: font.monoSemibold },
  stopPlace: { alignItems: 'center', gap: 8 },
  stop: {
    width: 200,
    height: STOP,
    borderRadius: STOP / 2,
    backgroundColor: '#ffffff',
    flexDirection: 'row',
    gap: 10,
    alignItems: 'center',
    justifyContent: 'center',
  },
  stopSquare: { width: 18, height: 18, borderRadius: 4, backgroundColor: '#000' },
  stopLabel: { color: '#000', fontFamily: font.semibold, fontSize: 20 },
  stopWords: { color: color.muted, fontFamily: font.regular, fontSize: 14, lineHeight: 17, textAlign: 'center' },
  tiles: { position: 'absolute', left: 16, height: TILES, flexDirection: 'row', gap: 8 },
  tilePlace: { flex: 1 },
  tile: {
    flex: 1,
    borderRadius: 12,
    overflow: 'hidden',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'flex-end',
    paddingBottom: 9,
  },
  tileEdge: { ...StyleSheet.absoluteFill, borderRadius: 12, borderWidth: 1, borderColor: '#ffffff1a' },
  tileEdgeOn: { borderWidth: 2, borderColor: color.accent },
  tileLabel: {
    fontFamily: font.semibold,
    fontSize: 14,
    textShadowColor: '#000000e0',
    textShadowOffset: { width: 0, height: 1 },
    textShadowRadius: 4,
  },
  coming: { height: 68, gap: 8 },
  comingHead: { height: 44, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  comingLabel: { flexShrink: 1, color: color.fg, fontFamily: font.semibold, fontSize: 15, fontVariant: ['tabular-nums'] },
  track: { height: 4, borderRadius: 2, backgroundColor: color.raised, overflow: 'hidden' },
  bar: { height: 4, borderRadius: 2, backgroundColor: color.accent },
  caption: { position: 'absolute' },
  captionDark: { backgroundColor: '#00000059', borderRadius: 7 },
  captionWords: { opacity: 0.85 },
  toast: { paddingLeft: 22 },
  toastWords: { flexShrink: 1, gap: 1 },
  toastTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
});
