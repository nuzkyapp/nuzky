import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Animated, Easing, Text, type StyleProp, type TextStyle, type ViewProps, type ViewStyle } from 'react-native';

import { FIXED_TEXT } from '../theme';
import { useReducedMotion } from '../phone';

export const EASE = Easing.bezier(0.32, 0.72, 0, 1);
export const MOVE_MS = 480;
/** When what belongs to the new place shows, after a movement began. */
export const AFTER_MOVE_MS = 200;
const ARRIVE_MS = 320;
const FADE_MS = 160;
/** How much later each next thing arrives. */
const STAGGER_MS = 35;
const RISE = 10;

export type Rect = { left: number; top: number; width: number; height: number };

/** A value that runs to `to` whenever it changes, on the native side, from wherever it is then. It starts a frame later, once
 * what came with the change is on screen, so nothing moves over what is about to go. */
export function useSlid(to: number) {
  const still = useReducedMotion();
  const [value] = useState(() => new Animated.Value(to));
  const last = useRef(to);
  useEffect(() => {
    if (last.current === to) return;
    const frame = requestAnimationFrame(() => {
      last.current = to;
      if (still) value.setValue(to);
      else Animated.timing(value, { toValue: to, duration: MOVE_MS, easing: EASE, useNativeDriver: true }).start();
    });
    return () => cancelAnimationFrame(frame);
  }, [to, still, value]);
  return value;
}

/** How `rect` differs from the place `base` something is laid out at. */
const awayFrom = (base: Rect, rect: Rect) => ({
  x: rect.left + rect.width / 2 - base.left - base.width / 2,
  y: rect.top + rect.height / 2 - base.top - base.height / 2,
  scale: base.width && base.height ? Math.max(rect.width / base.width, rect.height / base.height) : 1,
});

/**
 * Shows what is laid out at `base` at `rect`, and slides it there when that changes. The layout itself never changes, only
 * the transform, so no frame can show a new layout without the transform that holds it in the old place. `children` get the corner radius that looks like `radius` at the size shown.
 */
export function Slide({
  base,
  rect = base,
  radius = 0,
  children,
  style,
  ...rest
}: Omit<ViewProps, 'children'> & {
  base: Rect;
  rect?: Rect;
  radius?: number;
  children: (radius: Animated.AnimatedNode) => ReactNode;
}) {
  const at = awayFrom(base, rect);
  const x = useSlid(at.x);
  const y = useSlid(at.y);
  const scale = useSlid(at.scale);
  const [corner] = useState(() => Animated.divide(radius, scale));
  return (
    <Animated.View {...rest} style={[style, { transform: [{ translateX: x }, { translateY: y }, { scale }] }]}>
      {children(corner)}
    </Animated.View>
  );
}

/** Slides up or down by `by` points from where it is laid out. */
export function Shift({ by, style, ...rest }: ViewProps & { by: number }) {
  const translateY = useSlid(by);
  return <Animated.View {...rest} style={[style, { transform: [{ translateY }] }]} />;
}

/** Fades out at once and in again `AFTER_MOVE_MS` after a movement began, keeping its place. */
export function Reveal({
  shown,
  style,
  ...rest
}: ViewProps & { shown: boolean }) {
  const [opacity] = useState(() => new Animated.Value(shown ? 1 : 0));
  const first = useRef(true);
  useEffect(() => {
    if (first.current) return void (first.current = false);
    Animated.timing(opacity, {
      toValue: shown ? 1 : 0,
      duration: shown ? FADE_MS : 90,
      delay: shown ? AFTER_MOVE_MS : 0,
      useNativeDriver: true,
    }).start();
  }, [shown, opacity]);
  return (
    <Animated.View
      {...rest}
      pointerEvents={shown ? 'box-none' : 'none'}
      accessibilityElementsHidden={!shown}
      importantForAccessibility={shown ? 'auto' : 'no-hide-descendants'}
      style={[style, { opacity }]}
    />
  );
}

/** Fades in when it mounts, so pictures that still load do not blink; without `on` it is just there. */
export function Fade({ on, style, children }: { on: boolean; style?: StyleProp<ViewStyle>; children: ReactNode }) {
  const [opacity] = useState(() => new Animated.Value(on ? 0 : 1));
  useEffect(() => {
    if (on) Animated.timing(opacity, { toValue: 1, duration: FADE_MS, delay: 60, useNativeDriver: true }).start();
  }, [on, opacity]);
  return <Animated.View style={[style, { opacity }]}>{children}</Animated.View>;
}

/** A frame that came later than this after the one before it says the screen is still being built. */
const LATE_MS = 40;
const LONGEST_WAIT_MS = 600;

/** False from `waits` until the frames come on time, so a movement over a screen that is being built does not skip its start. */
export function useCalm(waits: boolean) {
  const [calm, setCalm] = useState(!waits);
  useEffect(() => {
    if (calm) return;
    const began = Date.now();
    let [last, onTime] = [began, 0];
    let frame = 0;
    const tick = () => {
      const now = Date.now();
      onTime = now - last < LATE_MS ? onTime + 1 : 0;
      last = now;
      if (onTime >= 3 || now - began > LONGEST_WAIT_MS) return setCalm(true);
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [calm]);
  return calm;
}

/** Covers what is under it and lets it through once the picture travels over it, which `lifts` says. */
export function Veil({ lifts, style }: { lifts: boolean; style: StyleProp<ViewStyle> }) {
  const [opacity] = useState(() => new Animated.Value(1));
  useEffect(() => {
    if (lifts) Animated.timing(opacity, { toValue: 0, duration: 260, delay: 140, useNativeDriver: true }).start();
  }, [lifts, opacity]);
  return <Animated.View pointerEvents="none" style={[style, { opacity }]} />;
}

/** Comes in from a little below, the `order`th of what comes with it; with Reduce Motion it only fades in. */
export function Arrive({
  order = 0,
  after = 0,
  style,
  pointerEvents,
  children,
}: {
  pointerEvents?: ViewProps['pointerEvents'];
  order?: number;
  after?: number;
  style?: StyleProp<ViewStyle>;
  children: ReactNode;
}) {
  const still = useReducedMotion();
  const [shown] = useState(() => new Animated.Value(0));
  useEffect(() => {
    const animation = Animated.timing(shown, {
      toValue: 1,
      duration: still ? FADE_MS : ARRIVE_MS,
      delay: still ? 0 : after + order * STAGGER_MS,
      easing: EASE,
      useNativeDriver: true,
    });
    animation.start();
    return () => animation.stop();
  }, [shown, still, after, order]);
  const translateY = still ? 0 : shown.interpolate({ inputRange: [0, 1], outputRange: [RISE, 0] });
  return (
    <Animated.View pointerEvents={pointerEvents} style={[style, { opacity: shown, transform: [{ translateY }] }]}>
      {children}
    </Animated.View>
  );
}

/** A value that breathes between 0 and 1, resting at 1 with Reduce Motion. */
export function useBreath(on: boolean, ms = 1400) {
  const still = useReducedMotion();
  const [breath] = useState(() => new Animated.Value(1));
  useEffect(() => {
    if (!on || still) return breath.setValue(1);
    const half = (toValue: number) =>
      Animated.timing(breath, { toValue, duration: ms, easing: Easing.inOut(Easing.sin), useNativeDriver: true });
    const loop = Animated.loop(Animated.sequence([half(0), half(1)]));
    loop.start();
    return () => loop.stop();
  }, [on, still, breath, ms]);
  return breath;
}

/** A number that counts to where it is now instead of jumping there. */
export function Counted({ value, text, style }: { value: number; text: (value: number) => string; style: StyleProp<TextStyle> }) {
  const still = useReducedMotion();
  const [shown, setShown] = useState(value);
  const from = useRef(value);
  useEffect(() => {
    const start = from.current;
    from.current = value;
    if (still || start === value) return setShown(value);
    const began = Date.now();
    let frame = 0;
    const tick = () => {
      const t = Math.min(1, (Date.now() - began) / MOVE_MS);
      setShown(start + (value - start) * (1 - (1 - t) ** 3));
      if (t < 1) frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [value, still]);
  return (
    <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={style}>
      {text(shown)}
    </Text>
  );
}
