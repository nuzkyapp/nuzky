import { GLView, type ExpoWebGLRenderingContext } from 'expo-gl';
import { useIsFocused } from 'expo-router';
import { useEffect, useRef, useState } from 'react';
import { AppState, StyleSheet, View } from 'react-native';

import { message, useEngine } from '../engine';
import { PICTURES, type Film } from './film/film';
import { pictureFiles } from './film/gl';

/** The longest a frame may last for the film. It keeps the real time also on a phone that draws a few frames a second. */
const LONGEST_MS = 400;
/** How often the film waits until its frames are drawn, which happens beside this code: every frame once that takes long,
 * so frames never pile up and the picture never falls behind the questions. */
const WAIT_EVERY = 6;
const SLOW_MS = 8;
/** Beside a question only slow snow moves, for which every other frame is enough. */
const QUIET_MS = 25;

/** Shows the film and keeps it running while it is on screen. */
export function Take({ film, onReady }: { film: Film; onReady: () => void }) {
  const focused = useIsFocused();
  const [active, setActive] = useState(AppState.currentState !== 'background');
  const [drawn, setDrawn] = useState(0);
  const ready = useRef(onReady);
  ready.current = onReady;

  useEffect(() => {
    const changed = AppState.addEventListener('change', (state) => setActive(state === 'active'));
    return () => {
      changed.remove();
      film.detach();
    };
  }, [film]);

  useEffect(() => {
    if (!active || drawn === 0) return;
    let frame = 0;
    let last = 0;
    let rested = false;
    let frames = 0;
    let slow = false;
    const run = (now: number) => {
      frame = requestAnimationFrame(run);
      if (!focused && !film.busy) return;
      const ms = last ? now - last : 16;
      if (last && !film.busy && film.step > 0 && ms < QUIET_MS) return;
      last = now;
      if (!film.moves && rested) return;
      rested = !film.moves;
      film.tick(Math.min(LONGEST_MS, ms));
      film.draw();
      if (!slow && ++frames % WAIT_EVERY > 0) return;
      const from = performance.now();
      film.wait();
      slow = performance.now() - from > SLOW_MS;
    };
    frame = requestAnimationFrame(run);
    return () => cancelAnimationFrame(frame);
  }, [film, active, drawn, focused]);

  const created = async (gl: ExpoWebGLRenderingContext) => {
    try {
      film.attach(gl, await pictureFiles(PICTURES));
      film.warm();
    } catch (e) {
      film.detach();
      useEngine.setState({ error: message(e) });
    }
    setDrawn((n) => n + 1);
    if (drawn === 0) ready.current();
  };

  return (
    <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" pointerEvents="none" style={StyleSheet.absoluteFill}>
      <GLView msaaSamples={0} style={StyleSheet.absoluteFill} onContextCreate={created} />
    </View>
  );
}
