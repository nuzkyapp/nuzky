import { ChevronsLeftRight, SquareSplitHorizontal } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { PanResponder, Pressable, StyleSheet, Text, View } from 'react-native';
import { create } from 'zustand';

import { isGraded } from '../../../src/lib/looks';
import { call } from '../engine';
import { sayWhy } from '../Messages';
import { FIXED_TEXT, color, font } from '../theme';
import type { Project } from '../types';

/**
 * How the preview compares the picture before and after its colour. `open` while a panel that changes colour is, when a
 * finger held on the preview shows the picture before; `split` is the line's place from the left, 0 to 1, or null without it.
 */
const useCompare = create<{ open: boolean; split: number | null }>(() => ({ open: false, split: null }));

export const useComparing = () => useCompare((s) => s.open);

/** Lets the preview compare for as long as the panel that calls it is open. */
export function useCompareWhileOpen() {
  useEffect(() => {
    useCompare.setState({ open: true });
    return () => useCompare.setState({ open: false, split: null });
  }, []);
}

let wanted: { split: number | null } | null = null;
let sending = false;

/** Splits the preview there; of several places asked for quickly only the last is drawn. */
async function splitPreview(split: number | null) {
  wanted = { split };
  if (sending) return;
  sending = true;
  while (wanted) {
    const next = wanted;
    wanted = null;
    await call('compare', next).catch(() => {});
  }
  sending = false;
}

const clamp = (v: number) => Math.min(1, Math.max(0, v));
/** How long a finger rests on the preview before it shows the picture before, so a tap flashes nothing. */
const HOLD_MS = 120;
/** How far beside the line a finger still takes it. */
const REACH = 24;
const STEP = 0.05;
/** A chip hides once its side of the line is narrower than this share of the picture. */
const CHIP_ROOM = 0.2;

type Frame = { top: number; left: number; width: number; height: number };

/**
 * Over the video while a colour panel is open: a finger held on it shows the picture without its log profile, LUT, filter
 * and adjustments until it lifts, and the line, once it is on, is dragged between before at its left and after at its
 * right. The engine draws both sides, so each is what the export would give. It changes nothing in the project.
 */
export function Compare({ project, frame }: { project: Project; frame: Frame }) {
  const split = useCompare((s) => s.split);
  const [held, setHeld] = useState(false);
  const graded = isGraded(project);
  const shown = !graded ? null : held ? 1 : split;
  useEffect(() => void splitPreview(shown), [shown]);
  useEffect(() => () => void splitPreview(null), []);

  const now = useRef({ width: frame.width, split, graded });
  now.current = { width: frame.width, split, graded };
  const line = useRef<number | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const letGo = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = line.current = null;
    setHeld(false);
  };
  useEffect(() => letGo, []);
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => now.current.graded,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e) => {
        const { width, split } = now.current;
        if (split !== null && Math.abs(e.nativeEvent.locationX - split * width) <= REACH) line.current = split;
        else timer.current = setTimeout(() => setHeld(true), HOLD_MS);
      },
      onPanResponderMove: (_, g) => {
        if (line.current !== null) useCompare.setState({ split: clamp(line.current + g.dx / Math.max(1, now.current.width)) });
      },
      onPanResponderRelease: letGo,
      onPanResponderTerminate: letGo,
    }),
  ).current;

  const x = Math.round((shown ?? 0) * frame.width);
  const dragged = shown !== null && !held;
  return (
    <View style={[styles.area, frame]} {...responder.panHandlers}>
      {shown !== null && shown > CHIP_ROOM && <Chip label="Before" side="left" />}
      {dragged && shown < 1 - CHIP_ROOM && <Chip label="After" side="right" />}
      {dragged && (
        <>
          <View pointerEvents="none" style={[styles.line, { left: x - 1 }]} />
          <View
            pointerEvents="none"
            accessible
            accessibilityRole="adjustable"
            accessibilityLabel="Before and after divider"
            accessibilityValue={{ text: `${Math.round(shown * 100)} % before` }}
            accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }]}
            onAccessibilityAction={(e) =>
              useCompare.setState({ split: clamp(shown + (e.nativeEvent.actionName === 'increment' ? STEP : -STEP)) })
            }
            style={[styles.handle, { left: x - HANDLE / 2, top: (frame.height - HANDLE) / 2 }]}>
            <ChevronsLeftRight size={16} color="#000" />
          </View>
        </>
      )}
    </View>
  );
}

function Chip({ label, side }: { label: string; side: 'left' | 'right' }) {
  return (
    <View pointerEvents="none" style={[styles.chip, { [side]: 8 }]}>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.chipLabel}>
        {label}
      </Text>
    </View>
  );
}

/** Puts the line between before and after on the preview, or takes it off; it works while the AI edits. */
export function CompareButton({ project }: { project: Project }) {
  const on = useCompare((s) => s.split !== null);
  const why = isGraded(project) ? null : 'Nothing to compare yet: no clip has a filter, a LUT or adjustments.';
  const press = () => {
    if (why) return sayWhy(why);
    useCompare.setState({ split: on ? null : 0.5 });
  };
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel="Compare before and after"
      accessibilityHint={why ?? undefined}
      accessibilityState={{ selected: on, disabled: !!why }}
      hitSlop={7}
      onPress={press}
      style={[styles.button, on && styles.buttonOn, !!why && styles.off]}>
      <SquareSplitHorizontal size={16} color={on ? color.accent : color.fg} />
    </Pressable>
  );
}

const HANDLE = 32;

const styles = StyleSheet.create({
  area: { position: 'absolute', overflow: 'hidden' },
  line: { position: 'absolute', top: 0, bottom: 0, width: 2, backgroundColor: color.fg, boxShadow: '0px 0px 0px 1px #00000066' },
  handle: {
    position: 'absolute',
    width: HANDLE,
    height: HANDLE,
    borderRadius: HANDLE / 2,
    backgroundColor: color.fg,
    alignItems: 'center',
    justifyContent: 'center',
    boxShadow: '0px 1px 3px #00000066',
  },
  chip: { position: 'absolute', top: 8, borderRadius: 6, paddingHorizontal: 6, paddingVertical: 2, backgroundColor: '#00000099' },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
  button: { width: 30, height: 30, borderRadius: 15, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  buttonOn: { backgroundColor: color.accentTint },
  off: { opacity: 0.4 },
});
