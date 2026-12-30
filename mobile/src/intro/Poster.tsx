import { Image, type ImageRef } from 'expo-image';
import { useEffect, useState } from 'react';
import { Animated, StyleSheet } from 'react-native';

import { listen } from '../../modules/nuzky-engine';
import { useIntro } from '../intro';
import { MOVE_MS } from './motion';

const FADE_MS = 160;
/** A preview that draws nothing for this long shows as it is. */
const LONGEST_MS = 6000;

/** The picture the video was picked by, over the preview until that draws its first frame; it stays while it travels, until
 * `landed`. */
export function Poster({ picture, landed }: { picture: ImageRef; landed: boolean }) {
  const [gone, setGone] = useState(false);
  const [opacity] = useState(() => new Animated.Value(1));
  useEffect(() => {
    const go = () => setGone(true);
    const drawn = listen((kind) => kind === 'frame' && go());
    const late = setTimeout(go, LONGEST_MS);
    return () => {
      drawn.remove();
      clearTimeout(late);
    };
  }, []);
  useEffect(() => {
    if (gone) Animated.timing(opacity, { toValue: 0, duration: FADE_MS, useNativeDriver: true }).start();
  }, [gone, opacity]);
  useEffect(() => {
    if (!gone || !landed) return;
    const over = setTimeout(() => useIntro.setState({ opening: null }), MOVE_MS);
    return () => clearTimeout(over);
  }, [gone, landed]);
  return (
    <Animated.View style={[StyleSheet.absoluteFill, { opacity }]}>
      <Image source={picture} style={StyleSheet.absoluteFill} contentFit="cover" />
    </Animated.View>
  );
}
