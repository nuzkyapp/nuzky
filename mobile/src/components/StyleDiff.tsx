import { useMemo } from 'react';
import { FlatList, StyleSheet, Text } from 'react-native';

import { lineDiff, type DiffLine } from '../../../src/lib/revisions';
import { color, font } from '../theme';

/** EDIT.md as it would be, `then`, over how it is `now`: the lines that come in green and those that go away in red.
 * `head` says what it is; `long`, that it is too long to compare and shows as it would be. */
export function StyleDiff({ then, now, head, long }: { then: string | null; now: string | null; head: string; long: string }) {
  const lines = useMemo<DiffLine[] | null>(
    () => (now ? lineDiff(then ?? '', now) : (then ?? '').split('\n').map((text) => ({ kind: 'back', text }))),
    [then, now],
  );
  const shown: DiffLine[] = lines ?? (then ?? '').split('\n').map((text) => ({ kind: 'same', text }));
  return (
    <FlatList
      data={shown}
      keyExtractor={(_, i) => String(i)}
      style={styles.well}
      contentContainerStyle={styles.lines}
      ListHeaderComponent={<Text style={styles.head}>{lines ? head : long}</Text>}
      renderItem={({ item }) => (
        <Text
          accessibilityLabel={`${item.kind === 'back' ? 'Comes in: ' : item.kind === 'goes' ? 'Goes away: ' : ''}${item.text}`}
          style={[styles.line, item.kind === 'back' && styles.back, item.kind === 'goes' && styles.goes]}>
          {item.text || ' '}
        </Text>
      )}
    />
  );
}

const styles = StyleSheet.create({
  well: { flex: 1 },
  lines: { paddingBottom: 16 },
  head: {
    color: color.muted,
    fontFamily: font.regular,
    fontSize: 15,
    lineHeight: 21,
    paddingHorizontal: 20,
    paddingVertical: 8,
  },
  line: { color: color.fg, fontFamily: font.mono, fontSize: 13, lineHeight: 19, paddingHorizontal: 20 },
  back: { backgroundColor: '#30d15826' },
  goes: { backgroundColor: '#ff453a26', textDecorationLine: 'line-through' },
});
