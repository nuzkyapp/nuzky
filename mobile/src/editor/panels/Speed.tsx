import * as Haptics from 'expo-haptics';
import { useEffect, useRef, useState } from 'react';
import { PanResponder, StyleSheet, Text, View } from 'react-native';

import { RAMP_PRESETS } from '../../../../src/lib/presets';
import { samePoints } from '../../../../src/lib/ramp';
import { speaks } from '../../../../src/lib/transcript';
import type { EditCmd, SpeedPoint } from '../../../../src/lib/types';
import { useEngine } from '../../engine';
import { say } from '../../Messages';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { changeClips, showChange, type Change } from '../clipActions';
import { Dimmed, Switch, differ, fail } from '../controls';
import { PanelTabs } from '../parts';
import { endEdits } from '../previewEdits';
import { MAIN_TRACK, useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { Ramp, times } from './Ramp';

const [MIN, MAX] = [0.1, 10];
const [LOG_MIN, LOG_MAX] = [Math.log2(MIN), Math.log2(MAX)];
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
const windowFor = (speed: number) => {
  const at = Math.log2(speed);
  return at >= HOME && at <= HOME + SHOWN ? HOME : clampLow(at - SHOWN / 2);
};
const rounded = (speed: number) => {
  const step = speed >= 4 ? 0.1 : 0.05;
  return Math.min(MAX, Math.max(MIN, Math.round(speed / step) * step));
};
const seconds = (us: number) => `${(us / 1e6).toFixed(1)} s`;

const mediaOf = (clip: Clip) => (clip.content.type === 'media' ? clip.content : null);

/** Whether a clip plays at a speed that can change: a video or a sound, not a picture or a frozen frame. */
export function hasPace(project: Project, { clip }: Item) {
  const content = mediaOf(clip);
  return !!content && content.speed !== 0 && project.assets.find((a) => a.id === content.assetId)?.kind !== 'image';
}

type Patch = Omit<Extract<EditCmd, { type: 'updateClip' }>, 'type' | 'clipId'>;

export const SpeedPanel = ({ project, item }: { project: Project; item: Item }) => <SpeedOf project={project} items={[item]} />;

const NO_WORDS = 'Played backwards, a clip says no words: it gets no captions and the transcript leaves it out.';

/** How fast clips play, at one speed or along a ramp, and whether backwards. */
export function SpeedOf({ project, items }: { project: Project; items: Item[] }) {
  const lock = useLock();
  // Main-track clips first: the clips over them follow their speed, then take the one set here.
  const ordered = [...items].sort((a, b) => Number(b.track.id === MAIN_TRACK) - Number(a.track.id === MAIN_TRACK));
  const ids = ordered.map((i) => i.clip.id);
  const all = ordered.flatMap(({ clip }) => mediaOf(clip) ?? []);
  const speeds = all.map((c) => c.speed);
  const ramps = all.map((c) => c.ramp ?? []);
  const ramped = ramps.filter((r) => r.length > 0).length;
  const mode = ramped === 0 ? 'steady' : ramped === ramps.length ? 'ramp' : 'mixed';
  const mixed = differ(speeds);
  const saved = speeds[0];
  const [speed, setSpeed] = useState(saved);
  const chosen = ids.join();
  useEffect(() => setSpeed(saved), [saved, chosen]);
  const files = all.map((c) => project.assets.find((a) => a.id === c.assetId));

  /** Resolves whether it was changed. */
  const change = (to: (content: NonNullable<ReturnType<typeof mediaOf>>) => Patch | null, key?: string) => {
    const each: Change = ({ clip }) => {
      const content = mediaOf(clip);
      const patch = content && to(content);
      return patch ? { type: 'updateClip', clipId: clip.id, ...patch } : null;
    };
    return changeClips(ids, each, key).then(
      () => true,
      (e) => {
        setSpeed(saved);
        fail(e);
        return false;
      },
    );
  };
  const setRamp = (ramp: SpeedPoint[], key?: string) => change(() => ({ ramp }), key);
  const reverse = (on: boolean) =>
    change((c) => (!!c.reverse === on ? null : { reverse: on })).then((done) => {
      if (done && on && files.some((a) => a && speaks(a))) say(NO_WORDS);
    });

  const now = ordered.reduce((sum, { clip }) => sum + clip.durationUs, 0);
  const source = ordered.reduce((sum, { clip }, i) => sum + clip.durationUs * speeds[i], 0);
  const moved = speed !== saved;
  const after = mode === 'steady' && (moved || !mixed) ? source / speed : now;
  const detail = mixed && !moved ? 'Mixed' : Math.abs(after - source) < 1000 ? seconds(source) : `${seconds(source)} → ${seconds(after)}`;
  const same = ramps.every((r) => samePoints(r, ramps[0]));
  const pitched = mode === 'steady' && files.every((a) => a?.hasAudio) && all.every((c) => c.speed !== 1 && !c.reverse);
  return (
    <ToolPanel title="Speed" mono detail={detail}>
      <Dimmed why={lock}>
        <PanelTabs<'steady' | 'ramp' | 'mixed'>
          label="Speed mode"
          value={mode}
          onChange={(to) => to !== mode && setRamp(to === 'ramp' ? RAMP_PRESETS[0].points : [])}
          tabs={[
            { id: 'steady', label: 'Steady' },
            { id: 'ramp', label: 'Ramp' },
          ]}
        />
      </Dimmed>
      {mode === 'steady' && (
        <SpeedDial
          key={chosen}
          value={speed}
          lock={lock}
          onChange={setSpeed}
          onDone={(next) => (next === saved && !mixed ? setSpeed(saved) : change(() => ({ speed: next })))}
        />
      )}
      {mode === 'ramp' && (
        <Dimmed why={lock}>
          <Ramp
            key={chosen}
            points={same ? ramps[0] : null}
            onMove={(ramp) => showChange(ids, ({ clip }) => ({ type: 'updateClip', clipId: clip.id, ramp }))}
            onChange={(ramp, key) => setRamp(ramp, key).finally(endEdits)}
          />
        </Dimmed>
      )}
      {pitched && <Switch label="Keep pitch" on={all.map((c) => !!c.keepPitch)} onChange={(keepPitch) => change(() => ({ keepPitch }))} />}
      <Switch label="Play backwards" on={all.map((c) => !!c.reverse)} onChange={reverse} />
    </ToolPanel>
  );
}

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
});
