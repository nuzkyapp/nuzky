import { useEffect, useReducer, useRef, useState, type ReactNode } from 'react';
import { Animated, Easing, StyleSheet, View } from 'react-native';

import { useReducedMotion } from '../../phone';
import type { Clip } from '../../types';

/** How long the first gap takes to close, and how much longer each one after it, so many close like a zip. */
export const CLOSE_MS = 320;
const NEXT_MS = 70;
const LONGEST_MS = 900;
/** How long the track as it was stays under the one a cut made, until the pictures of that one are drawn. */
export const SETTLE_MS = 90;
const EASE = Easing.bezier(0.32, 0.72, 0, 1);
/** A clip that moved by less did not move for a cut. */
const MOVED_US = 20_000;

/** Where on `clips` the moment of the file that `clip` starts with stood. */
function placeOf(clips: Clip[], clip: Clip) {
  const { content } = clip;
  if (content.type !== 'media') return null;
  for (const { content: c, startUs, durationUs } of clips) {
    if (c.type !== 'media' || c.assetId !== content.assetId || c.speed !== content.speed || c.speed <= 0) continue;
    const at = (content.sourceInUs - c.sourceInUs) / c.speed;
    if (at >= -1 && at < durationUs) return startUs + at;
  }
  return null;
}

/** Names a clip where it stands and with what it shows, so one that a cut changed or moved is drawn as a new one. */
export const keyOf = ({ id, startUs, durationUs, content }: Clip) =>
  `${id} ${startUs} ${durationUs} ${content.type === 'media' ? content.sourceInUs : ''}`;

/** A track a cut has just changed: what it was, how far each clip stood from where it is now, and the parts cut out of it. */
export type Change = {
  was: Clip[];
  shifts: Map<string, { byUs: number; order: number }>;
  gaps: { fromUs: number; toUs: number }[];
};

function changeOf(was: Clip[], clips: Clip[]): Change {
  const shifts: Change['shifts'] = new Map();
  const gaps: Change['gaps'] = [];
  let endUs = 0;
  for (const clip of clips) {
    const from = placeOf(was, clip);
    if (from === null) continue;
    if (Math.abs(from - clip.startUs) > MOVED_US) shifts.set(clip.id, { byUs: from - clip.startUs, order: shifts.size });
    if (from - endUs > MOVED_US) gaps.push({ fromUs: endUs, toUs: from });
    endUs = from + clip.durationUs;
  }
  return { was, shifts, gaps };
}

/** What the last cut changed, for as long as the pictures after it take to draw; null otherwise and unless `on`. */
export function useChange(clips: Clip[], on: boolean): Change | null {
  const before = useRef(clips);
  const change = useRef<Change | null>(null);
  const [, redraw] = useReducer((n: number) => n + 1, 0);
  if (before.current !== clips) {
    change.current = on ? changeOf(before.current, clips) : null;
    before.current = clips;
  }
  useEffect(() => {
    if (!change.current) return;
    const settled = setTimeout(() => {
      change.current = null;
      redraw();
    }, SETTLE_MS);
    return () => clearTimeout(settled);
  }, [clips]);
  return change.current;
}

/**
 * A clip that a cut moved, drawn first where it stood, over the track as it was, and then sliding to its place with its
 * pictures and sound as one. It is a new view each time (`keyOf`), so its first frame has the old place already.
 */
export function Closing({ clip, zoom, change, children }: { clip: Clip; zoom: number; change: Change | null; children: ReactNode }) {
  const still = useReducedMotion();
  const [shift] = useState(() => (still ? undefined : change?.shifts.get(clip.id)));
  const [translateX] = useState(() => new Animated.Value(shift ? (shift.byUs / 1e6) * zoom : 0));
  useEffect(() => {
    if (!shift) return;
    const duration = Math.min(LONGEST_MS, CLOSE_MS + shift.order * NEXT_MS);
    Animated.timing(translateX, { toValue: 0, duration, delay: SETTLE_MS, easing: EASE, useNativeDriver: true }).start();
  }, [shift, translateX]);
  return (
    <Animated.View pointerEvents="box-none" style={[StyleSheet.absoluteFill, { transform: [{ translateX }] }]}>
      {children}
    </Animated.View>
  );
}

/** Hides what was cut out of the track as it was. */
export function Gaps({ change, x, color }: { change: Change; x: (us: number) => number; color: string }) {
  return change.gaps.map(({ fromUs, toUs }) => (
    <View key={fromUs} pointerEvents="none" style={[styles.gap, { left: x(fromUs), width: x(toUs) - x(fromUs), backgroundColor: color }]} />
  ));
}

const styles = StyleSheet.create({ gap: { position: 'absolute', top: 0, bottom: 0 } });
