import { Pressable, StyleSheet, Text, View } from 'react-native';

import type { Progress } from '../importMedia';
import { color, font } from '../theme';

/** Work in place of the button that started it, as an export shows it: what it does, how far it is, and Cancel. */
export function ProgressRow({ label, part, onCancel }: { label: string; part: number; onCancel?: () => void }) {
  const percent = Math.round(Math.max(0, Math.min(1, part)) * 100);
  return (
    <View style={styles.row}>
      <View
        accessible
        accessibilityRole="progressbar"
        accessibilityLabel={label}
        accessibilityValue={{ min: 0, max: 100, now: percent }}
        style={styles.progress}>
        <View style={[styles.fill, { width: `${percent}%` }]} />
        <Text numberOfLines={1} style={styles.label}>
          {label}
        </Text>
        <Text style={styles.label}>{percent}%</Text>
      </View>
      {onCancel && (
        <Pressable accessibilityRole="button" onPress={onCancel} style={styles.cancel}>
          <Text style={styles.cancelLabel}>Cancel</Text>
        </Pressable>
      )}
    </View>
  );
}

export function ImportProgress({ progress: { index, of, part }, onCancel }: { progress: Progress; onCancel: () => void }) {
  return <ProgressRow label={of === 1 ? 'Getting it' : `Getting ${index + 1} of ${of}`} part={(index + part) / of} onCancel={onCancel} />;
}

const styles = StyleSheet.create({
  row: { flexDirection: 'row', gap: 10 },
  progress: {
    flex: 1,
    height: 52,
    borderRadius: 26,
    overflow: 'hidden',
    backgroundColor: color.raised,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: 12,
    paddingHorizontal: 20,
  },
  fill: { position: 'absolute', left: 0, top: 0, bottom: 0, backgroundColor: color.accentStrong },
  label: { flexShrink: 1, color: '#fff', fontFamily: font.semibold, fontSize: 16, fontVariant: ['tabular-nums'] },
  cancel: { height: 52, borderRadius: 26, paddingHorizontal: 20, backgroundColor: color.raised, justifyContent: 'center' },
  cancelLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 16 },
});
