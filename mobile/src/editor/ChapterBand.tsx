import { Pressable, StyleSheet, Text, View } from 'react-native';

import { currentChapter } from '../../../src/lib/transcript';
import { seek, useEngine } from '../engine';
import { FIXED_TEXT, color, font } from '../theme';
import { useChapterList } from '../transcript';
import { openTranscript } from './state';
import { Sticky } from './timeline/ClipView';

const BAND = 18;

/**
 * The video's chapters under the ruler, as YouTube's player bar splits it: a segment per chapter from its start to the
 * next. Tapping one moves the playhead there, holding it opens the chapters. One YouTube would leave out is a dashed
 * mark at its start.
 */
export function ChapterBand({ x, durationUs }: { x: (us: number) => number; durationUs: number }) {
  const list = useChapterList();
  const chapters = list?.chapters.flatMap((c) => (c.startUs === null ? [] : [{ ...c, startUs: c.startUs }])) ?? [];
  const listed = chapters.filter((c) => !c.leftOut);
  const current = useEngine((s) =>
    currentChapter(
      listed.map((c) => c.startUs),
      s.transport.tUs,
    ),
  );
  const open = () => openTranscript('chapters');
  return (
    <View style={styles.band}>
      {listed.map((chapter, i) => {
        const left = x(chapter.startUs);
        const width = x(listed[i + 1]?.startUs ?? durationUs) - left - 2;
        return (
          <Pressable
            key={i}
            accessibilityRole="button"
            accessibilityLabel={`Chapter ${chapter.title}, ${chapter.time}`}
            accessibilityState={{ selected: i === current }}
            accessibilityActions={[{ name: 'chapters', label: 'Open the chapters' }]}
            onAccessibilityAction={open}
            hitSlop={{ top: 20, bottom: 6 }}
            onPress={() => seek(chapter.startUs)}
            onLongPress={open}
            style={[styles.segment, i === current && styles.current, { left, width }]}>
            <Sticky left={left} width={width} inset={6} style={styles.name}>
              <Text
                numberOfLines={1}
                maxFontSizeMultiplier={FIXED_TEXT}
                style={[styles.label, i === current && styles.labelNow, { maxWidth: width - 12 }]}>
                {chapter.title}
              </Text>
            </Sticky>
          </Pressable>
        );
      })}
      {chapters
        .filter((c) => c.leftOut)
        .map((chapter) => (
          <Pressable
            key={chapter.startUs}
            accessibilityRole="button"
            accessibilityLabel={`Chapter ${chapter.title}, left out: ${chapter.leftOut}`}
            hitSlop={14}
            onPress={open}
            style={[styles.mark, { left: x(chapter.startUs) - 8 }]}>
            <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.markLabel}>
              !
            </Text>
          </Pressable>
        ))}
    </View>
  );
}

const styles = StyleSheet.create({
  band: { height: BAND, marginBottom: 6 },
  segment: {
    position: 'absolute',
    top: 0,
    bottom: 0,
    borderRadius: 4,
    overflow: 'hidden',
    backgroundColor: '#ffffff14',
  },
  current: { backgroundColor: '#2997ff38' },
  name: { top: 0, bottom: 0, justifyContent: 'center' },
  label: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  labelNow: { color: color.fg },
  mark: {
    position: 'absolute',
    top: 1,
    width: 16,
    height: 16,
    borderRadius: 4,
    borderWidth: 1,
    borderStyle: 'dashed',
    borderColor: color.warn,
    backgroundColor: color.well,
    alignItems: 'center',
    justifyContent: 'center',
  },
  markLabel: { color: color.warn, fontFamily: font.bold, fontSize: 10 },
});
