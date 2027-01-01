import { TriangleAlert, type LucideIcon } from 'lucide-react-native';
import { useEffect, useEffectEvent, type ReactNode } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { useShallow } from 'zustand/react/shallow';

import { fail, useEngine } from '../engine';
import { sayWhy } from '../Messages';
import { FIXED_TEXT, color, font } from '../theme';
import type { Clip } from '../types';
import { Toggle } from '../ui';
import { changeClips, showChange, type Change } from './clipActions';
import { SliderRow } from './parts';
import { endEdits } from './previewEdits';
import { useLock } from './state';
import { showClips } from './steps';

/** The rows and buttons of the panels that change one clip or several, each change one undo step. */

/** What `read` tells of the playhead's moment, as plain values; while the video plays it is read ten times a second. */
export const useReadout = <T,>(read: (tUs: number) => T) =>
  useEngine(useShallow(({ transport: { tUs, playing } }) => read(playing ? Math.floor(tUs / 1e5) * 1e5 : tUs)));

/** Has a clip whose panel opens show in the preview, moving a playhead that is not on it. */
export function useInView(clip: Clip) {
  const opened = useEffectEvent(() => showClips([clip]));
  useEffect(() => opened(), [clip.id]);
}

export const differ = (values: number[]) => values.some((v) => Math.abs(v - values[0]) > 1e-4);

/** A slider for what clips have in common, or that they differ in; it shows in the preview as it moves. */
export function Slide({
  ids,
  label,
  values,
  scale = 100,
  min,
  max,
  step = 1,
  format = (v) => `${v}%`,
  change,
}: {
  ids: string[];
  label: string;
  values: number[];
  /** How many of the row's units make 1 of the value. */
  scale?: number;
  min: number;
  max: number;
  step?: number;
  format?: (v: number) => string;
  change: (value: number) => Change;
}) {
  const lock = useLock();
  return (
    <SliderRow
      label={label}
      value={Number((Math.round(((values[0] ?? 0) * scale) / step) * step).toFixed(6))}
      mixed={differ(values)}
      min={min}
      max={max}
      step={step}
      disabled={!!lock}
      format={format}
      onMove={(v) => showChange(ids, change(v / scale))}
      onDone={(v, key) =>
        changeClips(ids, change(v / scale), key)
          .catch(fail)
          .finally(endEdits)
      }
    />
  );
}

/** A labelled switch for what every one of the clips has on or off, with a value beside it. While the AI edits, pressing it
 * says why it is off. */
export function Switch({
  label,
  on,
  detail,
  warn,
  within,
  onChange,
}: {
  label: string;
  on: boolean[];
  detail?: string;
  /** It stands among controls that are dimmed together while the AI edits. */
  within?: boolean;
  /** The detail tells of a problem the switch solves. */
  warn?: boolean;
  onChange: (on: boolean) => void;
}) {
  const lock = useLock();
  const all = on.every(Boolean);
  return (
    <View style={[styles.row, !!lock && !within && styles.off]}>
      <Text style={styles.label}>{label}</Text>
      {warn && <TriangleAlert size={14} color={color.warn} />}
      {detail && <Text style={styles.mixed}>{detail}</Text>}
      {!all && on.some(Boolean) && <Text style={styles.mixed}>Mixed</Text>}
      <Toggle label={detail ? `${label}, ${detail}` : label} value={all} reason={lock} onChange={onChange} />
    </View>
  );
}

/** What a panel's head does at once, such as Reset; dimmed with `why` it cannot act now, which pressing it says. */
export function HeadButton({
  label,
  name = label,
  Icon,
  why,
  always,
  onPress,
}: {
  label: string;
  /** What a screen reader says instead of the label. */
  name?: string;
  /** Shown in place of the label. */
  Icon?: LucideIcon;
  why?: string | null;
  /** It changes nothing, as stopping work, so it acts while the AI edits. */
  always?: boolean;
  onPress: () => void;
}) {
  const lock = useLock();
  const off = (always ? null : lock) ?? why;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={name}
      accessibilityHint={off ?? undefined}
      accessibilityState={{ disabled: !!off }}
      hitSlop={7}
      onPress={() => (off ? sayWhy(off) : onPress())}
      style={[styles.head, Icon && styles.headIcon, !!off && styles.off]}>
      {Icon ? (
        <Icon size={16} color={color.accent} />
      ) : (
        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.headLabel}>
          {label}
        </Text>
      )}
    </Pressable>
  );
}

/** Controls that cannot act while there is a `why`: dimmed, and pressing them says it. */
export function Dimmed({ why, children }: { why: string | null; children: ReactNode }) {
  if (!why) return children;
  return (
    <Pressable accessibilityRole="button" accessibilityHint={why} accessibilityState={{ disabled: true }} onPress={() => sayWhy(why)}>
      <View pointerEvents="none" style={styles.off}>
        {children}
      </View>
    </Pressable>
  );
}

export type Tile<T> = {
  id: T;
  label: string;
  /** What a screen reader says instead of the label. */
  name?: string;
  draw: (tint: string) => ReactNode;
};

/** Choices drawn as tiles that share the row, each with its name, the chosen one in `accent`. With `columns` a row of
 * fewer keeps the width of the others. */
export function Tiles<T>({
  label,
  tiles,
  value,
  columns = tiles.length,
  onPick,
}: {
  label: string;
  tiles: readonly Tile<T>[];
  value: T | undefined;
  columns?: number;
  onPick: (id: T) => void;
}) {
  const lock = useLock();
  return (
    <View accessibilityRole="radiogroup" accessibilityLabel={label} style={styles.tiles}>
      {tiles.map((tile) => {
        const on = tile.id === value;
        return (
          <Pressable
            key={tile.label}
            accessibilityRole="radio"
            accessibilityLabel={tile.name ?? tile.label}
            accessibilityHint={lock ?? undefined}
            accessibilityState={{ selected: on, disabled: !!lock }}
            onPress={() => (lock ? sayWhy(lock) : onPick(tile.id))}
            style={[styles.tile, on && styles.tileOn, !!lock && styles.off]}>
            <View style={styles.drawing}>{tile.draw(on ? color.accent : color.fg)}</View>
            <Text
              numberOfLines={1}
              adjustsFontSizeToFit
              minimumFontScale={0.85}
              maxFontSizeMultiplier={FIXED_TEXT}
              style={styles.tileLabel}>
              {tile.label}
            </Text>
          </Pressable>
        );
      })}
      {Array.from({ length: columns - tiles.length }, (_, i) => (
        <View key={i} style={styles.noTile} />
      ))}
    </View>
  );
}

const styles = StyleSheet.create({
  row: { minHeight: 32, flexDirection: 'row', alignItems: 'center', gap: 10 },
  label: { flex: 1, marginLeft: 2, color: color.muted, fontFamily: font.regular, fontSize: 14 },
  mixed: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  head: { height: 30, paddingHorizontal: 12, borderRadius: 15, backgroundColor: color.raised, justifyContent: 'center' },
  headIcon: { width: 38, paddingHorizontal: 0, alignItems: 'center' },
  headLabel: { color: color.accent, fontFamily: font.medium, fontSize: 12 },
  off: { opacity: 0.4 },
  tiles: { flexDirection: 'row', gap: 8 },
  tile: {
    flex: 1,
    minHeight: 60,
    alignItems: 'center',
    justifyContent: 'center',
    gap: 6,
    paddingVertical: 8,
    paddingHorizontal: 4,
    borderRadius: 12,
    borderWidth: 1.5,
    borderColor: 'transparent',
    backgroundColor: color.raised,
  },
  /** As wide as a tile, whose sides and edge count into its width. */
  noTile: { flex: 1, paddingHorizontal: 4, borderWidth: 1.5, borderColor: 'transparent' },
  tileOn: { backgroundColor: color.accentTint, borderColor: color.accent },
  drawing: { height: 22, justifyContent: 'center', alignItems: 'center' },
  tileLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
});
