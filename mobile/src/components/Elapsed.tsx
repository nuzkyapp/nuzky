import { useEffect, useState } from 'react';
import { Text, type StyleProp, type TextStyle } from 'react-native';

/** How long something has run since `start`, a time in ms. */
export function Elapsed({ start, style }: { start: number; style?: StyleProp<TextStyle> }) {
  const [, tick] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(timer);
  }, []);
  const s = Math.max(0, Math.floor((Date.now() - start) / 1000));
  return (
    <Text accessibilityElementsHidden importantForAccessibility="no" style={style}>
      {Math.floor(s / 60)}:{String(s % 60).padStart(2, '0')}
    </Text>
  );
}
