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
  CopyCheck,
  Droplet,
  Moon,
  RotateCw,
  Sun,
  ZoomIn,
  ZoomOut,
  type LucideIcon,
} from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { edit, message, useEngine } from '../../engine';
import { color, font, time } from '../../theme';
import type { Clip, Project } from '../../types';
import { SideRow } from '../parts';
import { mainClips, useEditor, useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { Slider } from './Slider';

type Kind = NonNullable<Clip['transitionIn']>['kind'];

/** Every transition the engine draws, in the design's order first. */
export const TRANSITIONS: { kind: Kind; label: string; Icon: LucideIcon }[] = [
  { kind: 'dissolve', label: 'Dissolve', Icon: Blend },
  { kind: 'slideLeft', label: 'Slide left', Icon: ArrowLeft },
  { kind: 'zoomIn', label: 'Zoom in', Icon: ZoomIn },
  { kind: 'fadeWhite', label: 'Flash', Icon: Sun },
  { kind: 'fadeBlack', label: 'Fade to black', Icon: Moon },
  { kind: 'slideRight', label: 'Slide right', Icon: ArrowRight },
  { kind: 'slideUp', label: 'Slide up', Icon: ArrowUp },
  { kind: 'slideDown', label: 'Slide down', Icon: ArrowDown },
  { kind: 'zoomOut', label: 'Zoom out', Icon: ZoomOut },
  { kind: 'wipeLeft', label: 'Wipe left', Icon: ChevronsLeft },
  { kind: 'wipeRight', label: 'Wipe right', Icon: ChevronsRight },
  { kind: 'wipeUp', label: 'Wipe up', Icon: ChevronsUp },
  { kind: 'wipeDown', label: 'Wipe down', Icon: ChevronsDown },
  { kind: 'spin', label: 'Spin', Icon: RotateCw },
  { kind: 'blur', label: 'Blur', Icon: Droplet },
];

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
  const savedUs = Math.min(transition?.durationUs ?? DEFAULT_US, maxUs);
  const [durationUs, setDurationUs] = useState(savedUs);
  useEffect(() => setDurationUs(savedUs), [savedUs, cut]);
  if (i <= 0) return null;
  const clipId = clips[i].id;
  const run = (cmds: object[]) => {
    if (lock) return useEngine.setState({ error: lock });
    edit(cmds).catch((e) => useEngine.setState({ error: message(e) }));
  };
  const choose = (kind: Kind | null) => run([{ type: 'setTransition', clipId, transition: kind ? { kind, durationUs } : null }]);
  const applyAll = () =>
    run(
      clips.slice(1).map((c, k) => ({
        type: 'setTransition',
        clipId: c.id,
        transition: transition ? { kind: transition.kind, durationUs: Math.min(durationUs, longest(clips, k + 1)) } : null,
      })),
    );
  const span = maxUs - MIN_US;
  const tiles: { kind: Kind | null; label: string; Icon: LucideIcon }[] = [{ kind: null, label: 'None', Icon: Ban }, ...TRANSITIONS];
  const columns = tiles.filter((_, k) => k % 2 === 0).map((_, k) => tiles.slice(k * 2, k * 2 + 2));

  return (
    <ToolPanel title="Transition" detail={`Cut at ${time(clips[i].startUs, true)}`} dock>
      <SideRow>
        {(reveal) =>
          columns.map((column) => (
            <View
              key={column[0].label}
              onLayout={column.some((t) => t.kind === (transition?.kind ?? null)) ? reveal : undefined}
              style={styles.column}>
              {column.map(({ kind, label, Icon }) => {
                const on = (transition?.kind ?? null) === kind;
                return (
                  <Pressable
                    key={label}
                    accessibilityRole="radio"
                    accessibilityLabel={label}
                    accessibilityState={{ selected: on, disabled: !!lock }}
                    onPress={() => !on && choose(kind)}
                    style={[styles.option, lock && styles.off]}>
                    <View style={[styles.tile, on && styles.tileOn]}>
                      <Icon size={20} color={on ? color.accent : color.fg} />
                    </View>
                    <Text numberOfLines={1} style={[styles.label, on && styles.labelOn]}>
                      {label}
                    </Text>
                  </Pressable>
                );
              })}
            </View>
          ))
        }
      </SideRow>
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
              if (transition && us !== transition.durationUs)
                run([{ type: 'setTransition', clipId, transition: { ...transition, durationUs: us } }]);
            }}
          />
        </View>
        <Text style={styles.value}>{(durationUs / 1e6).toFixed(1)} s</Text>
      </View>
      <Pressable accessibilityRole="button" onPress={applyAll} style={[styles.all, lock && styles.off]}>
        <CopyCheck size={16} color={color.fg} />
        <Text style={styles.allLabel}>Apply to all cuts</Text>
      </Pressable>
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  column: { gap: 12 },
  option: { width: 88, alignItems: 'center', gap: 6 },
  tile: {
    alignSelf: 'stretch',
    height: 56,
    borderRadius: 10,
    borderWidth: 2,
    borderColor: 'transparent',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  tileOn: { backgroundColor: '#2997ff26', borderColor: color.accent },
  label: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  labelOn: { color: color.fg },
  off: { opacity: 0.4 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  rowLabel: { width: 80, color: color.fg, fontFamily: font.regular, fontSize: 13 },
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
