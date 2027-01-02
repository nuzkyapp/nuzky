import { useEffect, useState, type ReactNode } from 'react';
import { Animated, Easing, Platform, Pressable, StyleSheet, Text, View, type StyleProp, type ViewStyle } from 'react-native';

import { holdSides } from '../../modules/nuzky-engine';
import { useReducedMotion } from '../phone';
import { FIXED_TEXT, LARGE_TEXT, color, font } from '../theme';
import { Button } from '../ui';

export const GLIDE = Easing.bezier(0.32, 0.72, 0, 1);

/** The most of a side Android lets an app keep for itself. */
const HELD = 200;

/** Android: a swipe that starts at the screen's side around `y` is Nuzky's and not the system's Back, until the answer runs. */
export function holdSidesAround(y: number) {
  if (Platform.OS !== 'android') return;
  holdSides(y - HELD / 2, y + HELD / 2).catch(() => {});
  return () => void holdSides(0, 0).catch(() => {});
}

/** One part of a question: it comes in a moment after the part before it. */
export function Rise({ order, style, children }: { order: number; style?: StyleProp<ViewStyle>; children: ReactNode }) {
  const calm = useReducedMotion();
  const [shown] = useState(() => new Animated.Value(0));
  useEffect(() => {
    const comes = Animated.timing(shown, { toValue: 1, duration: 340, delay: order * 36, easing: GLIDE, useNativeDriver: true });
    comes.start();
    return () => comes.stop();
  }, [shown, order]);
  const translateY = calm ? 0 : shown.interpolate({ inputRange: [0, 1], outputRange: [12, 0] });
  return <Animated.View style={[style, { opacity: shown, transform: [{ translateY }] }]}>{children}</Animated.View>;
}

export function Heading({ children }: { children: string }) {
  return (
    <Text accessibilityRole="header" maxFontSizeMultiplier={LARGE_TEXT} style={styles.heading}>
      {children}
    </Text>
  );
}

export const Continue = ({ onPress }: { onPress: () => void }) => <Button label="Continue" onPress={onPress} />;

/** A button of the same size as the main one that asks for nothing. */
export function Quiet({ label, onPress, filled, strong, style }: { label: string; onPress: () => void; filled?: boolean; strong?: boolean; style?: StyleProp<ViewStyle> }) {
  return (
    <Pressable
      accessibilityRole="button"
      onPress={onPress}
      style={({ pressed }) => [styles.quiet, filled && styles.filled, style, pressed && styles.pressed]}>
      <Text numberOfLines={1} adjustsFontSizeToFit maxFontSizeMultiplier={LARGE_TEXT} style={[styles.quietLabel, strong && styles.strong]}>
        {label}
      </Text>
    </Pressable>
  );
}

export function Skip({ top, right, onPress }: { top: number; right: number; onPress: () => void }) {
  return (
    <Pressable
      accessibilityRole="button"
      hitSlop={6}
      onPress={onPress}
      style={({ pressed }) => [styles.skip, { top, right: 15 + right }, pressed && styles.pressed]}>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.skipLabel}>
        Skip setup
      </Text>
    </Pressable>
  );
}

/** Takes what room is left, its content in the middle of it. */
export const Room = ({ children, style }: { children?: ReactNode; style?: StyleProp<ViewStyle> }) => (
  <View style={[styles.room, style]}>{children}</View>
);

const styles = StyleSheet.create({
  heading: { color: color.fg, fontFamily: font.bold, fontSize: 28, lineHeight: 32, letterSpacing: -0.9 },
  quiet: { minHeight: 48, borderRadius: 26, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 16 },
  filled: { minHeight: 52, backgroundColor: '#ffffff14' },
  quietLabel: { color: color.fg, fontFamily: font.medium, fontSize: 16 },
  strong: { fontFamily: font.semibold },
  pressed: { opacity: 0.7 },
  skip: {
    position: 'absolute',
    height: 44,
    paddingHorizontal: 16,
    borderRadius: 22,
    borderWidth: 1,
    borderColor: '#ffffff29',
    backgroundColor: '#0b0b0dcc',
    justifyContent: 'center',
  },
  skipLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
  room: { flexGrow: 1, justifyContent: 'center' },
});
