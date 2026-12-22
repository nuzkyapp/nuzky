import { StyleSheet, View } from 'react-native';

import type { Pt } from '../../../src/lib/hit';
import { centreOf, guidesOf, rotateAbout, snapBy, type Guides } from '../../../src/lib/layerBox';
import type { Transform } from '../../../src/lib/types';
import { color } from '../theme';

/** What fingers on a picture do to a layer of it, in the preview and on a cover alike: positions are the picture's own
 * pixels, `k` points each. */

/** How near an edge or the middle a dragged layer snaps to it. */
export const SNAP_PT = 8;
/** How far from a layer a finger still takes it. */
export const SLOP_PT = 14;
/** How far a finger moves before it drags. */
export const MOVED_PT = 4;
const ROTATE_SNAP = 4;

export const dist = (a: Pt, b: Pt) => Math.hypot(b[0] - a[0], b[1] - a[1]);
export const angleOf = (a: Pt, b: Pt) => (Math.atan2(b[1] - a[1], b[0] - a[0]) * 180) / Math.PI;
export const middle = (a: Pt, b: Pt): Pt => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
export const near = (v: number, to: number, by: number) => (Math.abs(v - to) < by ? to : v);

/** An angle in −180 to 180, pulled onto the quarter turn it is almost at. */
export function turned(angle: number, snap: boolean) {
  const kept = ((((angle + 180) % 360) + 360) % 360) - 180;
  return snap ? near(kept, Math.round(kept / 90) * 90, ROTATE_SNAP) : kept;
}

export function toSegment(p: Pt, a: Pt, b: Pt) {
  const len = dist(a, b) ** 2 || 1;
  const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1])) / len));
  return dist(p, [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
}

/** Whether `p` is inside the convex quad or within `slop` of its edges, so a finger finds a thin text. */
export function nearQuad(p: Pt, q: Pt[], slop: number) {
  let sign = 0;
  let inside = true;
  for (let i = 0; i < 4; i++) {
    const [a, b] = [q[i], q[(i + 1) % 4]];
    const cross = Math.sign((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]));
    if (cross !== 0 && sign !== 0 && cross !== sign) inside = false;
    if (cross !== 0) sign = cross;
  }
  return inside || q.some((a, i) => toSegment(p, a, q[(i + 1) % 4]) <= slop);
}

/** The box `q` with every side moved out by `by`. */
export function outset(q: Pt[], by: number): Pt[] {
  const towards = (a: Pt, b: Pt): Pt => {
    const length = dist(a, b) || 1;
    return [((b[0] - a[0]) / length) * by, ((b[1] - a[1]) / length) * by];
  };
  const [u, v] = [towards(q[0], q[1]), towards(q[0], q[3])];
  const [along, down] = [
    [-1, 1, 1, -1],
    [-1, -1, 1, 1],
  ];
  return q.map(([x, y], i): Pt => [x + along[i] * u[0] + down[i] * v[0], y + along[i] * u[1] + down[i] * v[1]]);
}

/** Where a layer is, as the engine drew it or as the fingers have it: the visible part and the whole of it. */
export type Shown = { corners: Pt[]; frame: Pt[] };

/** How far the fingers went: along the picture, how much further apart they are, and by which angle they turned. */
export type Travel = { two: boolean; dx: number; dy: number; ratio: number; angle: number };

export function travelled(from: Pt[], to: Pt[], k: number): Travel {
  const two = to.length >= 2;
  const [m, m0] = two ? [middle(to[0], to[1]), middle(from[0], from[1])] : [to[0], from[0]];
  return {
    two,
    dx: (m[0] - m0[0]) / k,
    dy: (m[1] - m0[1]) / k,
    ratio: two ? dist(to[0], to[1]) / Math.max(1, dist(from[0], from[1])) : 1,
    angle: two ? angleOf(to[0], to[1]) - angleOf(from[0], from[1]) : 0,
  };
}

/**
 * Where a layer at `base`, drawn at `from` in a picture of `size`, is once the fingers went `by`: moved, and with two
 * fingers scaled and turned about its centre, snapping to the picture's edges and middle and to quarter turns.
 */
export function draggedLayer(base: Transform, from: Shown, by: Travel, size: Pt, k: number) {
  const [w, h] = size;
  const scale = Math.max(0.1, Math.min(10, base.scale * by.ratio));
  const rotation = turned(base.rotation + by.angle, by.two);
  const pivot: Pt = [w * (0.5 + base.x), h * (0.5 + base.y)];
  const grown = scale / base.scale;
  const place = (dx: number, dy: number) => (p: Pt) => {
    const scaled: Pt = [pivot[0] + (p[0] - pivot[0]) * grown, pivot[1] + (p[1] - pivot[1]) * grown];
    const [x, y] = rotateAbout(scaled, pivot, rotation - base.rotation);
    return [x + dx, y + dy] as Pt;
  };
  const each = (v: Pt) => from.corners.map(() => v);
  const at = from.corners.map(place(by.dx, by.dy));
  const dx = by.dx + snapBy(at, each([1, 0]), size, SNAP_PT / k, true);
  const dy = by.dy + snapBy(at, each([0, 1]), size, SNAP_PT / k, true);
  const live: Shown = { corners: from.corners.map(place(dx, dy)), frame: from.frame.map(place(dx, dy)) };
  const guides = guidesOf(live.corners, each([1, 1]), size, true);
  return {
    live,
    guides,
    snapped: guides.x.length + guides.y.length > 0 || (by.two && rotation % 90 === 0 && rotation !== base.rotation),
    now: {
      ...base,
      x: Math.round((base.x + dx / w) * 10000) / 10000,
      y: Math.round((base.y + dy / h) * 10000) / 10000,
      scale: Math.round(scale * 1000) / 1000,
      rotation: Math.round(rotation * 10) / 10,
    },
  };
}

/** A white outline with a handle at each corner, turned as the layer is; `plain` leaves the handles out. */
export function Frame({ corners, plain }: { corners: Pt[]; plain?: boolean }) {
  const [cx, cy] = centreOf(corners);
  const width = dist(corners[0], corners[1]);
  const height = dist(corners[0], corners[3]);
  const handles = [
    { left: -5, top: -5 },
    { right: -5, top: -5 },
    { left: -5, bottom: -5 },
    { right: -5, bottom: -5 },
  ];
  return (
    <View
      pointerEvents="none"
      style={[
        styles.box,
        { left: cx - width / 2, top: cy - height / 2, width, height, transform: [{ rotate: `${angleOf(corners[0], corners[1])}deg` }] },
      ]}>
      {!plain && handles.map((corner, i) => <View key={i} style={[styles.handle, corner]} />)}
    </View>
  );
}

/** The lines of a picture that starts at `ox`, `oy` a dragged layer snapped to. */
export function GuideLines({ guides, size: [w, h], k, ox, oy }: { guides: Guides; size: Pt; k: number; ox: number; oy: number }) {
  return (
    <>
      {guides.x.map((x) => (
        <View key={`x${x}`} pointerEvents="none" style={[styles.guide, { left: ox + x * k - 0.5, top: oy, width: 1, height: h * k }]} />
      ))}
      {guides.y.map((y) => (
        <View key={`y${y}`} pointerEvents="none" style={[styles.guide, { top: oy + y * k - 0.5, left: ox, height: 1, width: w * k }]} />
      ))}
    </>
  );
}

const styles = StyleSheet.create({
  box: { position: 'absolute', borderWidth: 1.5, borderColor: color.fg },
  handle: {
    position: 'absolute',
    width: 10,
    height: 10,
    borderRadius: 5,
    backgroundColor: '#fff',
    borderWidth: 1,
    borderColor: '#00000055',
  },
  guide: { position: 'absolute', backgroundColor: color.warn },
});
