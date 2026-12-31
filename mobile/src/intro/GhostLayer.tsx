import { useEffect, useMemo, useState } from 'react';
import { Animated, Pressable, StyleSheet, Text, View } from 'react-native';
import Svg, { Rect } from 'react-native-svg';

import type { CaptionGhost, PauseGhost } from '../../../src/lib/types';
import type { Over } from '../editor/Timeline';
import { useEngine } from '../engine';
import { useReducedMotion } from '../phone';
import { FIXED_TEXT, color, font, time } from '../theme';
import { seconds } from '../intro';
import { AFTER_MOVE_MS, EASE, useBreath } from './motion';

const DRAW_MS = 420;
const WORD_MS = 90;

/** What a screen reader says of a pause: "Pause, 1.6 seconds at 0:11, will be cut". */
export const pauseLabel = ({ startUs, endUs }: Pick<PauseGhost, 'startUs' | 'endUs'>, what = 'will be cut') =>
  `Pause, ${((endUs - startUs) / 1e6).toFixed(1)} seconds at ${time(startUs)}, ${what}`;

/** A dashed outline that follows the rounded corners, which a dashed border does not on Android. */
export function Dashed({
  width,
  height,
  radius,
  stroke = '#ffffff',
  thick = 2,
  fill = 'none',
  dash = '5 4',
}: {
  width: number;
  height: number;
  radius: number;
  stroke?: string;
  thick?: number;
  fill?: string;
  dash?: string;
}) {
  if (width <= thick || height <= thick) return null;
  return (
    <Svg width={width} height={height} style={StyleSheet.absoluteFill}>
      <Rect
        x={thick / 2}
        y={thick / 2}
        width={width - thick}
        height={height - thick}
        rx={radius}
        fill={fill}
        stroke={stroke}
        strokeWidth={thick}
        strokeDasharray={dash}
      />
    </Svg>
  );
}

/** Uncovers what is in it from its left edge, once. */
function useDrawn(width: number, delay = 0) {
  const still = useReducedMotion();
  const [drawn] = useState(() => new Animated.Value(0));
  useEffect(() => {
    Animated.timing(drawn, { toValue: 1, duration: still ? 160 : DRAW_MS, delay, easing: EASE, useNativeDriver: true }).start();
  }, [drawn, still, delay]);
  return useMemo(() => {
    const slide = (from: number) => [{ translateX: still ? 0 : drawn.interpolate({ inputRange: [0, 1], outputRange: [from, 0] }) }];
    return { cover: { opacity: still ? drawn : 1, transform: slide(-width) }, inside: { transform: slide(width) } };
  }, [drawn, still, width]);
}

function Pause({
  ghost,
  next,
  chosen,
  left,
  width,
  top,
  height,
  onPress,
}: {
  ghost: PauseGhost;
  next: boolean;
  chosen: boolean;
  left: number;
  width: number;
  top: number;
  height: number;
  onPress?: () => void;
}) {
  const { cover, inside } = useDrawn(width);
  const breath = useBreath(next && !chosen);
  const label = (
    <Text maxFontSizeMultiplier={FIXED_TEXT} style={[styles.length, !next && styles.lengthLater]}>
      −{seconds(ghost.endUs - ghost.startUs)}
    </Text>
  );
  const body = (
    <>
      <Animated.View style={[StyleSheet.absoluteFill, { opacity: breath.interpolate({ inputRange: [0, 1], outputRange: [0.45, 1] }) }]}>
        {chosen ? (
          <View style={styles.chosen} />
        ) : (
          <Dashed width={width} height={height} radius={4} thick={next ? 2 : 1.25} stroke={next ? '#ffffff' : '#ffffff80'} />
        )}
      </Animated.View>
      {width > 44 && label}
    </>
  );
  return (
    <View
      accessible
      accessibilityRole={onPress ? 'button' : 'text'}
      accessibilityLabel={pauseLabel(ghost, onPress && 'can be cut')}
      onAccessibilityTap={onPress}
      pointerEvents={onPress ? 'box-none' : 'none'}
      style={[styles.window, { left, top, width, height }]}>
      <Animated.View style={[styles.window, styles.filled, cover]}>
        <Animated.View style={[styles.window, styles.filled, styles.middle, !chosen && (next ? styles.dark : styles.darkLater), inside]}>
          {onPress ? (
            <Pressable accessible={false} onPress={onPress} style={[StyleSheet.absoluteFill, styles.middle]}>
              {body}
            </Pressable>
          ) : (
            body
          )}
        </Animated.View>
      </Animated.View>
    </View>
  );
}

/** The pauses that can be cut, drawn over the main track. They are on screen only. */
export function PauseGhosts({
  ghosts,
  chosen,
  listening,
  heardUntilUs,
  endUs,
  place: { x, view, main },
  onPress,
}: {
  ghosts: PauseGhost[];
  /** The playhead runs over the video and uncovers what was heard under it. */
  listening?: boolean;
  /** The one that is selected, cut at its start already. */
  chosen?: string;
  /** How far the video was listened to; the rest is dim. */
  heardUntilUs?: number;
  endUs: number;
  place: Over;
  onPress?: (ghost: PauseGhost) => void;
}) {
  const ranUs = useEngine((s) => (listening ? s.transport.tUs : Infinity));
  const until = Math.min(heardUntilUs ?? endUs, ranUs);
  const deaf = until < endUs ? Math.max(x(until), view[0]) : null;
  return (
    <>
      {deaf !== null && (
        <View
          pointerEvents="none"
          style={[styles.deaf, { left: deaf, width: Math.max(0, Math.min(x(endUs), view[1]) - deaf), top: main.top, height: main.height }]}
        />
      )}
      {ghosts.map((ghost, i) => {
        const left = x(ghost.startUs) + 1;
        const width = x(ghost.endUs) - x(ghost.startUs) - 2;
        if (width < 3 || ghost.endUs > ranUs || left > view[1] || left + width < view[0]) return null;
        return (
          <Pause
            key={ghost.key}
            ghost={ghost}
            next={i === 0}
            chosen={ghost.key === chosen}
            left={left}
            width={width}
            top={main.top}
            height={main.height}
            onPress={onPress && (() => onPress(ghost))}
          />
        );
      })}
    </>
  );
}

/** The captions the words would get, over the main track: dashed until a style makes them real, one word after another. */
export function CaptionGhosts({ words, real, place: { x, view, main, above } }: { words: CaptionGhost[]; real: boolean; place: Over }) {
  const shown = words.filter((w) => x(w.startUs) < view[1] && x(w.endUs) > view[0]);
  return (
    <View pointerEvents="none" style={StyleSheet.absoluteFill}>
      {shown.map((ghost, i) => (
        <Waiting
          key={ghost.startUs}
          text={ghost.text}
          real={real}
          order={i}
          left={x(ghost.startUs)}
          width={Math.max(4, x(ghost.endUs) - x(ghost.startUs) - 2)}
          top={main.top}
          height={above - 6}
        />
      ))}
    </View>
  );
}

function Waiting({
  text,
  real,
  order,
  left,
  width,
  top,
  height,
}: {
  text: string;
  real: boolean;
  order: number;
  left: number;
  width: number;
  top: number;
  height: number;
}) {
  const still = useReducedMotion();
  const { cover, inside } = useDrawn(width, AFTER_MOVE_MS);
  const [solid] = useState(() => new Animated.Value(0));
  useEffect(() => {
    if (!real) return solid.setValue(0);
    Animated.timing(solid, { toValue: 1, duration: 220, delay: still ? 0 : order * WORD_MS, useNativeDriver: true }).start();
  }, [real, order, solid, still]);
  return (
    <View
      accessible
      accessibilityLabel={text ? `Caption waiting: ${text}` : 'A caption will be here'}
      style={[styles.window, { left, top, width, height }]}>
      <Animated.View style={[styles.window, styles.filled, cover]}>
        <Animated.View style={[styles.window, styles.filled, styles.caption, inside]}>
          <Dashed width={width} height={height} radius={6} thick={1.25} stroke="#b9a3f0" fill="#4b3a8040" />
          <Animated.View style={[StyleSheet.absoluteFill, styles.solid, { opacity: solid }]} />
          <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.words, real && styles.wordsReal]}>
            {text}
          </Text>
        </Animated.View>
      </Animated.View>
    </View>
  );
}

const styles = StyleSheet.create({
  window: { position: 'absolute', overflow: 'hidden' },
  filled: { left: 0, right: 0, top: 0, bottom: 0 },
  middle: { alignItems: 'center', justifyContent: 'center' },
  dark: { backgroundColor: '#060607d9', borderRadius: 4 },
  darkLater: { backgroundColor: '#060607b3', borderRadius: 4 },
  chosen: { ...StyleSheet.absoluteFill, borderWidth: 2, borderColor: '#ffffff', borderRadius: 6, backgroundColor: '#06060799' },
  length: { color: '#ffffff', fontFamily: font.semibold, fontSize: 12, fontVariant: ['tabular-nums'] },
  lengthLater: { color: '#c9c9cf' },
  deaf: { position: 'absolute', backgroundColor: '#060607a6', borderTopRightRadius: 6, borderBottomRightRadius: 6 },
  caption: { justifyContent: 'center', paddingHorizontal: 7 },
  solid: { backgroundColor: color.captions, borderRadius: 6, borderWidth: 1, borderColor: '#ffffff1f' },
  words: { color: '#d8ccf7', fontFamily: font.medium, fontSize: 12, letterSpacing: -0.25 },
  wordsReal: { color: '#ffffff' },
});
