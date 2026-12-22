import { useEffect, useRef, useState } from 'react';
import { Image, PanResponder, Platform, Pressable, StyleSheet, Text, View } from 'react-native';

import { MIN_PART_US, fitPart } from '../../../../src/lib/exportOptions';
import { US, clock, lengthText, nearestFrame, parseClock } from '../../../../src/lib/time';
import type { TimeRange } from '../../../../src/lib/types';
import { prompt } from '../../ActionSheet';
import { result } from '../../engine';
import { FIXED_TEXT, color, font } from '../../theme';
import type { Project } from '../../types';
import { useExporting } from './exporting';

type Props = {
  project: Project;
  durationUs: number;
  part: TimeRange;
  onChange: (part: TimeRange) => void;
  /** The moment the finger is at, or the last one it left, to show it above. */
  onShow: (tUs: number) => void;
};

type Grip = 'startUs' | 'endUs' | 'both';

const PICTURES = 10;
/** The handles stand outside the part, so the shortest one leaves room to take either. */
const HANDLE = 14;
const HEIGHT = 48;
/** How near an end a finger takes it instead of the whole part. */
const NEAR = 22;
/** A swipe of a screen reader. */
const STEP_US = US / 10;

/** iOS scrolls the page with the finger that moves the part unless the page is told not to. */
const drag = (dragging: boolean) => useExporting.setState({ dragging });

/** Chooses a part of the video on a strip of its pictures, by its ends or whole, or by typing the times. */
export function RangePicker({ project, durationUs, part, onChange, onShow }: Props) {
  const [width, setWidth] = useState(0);
  const [pictures, setPictures] = useState<string[]>([]);
  const { width: w, height: h, fps } = project.canvas;
  useEffect(() => {
    let live = true;
    const k = (HEIGHT * 3) / h;
    const size = { width: Math.max(2, Math.round(w * k) & ~1), height: HEIGHT * 3 };
    result<string[]>('thumbs', { count: PICTURES, ...size }).then(
      (paths) => live && setPictures(paths),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [w, h]);
  useEffect(() => () => drag(false), []);

  const track = Math.max(1, width - 2 * HANDLE);
  const x = (tUs: number) => HANDLE + (tUs / durationUs) * track;
  const now = useRef({ part, track, x, onChange, onShow, durationUs, fps });
  now.current = { part, track, x, onChange, onShow, durationUs, fps };
  const held = useRef<{ grip: Grip; from: TimeRange }>({ grip: 'both', from: part });
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e) => {
        drag(true);
        const { part, x } = now.current;
        const at = e.nativeEvent.locationX;
        const [start, end] = [at - x(part.startUs), at - x(part.endUs)];
        const inside = start > NEAR && end < -NEAR;
        held.current = { grip: inside ? 'both' : Math.abs(start) < Math.abs(end) || start < 0 ? 'startUs' : 'endUs', from: part };
      },
      onPanResponderMove: (_, g) => {
        const { track, durationUs, fps, onChange, onShow } = now.current;
        const { grip, from } = held.current;
        const by = (g.dx / track) * durationUs;
        const frame = (tUs: number, low: number, high: number) => Math.min(high, Math.max(low, nearestFrame(tUs, fps)));
        if (grip === 'both') {
          const length = from.endUs - from.startUs;
          const startUs = frame(from.startUs + by, 0, durationUs - length);
          onChange({ startUs, endUs: startUs + length });
          return onShow(startUs);
        }
        const tUs =
          grip === 'startUs'
            ? frame(from.startUs + by, 0, from.endUs - MIN_PART_US)
            : frame(from.endUs + by, from.startUs + MIN_PART_US, durationUs);
        onChange({ ...from, [grip]: tUs });
        onShow(tUs);
      },
      onPanResponderRelease: () => drag(false),
      onPanResponderTerminate: () => drag(false),
    }),
  ).current;

  const put = (end: 'startUs' | 'endUs', tUs: number) => {
    const at =
      end === 'startUs'
        ? Math.min(Math.max(0, tUs), part.endUs - MIN_PART_US)
        : Math.max(Math.min(durationUs, tUs), part.startUs + MIN_PART_US);
    onChange(fitPart({ ...part, [end]: at }, durationUs));
    onShow(at);
  };
  /** Keeps the typed time; one past the part's other end takes the whole part there. */
  const set = (end: 'startUs' | 'endUs', tUs: number) => {
    const typed: TimeRange = { ...part, [end]: tUs };
    const length = part.endUs - part.startUs;
    const moved = end === 'startUs' ? { startUs: tUs, endUs: tUs + length } : { startUs: tUs - length, endUs: tUs };
    const next = fitPart(typed.endUs - typed.startUs < MIN_PART_US ? moved : typed, durationUs);
    onChange(next);
    onShow(next[end]);
  };
  const type = (label: string, end: 'startUs' | 'endUs', again = false) =>
    prompt(
      label,
      again ? 'Type a time as 0:12.40 or 12.4.' : `${clock(part[end], 2)} now, 0:00.00 to ${clock(durationUs, 2)}`,
      [
        { text: 'Cancel', style: 'cancel' },
        {
          text: 'Set',
          isPreferred: true,
          onPress: (typed?: string) => {
            if (!typed?.trim()) return;
            const tUs = parseClock(typed.replace(',', '.'));
            if (Number.isNaN(tUs)) type(label, end, true);
            else set(end, tUs);
          },
        },
      ],
      '',
      // Android's number keyboard has no colon.
      Platform.OS === 'ios' ? 'numbers-and-punctuation' : undefined,
    );
  const end = (label: string, name: 'startUs' | 'endUs') => (
    <Pressable
      accessible
      accessibilityRole="adjustable"
      accessibilityLabel={`${label} of the part`}
      accessibilityValue={{ text: clock(part[name], 2) }}
      accessibilityHint="Types a time"
      accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }, { name: 'activate' }]}
      onAccessibilityAction={({ nativeEvent: { actionName } }) =>
        actionName === 'activate' ? type(label, name) : put(name, part[name] + (actionName === 'increment' ? STEP_US : -STEP_US))
      }
      onPress={() => type(label, name)}
      style={[styles.time, name === 'endUs' && styles.timeEnd]}>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.timeLabel}>
        {label}
      </Text>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.timeValue}>
        {clock(part[name], 2)}
      </Text>
    </Pressable>
  );
  const [from, to] = [x(part.startUs), x(part.endUs)];
  return (
    <View style={styles.picker}>
      <View style={styles.strip} onLayout={(e) => setWidth(e.nativeEvent.layout.width)} {...responder.panHandlers}>
        <View pointerEvents="none" style={styles.pictures}>
          {Array.from({ length: PICTURES }, (_, i) =>
            pictures[i] ? (
              <Image key={i} source={{ uri: `file://${pictures[i]}` }} resizeMode="cover" style={styles.picture} />
            ) : (
              <View key={i} style={styles.picture} />
            ),
          )}
        </View>
        {width > 0 && (
          <>
            <View pointerEvents="none" style={[styles.out, { left: HANDLE, width: Math.max(0, from - HANDLE) }]} />
            <View pointerEvents="none" style={[styles.out, { left: to, right: HANDLE }]} />
            <View pointerEvents="none" style={[styles.window, { left: from, width: Math.max(0, to - from) }]} />
            <View pointerEvents="none" style={[styles.handle, styles.handleStart, { left: from - HANDLE }]}>
              <View style={styles.grip} />
            </View>
            <View pointerEvents="none" style={[styles.handle, styles.handleEnd, { left: to }]}>
              <View style={styles.grip} />
            </View>
          </>
        )}
      </View>
      <View style={styles.times}>
        {end('Start', 'startUs')}
        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.length}>
          {lengthText(part.endUs - part.startUs)}
        </Text>
        {end('End', 'endUs')}
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  picker: { paddingHorizontal: 12, paddingTop: 10, paddingBottom: 4, gap: 4 },
  strip: { height: HEIGHT },
  pictures: { position: 'absolute', left: HANDLE, right: HANDLE, top: 0, bottom: 0, flexDirection: 'row', overflow: 'hidden' },
  picture: { flex: 1, backgroundColor: color.raised },
  out: { position: 'absolute', top: 0, bottom: 0, backgroundColor: '#000000a0' },
  window: { position: 'absolute', top: 0, bottom: 0, borderTopWidth: 2, borderBottomWidth: 2, borderColor: '#fff' },
  handle: {
    position: 'absolute',
    top: 0,
    bottom: 0,
    width: HANDLE,
    backgroundColor: '#fff',
    alignItems: 'center',
    justifyContent: 'center',
  },
  handleStart: { borderTopLeftRadius: 6, borderBottomLeftRadius: 6 },
  handleEnd: { borderTopRightRadius: 6, borderBottomRightRadius: 6 },
  grip: { width: 2, height: 16, borderRadius: 1, backgroundColor: '#000000a0' },
  times: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  time: { minWidth: 96, minHeight: 44, justifyContent: 'center' },
  timeEnd: { alignItems: 'flex-end' },
  timeLabel: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  timeValue: { color: color.fg, fontFamily: font.mono, fontSize: 14 },
  length: { color: color.muted, fontFamily: font.mono, fontSize: 12 },
});
