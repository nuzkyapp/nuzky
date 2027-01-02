import { useEffect, useState } from 'react';
import { Animated, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { useAccount } from '../account';
import { NAMES } from '../ai';
import { useRoom } from '../layout';
import { useSettings } from '../settings';
import { useTelemetry } from '../telemetry';
import { FIXED_TEXT, font } from '../theme';
import { Button } from '../ui';
import { useEditor } from './Ai';
import { shared } from './Improve';
import { GLIDE, Quiet, Rise } from './parts';

/** Where the answers stand on the take's clips, in its own units. */
const PLACES = [66, 330, 472, 594];

/** The finished take: an answer on each clip, which leads back to its question, and what comes next. */
export function End({
  y,
  shut,
  turned,
  onBack,
  onLater,
  onPick,
}: {
  /** Where a height of the take lies on the screen. */
  y: (unit: number) => number;
  /** How many clips have snapped shut. */
  shut: number;
  /** The letters say NICE CUT, so there is something else to look at. */
  turned: boolean;
  onBack: (step: number) => void;
  onLater: () => void;
  onPick: () => void;
}) {
  const insets = useSafeAreaInsets();
  const { height } = useRoom();
  const signedIn = useAccount((s) => s.status?.state === 'signedIn');
  const editor = useEditor();
  const tried = useSettings((s) => s.gesturesTried);
  const status = useTelemetry((s) => s.status);
  const answers = [
    signedIn ? 'Signed in' : 'No account',
    editor ? NAMES[editor] : 'Just me',
    tried ? 'Gestures tried' : 'Gestures for later',
    `Shares ${shared(!!status?.problems, !!status?.conversations) ?? 'nothing'}`,
  ];
  return (
    <View pointerEvents="box-none" style={StyleSheet.absoluteFill}>
      {answers.map((answer, i) => (
        <Label key={i} shown={shut > i} top={i === 0 ? Math.max(insets.top + 8, y(PLACES[0])) : y(PLACES[i])} label={answer} onPress={() => onBack(i + 1)} />
      ))}
      {turned && (
        <Rise order={0} style={[styles.actions, { left: 16 + insets.left, right: 16 + insets.right, top: Math.min(y(774), height - insets.bottom - 48 - 8) }]}>
          <Quiet strong label="Look around first" onPress={onLater} style={styles.later} />
          <Button label="Pick a video" height={48} onPress={onPick} style={styles.pick} />
        </Rise>
      )}
    </View>
  );
}

function Label({ shown, top, label, onPress }: { shown: boolean; top: number; label: string; onPress: () => void }) {
  const [value] = useState(() => new Animated.Value(0));
  useEffect(() => {
    if (shown) Animated.timing(value, { toValue: 1, duration: 240, easing: GLIDE, useNativeDriver: true }).start();
  }, [shown, value]);
  const scale = value.interpolate({ inputRange: [0, 1], outputRange: [0.86, 1] });
  return (
    <Animated.View pointerEvents={shown ? 'auto' : 'none'} style={[styles.label, { top, opacity: value, transform: [{ scale }] }]}>
      <Pressable accessibilityRole="button" accessibilityHint="Goes back to this question" hitSlop={12} onPress={onPress} style={styles.plate}>
        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.answer}>
          {label}
        </Text>
      </Pressable>
    </Animated.View>
  );
}

const styles = StyleSheet.create({
  label: { position: 'absolute', left: 12, transformOrigin: 'left center' },
  plate: { paddingVertical: 5, paddingHorizontal: 9, borderRadius: 7, backgroundColor: '#000000b3' },
  answer: { color: '#fff', fontFamily: font.semibold, fontSize: 12, lineHeight: 15 },
  actions: { position: 'absolute', flexDirection: 'row', gap: 10 },
  later: { flex: 1, backgroundColor: '#0a1d45', borderRadius: 24 },
  pick: { flex: 1, boxShadow: [] },
});
