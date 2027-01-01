import type { ReactNode } from 'react';
import { StyleSheet, View } from 'react-native';
import Svg from 'react-native-svg';

import type { Pt } from '../../../src/lib/hit';
import { Preview } from '../engine';

const SIZE = 104;
const ZOOM = 2.5;
/** How far over the finger its middle stands. */
const AWAY = 92;
/** Nearer than this the finger would cover it. */
const CLEAR = 84;

type Box = { width: number; height: number };
type Place = { k: number; ox: number; oy: number; cw: number; ch: number };

/**
 * What is under the finger at `at`, larger and beside it: the picture of the preview, which lies in `box` at `place`, and
 * what `draw` draws over it, which gets where a point of the box is in the loupe.
 */
export function Loupe({ at, box, place, draw }: { at: Pt; box: Box; place: Place; draw: (zoomed: (p: Pt) => Pt) => ReactNode }) {
  const { k, ox, oy, cw, ch } = place;
  const half = SIZE / 2;
  const within = (v: number, size: number) => Math.max(half, Math.min(size - half, v));
  const over: Pt = [within(at[0], box.width), within(at[1] - AWAY, box.height)];
  const covered = at[1] - over[1] < CLEAR;
  const [x, y] = covered ? [within(at[0] + (at[0] > box.width / 2 ? -AWAY : AWAY), box.width), over[1]] : over;
  const zoomed = ([px, py]: Pt): Pt => [half + (px - at[0]) * ZOOM, half + (py - at[1]) * ZOOM];
  const [left, top] = zoomed([ox, oy]);
  return (
    <View pointerEvents="none" style={[styles.edge, { left: x - half, top: y - half }]}>
      <View style={styles.glass}>
        <Preview style={{ position: 'absolute', left, top, width: cw * k * ZOOM, height: ch * k * ZOOM }} />
        <Svg style={StyleSheet.absoluteFill}>{draw(zoomed)}</Svg>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  edge: {
    position: 'absolute',
    width: SIZE,
    height: SIZE,
    borderRadius: SIZE / 2,
    borderWidth: 1,
    borderColor: '#000000a0',
  },
  glass: {
    flex: 1,
    borderRadius: SIZE / 2,
    borderWidth: 2,
    borderColor: '#fff',
    backgroundColor: '#000',
    overflow: 'hidden',
  },
});
