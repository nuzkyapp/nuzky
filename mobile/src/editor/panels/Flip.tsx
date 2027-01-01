import { TrianglesCenterlineDashedHorizontal, TrianglesCenterlineDashedVertical, type LucideIcon } from 'lucide-react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { flipEdits, flippable, flipsOf, type FlipAxis } from '../../../../src/lib/flip';
import { fail } from '../../engine';
import { sayWhy } from '../../Messages';
import { color, font } from '../../theme';
import { itemsOf, useLock, type Item } from '../state';
import { editNext } from '../styles';

const AXES: { axis: FlipAxis; label: string; Icon: LucideIcon }[] = [
  { axis: 'horizontal', label: 'Flip horizontally', Icon: TrianglesCenterlineDashedVertical },
  { axis: 'vertical', label: 'Flip vertically', Icon: TrianglesCenterlineDashedHorizontal },
];

/** Mirrors the videos and images among the clips; each way shows on while all of them are mirrored, edged while some are. */
export function FlipButtons({ items }: { items: Item[] }) {
  const lock = useLock();
  const flips = items.filter(flippable).map(({ clip }) => flipsOf(clip));
  const ids = items.map((i) => i.clip.id);
  const flip = (axis: FlipAxis) =>
    editNext((project) =>
      flipEdits(
        itemsOf(project, ids)
          .filter(flippable)
          .map(({ clip }) => clip),
        axis,
      ),
    ).catch(fail);
  return (
    <View style={styles.buttons}>
      {AXES.map(({ axis, label, Icon }, i) => {
        const all = flips.every((f) => f[i]);
        const some = flips.some((f) => f[i]);
        return (
          <Pressable
            key={axis}
            accessibilityRole="togglebutton"
            accessibilityLabel={label}
            accessibilityHint={lock ?? undefined}
            accessibilityState={{ checked: all ? true : some ? 'mixed' : false, disabled: !!lock }}
            hitSlop={{ top: 6, bottom: 6 }}
            onPress={() => (lock ? sayWhy(lock) : flip(axis))}
            style={[styles.button, some && styles.some, all && styles.all, !!lock && styles.off]}>
            <Icon size={17} color={some ? color.accent : color.fg} />
          </Pressable>
        );
      })}
    </View>
  );
}

/** Flip in a row of its own, for several clips, of which only the videos and images are mirrored. */
export function FlipRow({ items }: { items: Item[] }) {
  const flips = items.filter(flippable).map(({ clip }) => flipsOf(clip));
  if (flips.length === 0) return null;
  const mixed = [0, 1].some((i) => flips.some((f) => f[i]) && !flips.every((f) => f[i]));
  return (
    <View style={styles.row}>
      <Text style={styles.label}>Flip</Text>
      {mixed && <Text style={styles.mixed}>Mixed</Text>}
      <FlipButtons items={items} />
    </View>
  );
}

const styles = StyleSheet.create({
  buttons: { flexDirection: 'row', gap: 8 },
  button: {
    width: 44,
    height: 32,
    borderRadius: 9,
    borderWidth: 1.5,
    borderColor: 'transparent',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  some: { borderColor: color.accentEdge },
  all: { backgroundColor: color.accentTint, borderColor: color.accent },
  off: { opacity: 0.4 },
  row: { minHeight: 32, flexDirection: 'row', alignItems: 'center', gap: 10 },
  label: { flex: 1, marginLeft: 2, color: color.muted, fontFamily: font.regular, fontSize: 14 },
  mixed: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
});
