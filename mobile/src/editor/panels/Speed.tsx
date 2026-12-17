import * as Haptics from 'expo-haptics';
import { useEffect, useRef, useState } from 'react';
import { PanResponder, StyleSheet, Text, View } from 'react-native';

import { edit, message, useEngine } from '../../engine';
import { color, font } from '../../theme';
import type { Project } from '../../types';
import { Toggle } from '../../ui';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';

const [MIN, MAX] = [0.1, 10];
const [LOG_MIN, LOG_MAX] = [Math.log2(MIN), Math.log2(MAX)];
/** How many octaves of the range the dial shows at once. */
const SHOWN = 4;
const HOME = -2;
const PRESETS = [0.5, 1, 1.5, 2, 3];
const STEPS = [0.1, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 3, 4, 6, 8, 10];
const SNAP_PT = 6;
const EDGE_PT = 14;
const SCROLL_PER_FRAME = 0.04;
const BUBBLE = 50;
const LABEL = 44;

const clampLow = (lo: number) => Math.min(LOG_MAX - SHOWN, Math.max(LOG_MIN, lo));
/** The window that shows `speed`: 0.25× to 4× when it fits there, otherwise the nearest one that has it. */
const windowFor = (speed: number) => {
  const at = Math.log2(speed);
  return at >= HOME && at <= HOME + SHOWN ? HOME : clampLow(at - SHOWN / 2);
};
const rounded = (speed: number) => {
  const step = speed >= 4 ? 0.1 : 0.05;
  return Math.min(MAX, Math.max(MIN, Math.round(speed / step) * step));
};
const times = (speed: number) => `${speed.toFixed(3).replace(/\.?0+$/, '')}×`;
const seconds = (us: number) => `${(us / 1e6).toFixed(1)} s`;

export function SpeedPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const content = item.clip.content.type === 'media' ? item.clip.content : null;
  const saved = content?.speed ?? 1;
  const [speed, setSpeed] = useState(saved);
  useEffect(() => setSpeed(saved), [saved, item.clip.id]);
  if (!content) return null;
  const sourceUs = item.clip.durationUs * saved;
  const hasSound = project.assets.find((a) => a.id === content.assetId)?.hasAudio;
  const run = (cmd: object) =>
    edit([{ type: 'updateClip', clipId: item.clip.id, ...cmd }]).catch((e) => useEngine.setState({ error: message(e) }));

  return (
    <ToolPanel title="Speed" mono detail={speed === 1 ? seconds(sourceUs) : `${seconds(sourceUs)} → ${seconds(sourceUs / speed)}`}>
      <SpeedDial
        key={item.clip.id}
        value={speed}
        lock={lock}
        onChange={setSpeed}
        onDone={(next) => (next !== saved ? run({ speed: next }) : setSpeed(saved))}
      />
      {hasSound && saved !== 1 && !content.reverse && (
        <View style={styles.row}>
          <Text style={styles.label}>Keep pitch</Text>
          <Toggle label="Keep pitch" value={content.keepPitch ?? false} disabled={!!lock} onChange={(on) => run({ keepPitch: on })} />
        </View>
      )}
    </ToolPanel>
  );
}

/**
 * A ruler of speeds on a log scale, an octave between long ticks, that shows four octaves of 0.1× to 10× at once and
 * slides on while the finger holds it at an end. It snaps to the presets; one drag is one edit.
 */
function SpeedDial({
  value,
  lock,
  onChange,
  onDone,
}: {
  value: number;
  lock: string | null;
  onChange: (speed: number) => void;
  onDone: (speed: number) => void;
}) {
  const [width, setWidth] = useState(0);
  const [low, setLow] = useState(() => windowFor(value));
  const live = useRef({ width, low, value, lock, onChange, onDone });
  live.current = { width, low, value, lock, onChange, onDone };
  const drag = useRef({ x0: 0, x: 0, active: false, timer: null as ReturnType<typeof setInterval> | null, last: value });

  useEffect(() => {
    const at = Math.log2(value);
    if (!drag.current.active && (at < low || at > low + SHOWN)) setLow(windowFor(value));
  }, [value, low]);
  useEffect(() => () => void (drag.current.timer && clearInterval(drag.current.timer)), []);

  const perOctave = width / SHOWN;
  const x = (speed: number) => (Math.log2(speed) - low) * perOctave;

  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e) => {
        if (live.current.lock) {
          useEngine.setState({ error: live.current.lock });
          return;
        }
        drag.current.active = true;
        drag.current.x0 = e.nativeEvent.locationX;
        drag.current.x = drag.current.x0;
        drag.current.last = live.current.value;
        follow();
        drag.current.timer = setInterval(slide, 16);
      },
      onPanResponderMove: (_, g) => {
        if (!drag.current.active) return;
        drag.current.x = drag.current.x0 + g.dx;
        follow();
      },
      onPanResponderRelease: finish,
      onPanResponderTerminate: finish,
    }),
  ).current;

  function speedAt(px: number, lo: number) {
    const { width } = live.current;
    if (!width) return live.current.value;
    const per = width / SHOWN;
    const raw = 2 ** (lo + Math.min(width, Math.max(0, px)) / per);
    const near = PRESETS.find((p) => Math.abs((Math.log2(p) - lo) * per - px) <= SNAP_PT);
    return near ?? rounded(raw);
  }

  function follow(lo = live.current.low) {
    const next = speedAt(drag.current.x, lo);
    if (next === drag.current.last) return;
    if (PRESETS.includes(next)) Haptics.selectionAsync();
    drag.current.last = next;
    live.current.onChange(next);
  }

  function slide() {
    const { width, low } = live.current;
    const px = drag.current.x;
    const push = px < EDGE_PT ? -1 : px > width - EDGE_PT ? 1 : 0;
    if (!push) return;
    const next = clampLow(low + push * SCROLL_PER_FRAME);
    if (next === low) return;
    live.current.low = next;
    setLow(next);
    follow(next);
  }

  function finish() {
    if (drag.current.timer) clearInterval(drag.current.timer);
    drag.current.timer = null;
    if (!drag.current.active) return;
    drag.current.active = false;
    live.current.onDone(drag.current.last);
  }

  const step = (dir: 1 | -1) => {
    if (lock) return useEngine.setState({ error: lock });
    const next = dir > 0 ? STEPS.find((s) => s > value + 1e-6) : [...STEPS].reverse().find((s) => s < value - 1e-6);
    if (next !== undefined) onDone(next);
  };

  const ticks: { at: number; major: boolean }[] = [];
  if (width > 0)
    for (let k = Math.floor(low); k <= Math.ceil(low + SHOWN); k++)
      for (let j = 0; j < 8; j++) {
        const at = k + j / 8;
        if (at >= low - 1e-6 && at <= low + SHOWN + 1e-6 && at >= LOG_MIN - 1e-6 && at <= LOG_MAX + 1e-6)
          ticks.push({ at, major: j === 0 });
      }
  const [from, to] = [Math.min(0, Math.log2(value)), Math.max(0, Math.log2(value))];
  const here = x(value);

  return (
    <View
      accessible
      accessibilityRole="adjustable"
      accessibilityLabel="Speed"
      accessibilityValue={{ text: times(value) }}
      accessibilityHint={lock ?? undefined}
      accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }]}
      onAccessibilityAction={(e) => step(e.nativeEvent.actionName === 'increment' ? 1 : -1)}
      onLayout={(e) => setWidth(e.nativeEvent.layout.width)}
      style={[styles.dial, lock && styles.off]}
      {...responder.panHandlers}>
      {ticks.map(({ at, major }) => (
        <View
          key={at}
          pointerEvents="none"
          style={[
            major ? styles.major : styles.minor,
            { left: (at - low) * perOctave - (major ? 1 : 0.5) },
            !major && at > from && at < to && styles.minorOn,
          ]}
        />
      ))}
      {ticks
        .filter((t) => t.major)
        .map(({ at }) => {
          const center = (at - low) * perOctave;
          const left = Math.min(width - LABEL, Math.max(0, center - LABEL / 2));
          const align = left === 0 ? 'left' : left === width - LABEL ? 'right' : 'center';
          return (
            <Text key={`label-${at}`} pointerEvents="none" style={[styles.tickLabel, { left, textAlign: align }]}>
              {times(2 ** at)}
            </Text>
          );
        })}
      {width > 0 && (
        <>
          <View pointerEvents="none" style={[styles.needle, { left: here - 1.5 }]} />
          <View pointerEvents="none" style={[styles.bubble, { left: Math.min(width - BUBBLE + 10, Math.max(-10, here - BUBBLE / 2)) }]}>
            <Text style={styles.bubbleLabel}>{times(value)}</Text>
          </View>
        </>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  dial: { height: 58 },
  off: { opacity: 0.4 },
  major: { position: 'absolute', top: 22, width: 2, height: 16, borderRadius: 1, backgroundColor: color.fg },
  minor: { position: 'absolute', top: 26, width: 1, height: 10, borderRadius: 1, backgroundColor: '#ffffff40' },
  minorOn: { backgroundColor: color.accent },
  tickLabel: { position: 'absolute', top: 44, width: LABEL, color: color.muted, fontFamily: font.medium, fontSize: 11 },
  needle: { position: 'absolute', top: 16, width: 3, height: 28, borderRadius: 1.5, backgroundColor: color.accent },
  bubble: {
    position: 'absolute',
    top: 0,
    width: BUBBLE,
    height: 20,
    borderRadius: 10,
    backgroundColor: color.accent,
    alignItems: 'center',
    justifyContent: 'center',
  },
  bubbleLabel: { color: '#000', fontFamily: font.bold, fontSize: 12 },
  row: { height: 28, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  label: { color: color.fg, fontFamily: font.regular, fontSize: 14 },
});
