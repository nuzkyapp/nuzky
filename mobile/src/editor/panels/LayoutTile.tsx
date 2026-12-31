import { Pressable, StyleSheet, Text, View } from 'react-native';

import { sayWhy } from '../../Messages';
import { color, font } from '../../theme';
import type { Project } from '../../types';

/** Left, top, right and bottom edge of a part, as shares of the frame. */
export type Cell = readonly [number, number, number, number];

/** A layout drawn in the frame's shape, its first part in `accent` over the others. */
export function LayoutTile({
  project,
  label,
  cells,
  on,
  why,
  fixed,
  onPress,
  onLongPress,
}: {
  project: Project;
  label: string;
  cells: readonly Cell[];
  on: boolean;
  why: string | null;
  /** As wide as in a row that scrolls, else it shares the row's width. */
  fixed?: boolean;
  onPress: () => void;
  onLongPress?: () => void;
}) {
  const { width: cw, height: ch } = project.canvas;
  const k = 34 / Math.max(cw, ch);
  return (
    <Pressable
      accessibilityRole="radio"
      accessibilityLabel={label}
      accessibilityHint={why ?? undefined}
      accessibilityState={{ selected: on, disabled: !!why }}
      accessibilityActions={onLongPress ? [{ name: 'activate' }, { name: 'longpress', label: 'Rename or delete' }] : undefined}
      onAccessibilityAction={onLongPress && ((e) => (e.nativeEvent.actionName === 'longpress' ? onLongPress() : onPress()))}
      onPress={() => (why ? sayWhy(why) : onPress())}
      onLongPress={onLongPress}
      style={[styles.tile, fixed && styles.fixed, on && styles.tileOn, why && styles.off]}>
      <View style={[styles.frame, { width: cw * k, height: ch * k }]}>
        {cells
          .map(([l, t, r, b], i) => (
            <View
              key={i}
              style={[
                styles.cell,
                { left: l * cw * k, top: t * ch * k, width: (r - l) * cw * k, height: (b - t) * ch * k },
                i === 0 && (on ? styles.cellOn : styles.cellFirst),
              ]}
            />
          ))
          .reverse()}
      </View>
      <Text numberOfLines={1} adjustsFontSizeToFit minimumFontScale={0.85} style={styles.label}>
        {label}
      </Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  tile: {
    flex: 1,
    alignItems: 'center',
    gap: 6,
    paddingVertical: 8,
    paddingHorizontal: 4,
    borderRadius: 12,
    borderWidth: 1.5,
    borderColor: 'transparent',
    backgroundColor: color.raised,
  },
  fixed: { flex: 0, width: 78, minHeight: 68, justifyContent: 'center' },
  tileOn: { backgroundColor: color.accentTint, borderColor: color.accent },
  off: { opacity: 0.35 },
  frame: { backgroundColor: color.well, borderRadius: 3, overflow: 'hidden' },
  cell: { position: 'absolute', backgroundColor: '#ffffff26', borderWidth: 1, borderColor: color.raised },
  cellFirst: { backgroundColor: '#ffffff99' },
  cellOn: { backgroundColor: color.accent },
  label: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
});
