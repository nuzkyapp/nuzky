import * as Haptics from 'expo-haptics';
import { Plus, Trash2, type LucideIcon } from 'lucide-react-native';
import { useRef, useState } from 'react';
import { PanResponder, Pressable, StyleSheet, Text, View } from 'react-native';
import Svg, { Line, Polyline } from 'react-native-svg';

import { promptNumber } from '../../ActionSheet';
import { LIMITS } from '../../../../src/lib/limits';
import { RAMP_PRESETS } from '../../../../src/lib/presets';
import {
  addPoint,
  besidePoint,
  movePoint,
  pointName,
  rampLine,
  removePoint,
  samePoints,
  speedOfShare,
  speedShare,
} from '../../../../src/lib/ramp';
import type { SpeedPoint } from '../../../../src/lib/types';
import { sayWhy } from '../../Messages';
import { FIXED_TEXT, color, font } from '../../theme';
import { SideRow } from '../parts';
import { useWideSlot } from '../state';

export const times = (speed: number) => `${speed.toFixed(3).replace(/\.?0+$/, '')}×`;

/** The curve's height, and in a wide slot, where the row of its points has to fit under it. */
const HEIGHT = 104;
const LOW = 82;
/** Room above the fastest and under the slowest speed, so a point there stays whole. */
const PAD = 12;
/** The column of the scale's labels, and as much room at the other side as a point at the end takes. */
const SCALE = 34;
const END = 10;
/** How far from a point a finger still takes it. */
const REACH = 40;
const MARKS = () => [LIMITS.maxSpeed, 1, LIMITS.minSpeed];
/** How much faster or slower one swipe of a screen reader makes a point. */
const STEP = 1.1;

const toY = (speed: number, height: number, pad = PAD) => pad + (1 - speedShare(speed)) * (height - 2 * pad);
const fromY = (y: number, height: number) => speedOfShare(Math.min(1, Math.max(0, 1 - (y - PAD) / (height - 2 * PAD))));
const clamp = (v: number) => Math.min(1, Math.max(0, v));

let drags = 0;

/**
 * A speed ramp: ready shapes, and the curve they make, whose points a finger moves; Add puts one after the chosen point
 * and Delete takes it away. `points` is null while the clips have different ramps, until a shape gives them one.
 */
export function Ramp({
  points,
  onMove,
  onChange,
}: {
  points: SpeedPoint[] | null;
  /** The ramp while a point moves. */
  onMove: (points: SpeedPoint[]) => void;
  /** The ramp to keep, as one edit. */
  onChange: (points: SpeedPoint[], key?: string) => Promise<unknown>;
}) {
  const [picked, setPicked] = useState(1);
  const [live, setLive] = useState<SpeedPoint[] | null>(null);
  const shown = live ?? points;
  const chosen = shown ? Math.min(picked, shown.length - 1) : 0;
  const keep = (next: SpeedPoint[], key?: string) => {
    setLive(next);
    onChange(next, key).finally(() => setLive((now) => (now === next ? null : now)));
  };
  const added = shown && addPoint(shown, besidePoint(shown, chosen));
  const left = shown && removePoint(shown, chosen);
  const add = () => {
    if (!added) return;
    setPicked(added.index);
    keep(added.points);
  };
  const remove = () => {
    if (!left) return;
    setPicked(chosen - 1);
    keep(left);
  };
  const type = () => {
    if (!shown) return;
    const { at, speed } = shown[chosen];
    promptNumber(
      `${pointName(shown, chosen)} speed`,
      times(speed),
      { min: LIMITS.minSpeed, max: LIMITS.maxSpeed, format: times },
      (typed) => keep(movePoint(shown, chosen, at, typed)),
    );
  };
  return (
    <View style={styles.ramp}>
      <SideRow>
        {(reveal) =>
          RAMP_PRESETS.map((preset) => {
            const on = !!points && samePoints(points, preset.points);
            return (
              <Pressable
                key={preset.name}
                accessibilityRole="radio"
                accessibilityState={{ selected: on }}
                onLayout={on ? reveal : undefined}
                onPress={() => {
                  if (on) return;
                  setPicked(1);
                  keep(preset.points);
                }}
                style={[styles.shape, on && styles.shapeOn]}>
                <Shape points={preset.points} tint={on ? color.accent : color.fg} />
                <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.shapeLabel}>
                  {preset.name}
                </Text>
              </Pressable>
            );
          })
        }
      </SideRow>
      {shown && points && (
        <>
          <Curve
            points={shown}
            chosen={chosen}
            onChoose={setPicked}
            onMove={(next) => {
              setLive(next);
              onMove(next);
            }}
            onDone={keep}
            onAdd={added ? add : undefined}
            onRemove={left ? remove : undefined}
          />
          <View style={styles.row}>
            <Pressable
              accessibilityRole="button"
              accessibilityHint="Types a value"
              hitSlop={{ top: 6, bottom: 6 }}
              onPress={type}
              style={styles.point}>
              <Text style={styles.name}>{pointName(shown, chosen)}</Text>
              <Text style={styles.speed}>{times(shown[chosen].speed)}</Text>
            </Pressable>
            <PointButton Icon={Plus} label="Add a point" why={added ? null : 'No room for another point here.'} onPress={add} />
            <PointButton Icon={Trash2} label="Delete the point" why={left ? null : 'The first and last point stay.'} onPress={remove} />
          </View>
        </>
      )}
    </View>
  );
}

function PointButton({ Icon, label, why, onPress }: { Icon: LucideIcon; label: string; why: string | null; onPress: () => void }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityHint={why ?? undefined}
      accessibilityState={{ disabled: !!why }}
      hitSlop={{ top: 4, bottom: 4 }}
      onPress={() => (why ? sayWhy(why) : onPress())}
      style={[styles.button, why && styles.off]}>
      <Icon size={17} color={color.fg} />
    </Pressable>
  );
}

/** A ready ramp's curve in its tile. */
function Shape({ points, tint }: { points: SpeedPoint[]; tint: string }) {
  const line = rampLine(points, 24)
    .map(([x, speed]) => `${(2 + x * 48).toFixed(1)},${toY(speed, 24, 3).toFixed(1)}`)
    .join(' ');
  return (
    <Svg width={52} height={24}>
      <Polyline points={line} fill="none" stroke={tint} strokeWidth={1.5} strokeLinejoin="round" />
    </Svg>
  );
}

/** The speed along the clip on a logarithmic scale; a finger takes the point nearest to it. */
function Curve({
  points,
  chosen,
  onChoose,
  onMove,
  onDone,
  onAdd,
  onRemove,
}: {
  points: SpeedPoint[];
  chosen: number;
  onChoose: (i: number) => void;
  onMove: (points: SpeedPoint[]) => void;
  onDone: (points: SpeedPoint[], key?: string) => void;
  onAdd?: () => void;
  onRemove?: () => void;
}) {
  const [width, setWidth] = useState(0);
  const height = useWideSlot() ? LOW : HEIGHT;
  const plot = Math.max(1, width - SCALE - END);
  const toX = (at: number) => SCALE + at * plot;
  const now = useRef({ points, plot, height, onChoose, onMove, onDone });
  now.current = { points, plot, height, onChoose, onMove, onDone };
  const drag = useRef<{ start: SpeedPoint[]; i: number; x: number; y: number; last: SpeedPoint[] | null } | null>(null);
  const steps = useRef({ key: '', at: 0 });

  const end = () => {
    const held = drag.current;
    drag.current = null;
    if (held?.last) now.current.onDone(held.last);
  };
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e) => {
        const { points, plot, height, onChoose } = now.current;
        const [x, y] = [e.nativeEvent.locationX, e.nativeEvent.locationY];
        const far = (p: SpeedPoint) => Math.hypot(SCALE + p.at * plot - x, toY(p.speed, height) - y);
        const i = points.reduce((best, p, j) => (far(p) < far(points[best]) ? j : best), 0);
        if (far(points[i]) > REACH) return;
        Haptics.selectionAsync().catch(() => {});
        onChoose(i);
        drag.current = { start: points, i, x: points[i].at, y: toY(points[i].speed, height), last: null };
      },
      onPanResponderMove: (_, g) => {
        const held = drag.current;
        if (!held || (!held.last && Math.hypot(g.dx, g.dy) < 3)) return;
        held.last = movePoint(held.start, held.i, clamp(held.x + g.dx / now.current.plot), fromY(held.y + g.dy, now.current.height));
        now.current.onMove(held.last);
      },
      onPanResponderRelease: end,
      onPanResponderTerminate: end,
    }),
  ).current;

  /** Several swipes in a row are one edit. */
  const step = (by: number) => {
    const { key, at } = steps.current;
    steps.current = { key: Date.now() - at < 4000 ? key : `ramp:${++drags}`, at: Date.now() };
    onDone(movePoint(points, chosen, points[chosen].at, points[chosen].speed * by), steps.current.key);
  };
  const act: Record<string, () => void> = {
    increment: () => step(STEP),
    decrement: () => step(1 / STEP),
    next: () => onChoose(Math.min(points.length - 1, chosen + 1)),
    previous: () => onChoose(Math.max(0, chosen - 1)),
    ...(onAdd ? { add: onAdd } : {}),
    ...(onRemove ? { remove: onRemove } : {}),
  };
  const names: Record<string, string> = { next: 'Next point', previous: 'Previous point', add: 'Add a point', remove: 'Delete the point' };
  const line = rampLine(points, 80)
    .map(([at, speed]) => `${toX(at).toFixed(1)},${toY(speed, height).toFixed(1)}`)
    .join(' ');
  const { at, speed } = points[chosen];
  const under = toY(speed, height) + 28 <= height;
  return (
    <View
      accessible
      accessibilityRole="adjustable"
      accessibilityLabel={`Speed ramp, ${points.length} points`}
      accessibilityValue={{ text: `${pointName(points, chosen)}, ${times(speed)} at ${Math.round(at * 100)}%` }}
      accessibilityActions={Object.keys(act).map((name) => ({ name, label: names[name] }))}
      onAccessibilityAction={(e) => act[e.nativeEvent.actionName]?.()}
      onLayout={(e) => setWidth(e.nativeEvent.layout.width)}
      style={[styles.curve, { height }]}
      {...responder.panHandlers}>
      {width > 0 && (
        <View pointerEvents="none" style={StyleSheet.absoluteFill}>
          <Svg width={width} height={height} style={StyleSheet.absoluteFill}>
            {MARKS().map((s) => (
              <Line
                key={s}
                x1={SCALE}
                x2={width - END}
                y1={toY(s, height)}
                y2={toY(s, height)}
                stroke={s === 1 ? '#ffffff33' : '#ffffff14'}
                strokeWidth={1}
                strokeDasharray={s === 1 ? undefined : '2 3'}
              />
            ))}
            <Polyline points={line} fill="none" stroke={color.accent} strokeWidth={2} strokeLinejoin="round" />
          </Svg>
          {MARKS().map((s) => (
            <Text key={s} maxFontSizeMultiplier={1} style={[styles.mark, { top: toY(s, height) - 7 }]}>
              {times(s)}
            </Text>
          ))}
          {points.map((p, i) => (
            <View key={i} style={[styles.dot, i === chosen && styles.dotOn, { left: toX(p.at) - DOT / 2, top: toY(p.speed, height) - DOT / 2 }]} />
          ))}
          <Text
            maxFontSizeMultiplier={1}
            style={[
              styles.bubble,
              { left: Math.min(width - BUBBLE, Math.max(SCALE - 8, toX(at) - BUBBLE / 2)), top: under ? toY(speed, height) + 11 : toY(speed, height) - 27 },
            ]}>
            {times(speed)}
          </Text>
        </View>
      )}
    </View>
  );
}

const DOT = 14;
const BUBBLE = 44;

const styles = StyleSheet.create({
  ramp: { gap: 10 },
  shape: {
    minWidth: 78,
    paddingVertical: 6,
    paddingHorizontal: 10,
    gap: 4,
    alignItems: 'center',
    borderRadius: 12,
    borderWidth: 1.5,
    borderColor: 'transparent',
    backgroundColor: color.raised,
  },
  shapeOn: { backgroundColor: color.accentTint, borderColor: color.accent },
  shapeLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
  curve: { borderRadius: 10, backgroundColor: '#ffffff0a' },
  mark: { position: 'absolute', left: 6, color: color.muted, fontFamily: font.mono, fontSize: 10, lineHeight: 14 },
  dot: {
    position: 'absolute',
    width: DOT,
    height: DOT,
    borderRadius: DOT / 2,
    borderWidth: 1.5,
    borderColor: '#00000099',
    backgroundColor: color.fg,
  },
  dotOn: { borderWidth: 2, borderColor: '#ffffff', backgroundColor: color.accent },
  bubble: {
    position: 'absolute',
    width: BUBBLE,
    borderRadius: 4,
    overflow: 'hidden',
    textAlign: 'center',
    color: '#ffffff',
    backgroundColor: '#000000b0',
    fontFamily: font.semibold,
    fontSize: 11,
    lineHeight: 16,
  },
  row: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  point: { flex: 1, height: 36, flexDirection: 'row', alignItems: 'center', gap: 10, paddingLeft: 2 },
  name: { color: color.fg, fontFamily: font.regular, fontSize: 14 },
  speed: { color: color.muted, fontFamily: font.mono, fontSize: 12 },
  button: { width: 44, height: 36, borderRadius: 18, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  off: { opacity: 0.35 },
});
