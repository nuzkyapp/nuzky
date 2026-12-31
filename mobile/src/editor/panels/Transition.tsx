import {
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  Ban,
  Blend,
  ChevronsDown,
  ChevronsLeft,
  ChevronsRight,
  ChevronsUp,
  Circle,
  CircleChevronDown,
  CircleChevronUp,
  CopyCheck,
  Droplet,
  FastForward,
  Flame,
  Focus,
  Grid3x3,
  Moon,
  Rewind,
  RotateCw,
  Sun,
  UnfoldHorizontal,
  Zap,
  ZoomIn,
  ZoomOut,
  type LucideIcon,
} from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { transitionScene } from '../../../../src/lib/tileScenes';
import { applyToAllBlocker, cutsToMatch, onAllCuts, transitionLabel, transitionName } from '../../../../src/lib/transitions';
import type { TransitionKind } from '../../../../src/lib/types';
import { edit, message, useEngine } from '../../engine';
import { sayDone, sayWhy } from '../../Messages';
import { color, font, time } from '../../theme';
import type { Clip, Project } from '../../types';
import { mainClips, useEditor, useLock } from '../state';
import { TileRow, type Tile } from '../Tiles';
import { ToolPanel } from '../ToolPanel';
import { Slider } from './Slider';

/** Every transition the engine draws, in the design's order first. */
const ICONS: Record<TransitionKind, LucideIcon> = {
  dissolve: Blend,
  slideLeft: ArrowLeft,
  zoomIn: ZoomIn,
  fadeWhite: Sun,
  fadeBlack: Moon,
  slideRight: ArrowRight,
  slideUp: ArrowUp,
  slideDown: ArrowDown,
  zoomOut: ZoomOut,
  wipeLeft: ChevronsLeft,
  wipeRight: ChevronsRight,
  wipeUp: ChevronsUp,
  wipeDown: ChevronsDown,
  spin: RotateCw,
  blur: Droplet,
  circle: Circle,
  split: UnfoldHorizontal,
  crossZoom: Focus,
  whipLeft: Rewind,
  whipRight: FastForward,
  glitch: Zap,
  whipUp: CircleChevronUp,
  whipDown: CircleChevronDown,
  mosaic: Grid3x3,
  filmBurn: Flame,
};
export const TRANSITIONS = (Object.keys(ICONS) as TransitionKind[]).map((kind) => ({
  kind,
  label: transitionName(kind),
  Icon: ICONS[kind],
}));

const DEFAULT_US = 500_000;
const [MIN_US, MAX_US, STEP_US] = [100_000, 2_000_000, 100_000];

/** The longest transition a cut takes: 2 s, and no longer than the shorter clip beside it. */
const longest = (clips: Clip[], i: number) => Math.max(MIN_US, Math.min(MAX_US, clips[i - 1].durationUs, clips[i].durationUs));
const roundUs = (us: number) => Math.round(us / STEP_US) * STEP_US;

export function TransitionTool({ project }: { project: Project }) {
  const lock = useLock();
  const cut = useEditor((s) => s.cut);
  const clips = mainClips(project);
  const i = clips.findIndex((c) => c.id === cut);
  const transition = i > 0 ? clips[i].transitionIn : null;
  const maxUs = i > 0 ? longest(clips, i) : MAX_US;
  const [nextUs, setNextUs] = useState(DEFAULT_US);
  const savedUs = Math.min(transition?.durationUs ?? nextUs, maxUs);
  const [durationUs, setDurationUs] = useState(savedUs);
  useEffect(() => setDurationUs(savedUs), [savedUs, cut]);
  if (i <= 0) return null;
  const clipId = clips[i].id;
  const run = (cmds: object[]) => {
    if (lock) return sayWhy(lock);
    edit(cmds).catch((e) => useEngine.setState({ error: message(e) }));
  };
  const choose = (kind: TransitionKind | null) => run([{ type: 'setTransition', clipId, transition: kind ? { kind, durationUs } : null }]);
  const blocker = applyToAllBlocker(project, clipId);
  const applyAll = () => {
    const why = lock ?? blocker;
    if (why) return sayWhy(why);
    const { transition, cuts } = cutsToMatch(project, clipId);
    if (!transition) return;
    edit(cuts.map((c) => ({ type: 'setTransition', clipId: c.clipId, transition })))
      .then((done) => sayDone(onAllCuts(project, transition), done))
      .catch((e) => useEngine.setState({ error: message(e) }));
  };
  const span = maxUs - MIN_US;
  const tiles = [{ kind: null, label: 'None', Icon: Ban }, ...TRANSITIONS].map(({ kind, label, Icon }): Tile => {
    const on = !transition?.look && (transition?.kind ?? null) === kind;
    return {
      id: label,
      label,
      Icon,
      on,
      why: lock,
      onPress: () => !on && choose(kind),
      scene: kind ? transitionScene(clipId, clips[i].startUs, kind, savedUs) : undefined,
    };
  });

  return (
    <ToolPanel title="Transition" detail={`Cut at ${time(clips[i].startUs, true)}${transition?.look ? `, ${transitionLabel(transition)}` : ''}`} dock>
      <TileRow label="Transition" project={project} tiles={tiles} frames />
      <View style={styles.row}>
        <Text style={styles.rowLabel}>Duration</Text>
        <View style={styles.slider}>
          <Slider
            label="Duration"
            knob={22}
            text={`${(durationUs / 1e6).toFixed(1)} s`}
            step={span > 0 ? Math.max(STEP_US / span, 0.05) : undefined}
            value={span > 0 ? (durationUs - MIN_US) / span : 1}
            disabled={!!lock || span <= 0}
            onChange={(v) => setDurationUs(roundUs(MIN_US + v * span))}
            onDone={(v) => {
              const us = roundUs(MIN_US + v * span);
              if (!transition) setNextUs(us);
              else if (us !== transition.durationUs)
                run([{ type: 'setTransition', clipId, transition: { ...transition, durationUs: us } }]);
            }}
          />
        </View>
        <Text style={styles.value}>{(durationUs / 1e6).toFixed(1)} s</Text>
      </View>
      <Pressable
        accessibilityRole="button"
        accessibilityHint={lock ?? blocker ?? undefined}
        accessibilityState={{ disabled: !!(lock ?? blocker) }}
        onPress={applyAll}
        style={[styles.all, !!(lock ?? blocker) && styles.off]}>
        <CopyCheck size={16} color={color.fg} />
        <Text style={styles.allLabel}>Apply to all cuts</Text>
      </Pressable>
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  off: { opacity: 0.4 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  rowLabel: { width: 80, color: color.muted, fontFamily: font.regular, fontSize: 13 },
  slider: { flex: 1 },
  value: { width: 48, textAlign: 'right', color: color.muted, fontFamily: font.regular, fontSize: 12 },
  all: {
    height: 42,
    borderRadius: 12,
    backgroundColor: color.raised,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    gap: 6,
  },
  allLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
});
