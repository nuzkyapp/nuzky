import { useRef, useState } from 'react';
import { PanResponder, StyleSheet, View } from 'react-native';

import { call, seek, useEngine } from '../../engine';
import { color, time } from '../../theme';

/** Moves the playhead over the whole of a full screen preview, which pauses under the finger. */
export function PlayheadSlider({ durationUs }: { durationUs: number }) {
  const { tUs, playing } = useEngine((s) => s.transport);
  const go = (share: number) => seek(Math.round(share * durationUs));
  return (
    <Slider
      label="Playhead"
      knob={16}
      value={durationUs ? tUs / durationUs : 0}
      text={time(tUs)}
      onChange={(v) => {
        useEngine.setState({ scrubbing: true });
        if (playing) call('pause').catch(() => {});
        go(v);
      }}
      onDone={(v) => {
        go(v);
        useEngine.setState({ scrubbing: false });
      }}
    />
  );
}

type Props = {
  /** 0 to 1 along the track. */
  value: number;
  onChange: (value: number) => void;
  /** Where the finger let go, the value to keep as one edit. */
  onDone: (value: number) => void;
  /** A swipe of a screen reader moved it one step; several in a row are one edit. Without it each is a drag. */
  onStep?: (value: number) => void;
  disabled?: boolean;
  knob?: number;
  /** Where 0 lies along the track of a range with both signs: the fill runs from there to the knob, and a tick marks it. */
  origin?: number;
  /** A CSS gradient of what the slider changes, drawn as the track in place of the fill. */
  tint?: string;
  /** Only the finger's way, over something that shows the value itself. */
  bare?: boolean;
  label: string;
  /** The value a screen reader says. */
  text?: string;
  /** How far one swipe of a screen reader moves it, as a share of the track. */
  step?: number;
};

const clamp = (v: number) => Math.min(1, Math.max(0, v));

/** A track with an `accent` fill and a white knob, dragged or tapped anywhere along it. */
export function Slider({ value, onChange, onDone, onStep, disabled, knob = 24, origin = 0, tint, bare, label, text, step = 0.05 }: Props) {
  const [width, setWidth] = useState(0);
  const start = useRef(0);
  const last = useRef(value);
  const props = useRef({ width, onChange, onDone });
  props.current = { width, onChange, onDone };
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e) => {
        start.current = clamp(e.nativeEvent.locationX / Math.max(1, props.current.width));
        last.current = start.current;
        props.current.onChange(start.current);
      },
      onPanResponderMove: (_, g) => {
        last.current = clamp(start.current + g.dx / Math.max(1, props.current.width));
        props.current.onChange(last.current);
      },
      onPanResponderRelease: () => props.current.onDone(last.current),
      onPanResponderTerminate: () => props.current.onDone(last.current),
    }),
  ).current;
  const x = clamp(value) * width;
  const zero = origin * width;
  return (
    <View
      accessible
      accessibilityRole="adjustable"
      accessibilityLabel={label}
      accessibilityState={{ disabled }}
      accessibilityValue={text === undefined ? { min: 0, max: 100, now: Math.round(clamp(value) * 100) } : { text }}
      accessibilityActions={disabled ? [] : [{ name: 'increment' }, { name: 'decrement' }]}
      onAccessibilityAction={(e) => {
        const next = clamp(value + (e.nativeEvent.actionName === 'increment' ? step : -step));
        if (onStep) return onStep(next);
        onChange(next);
        onDone(next);
      }}
      onLayout={(e) => setWidth(e.nativeEvent.layout.width)}
      pointerEvents={disabled ? 'none' : 'auto'}
      style={[styles.track, { height: knob + 4, opacity: disabled ? 0.4 : 1 }]}
      {...responder.panHandlers}>
      {!bare && (
        <>
          {origin > 0 && <View pointerEvents="none" style={[styles.zero, { left: zero - 1 }]} />}
          <View pointerEvents="none" style={[styles.base, !!tint && { backgroundImage: tint }]} />
          {!!tint && <View pointerEvents="none" style={[styles.dimmed, { left: 0, width: Math.min(x, zero) }]} />}
          {!!tint && <View pointerEvents="none" style={[styles.dimmed, { left: Math.max(x, zero), right: 0 }]} />}
          {!tint && <View pointerEvents="none" style={[styles.fill, { left: Math.min(x, zero), width: Math.abs(x - zero) }]} />}
          <View
            pointerEvents="none"
            style={[
              styles.knob,
              { width: knob, height: knob, borderRadius: knob / 2, left: Math.min(Math.max(0, x - knob / 2), width - knob) },
            ]}
          />
        </>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  track: { justifyContent: 'center' },
  base: { height: 4, borderRadius: 2, backgroundColor: '#ffffff21' },
  dimmed: { position: 'absolute', height: 4, backgroundColor: '#18181b80' },
  zero: { position: 'absolute', width: 2, height: 18, borderRadius: 1, backgroundColor: '#ffffff4d' },
  fill: { position: 'absolute', height: 4, borderRadius: 2, backgroundColor: color.accent },
  knob: {
    position: 'absolute',
    backgroundColor: '#fff',
    shadowColor: '#000',
    shadowOpacity: 0.5,
    shadowRadius: 4,
    shadowOffset: { width: 0, height: 2 },
  },
});
