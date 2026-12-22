import * as Haptics from 'expo-haptics';
import { Image } from 'expo-image';
import { CircleAlert } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { ActivityIndicator, Keyboard, PanResponder, Pressable, StyleSheet, Text, View, type GestureResponderEvent } from 'react-native';

import { coverFormat } from '../../../../src/lib/coverParts';
import type { Pt } from '../../../../src/lib/hit';
import type { Guides } from '../../../../src/lib/layerBox';
import type { Thumbnail, Transform } from '../../../../src/lib/types';
import { useEngine } from '../../engine';
import { FIXED_TEXT, color, font } from '../../theme';
import { useLock } from '../state';
import { Frame, GuideLines, MOVED_PT, SLOP_PT, dist, draggedLayer, nearQuad, travelled, type Shown } from '../placing';
import type { Drawn } from './picture';
import { choose, editCover, imagePart, placedPart, showCover, transformOfPart, useCover, type Part } from './state';

type Layer = Shown & { part: Part };

/** The parts of the cover on screen from the bottom up, as they are drawn. */
function layersOf(cover: Thumbnail, drawn: Drawn): Layer[] {
  const behind = (i: number) => !drawn.maskMissing && cover.texts[i].behind;
  const texts = (under: boolean) =>
    drawn.bounds.flatMap((b, i): Layer[] => (b && cover.texts[i] && behind(i) === under ? [{ part: i, corners: b, frame: b }] : []));
  return [
    { part: 'frame', corners: drawn.frame[0], frame: drawn.frame[1] },
    ...texts(true),
    ...drawn.overlays.flatMap((b, i): Layer[] => (b && cover.overlays?.[i] ? [{ part: imagePart(i), corners: b[0], frame: b[1] }] : [])),
    ...texts(false),
  ];
}

type Gesture = {
  part: Part;
  base: Transform;
  from: Shown;
  touches: Pt[];
  moved: boolean;
  now: Transform;
  live: Shown;
  snapped: boolean;
};

const EDGE = 12;

/**
 * The cover as it exports, with its parts under the fingers: a tap selects the topmost one, or lets the selected one go;
 * one finger moves the selected part or the text or image it starts on, and two scale and turn the selected part, else the
 * picture itself. What moves is selected with it, and one gesture is one undo step.
 */
export function CoverStage({
  cover,
  drawn,
  current,
  error,
}: {
  cover: Thumbnail;
  drawn: Drawn | null;
  current: string;
  error: string | null;
}) {
  const lock = useLock();
  const selected = useCover((s) => s.selected);
  const [box, setBox] = useState({ width: 0, height: 0 });
  const [live, setLive] = useState<(Shown & { part: Part; guides: Guides }) | null>(null);
  const { width: w, height: h, label } = coverFormat(cover.format);
  const k = Math.max(0, Math.min((box.width - 2 * EDGE) / w, (box.height - 2 * EDGE) / h));
  const [ox, oy] = [(box.width - w * k) / 2, (box.height - h * k) / 2];
  const ours = drawn?.format === cover.format ? drawn : null;
  const layers = ours ? layersOf(cover, ours) : [];
  const state = { cover, layers, selected, lock, k, ox, oy, w, h };
  const now = useRef(state);
  now.current = state;
  const press = useRef<{ at: Pt; hit: Layer | null; holds: boolean } | null>(null);
  const gesture = useRef<Gesture | null>(null);

  // The box stays where the fingers left it until the cover is drawn so.
  useEffect(() => {
    if (!gesture.current && drawn?.of === current) setLive(null);
  }, [drawn, current]);

  const touchesOf = (e: GestureResponderEvent) => e.nativeEvent.touches.map((t): Pt => [t.pageX, t.pageY]);

  const hold = (part: Part, touches: Pt[]): Gesture | null => {
    const { cover, layers, lock } = now.current;
    if (lock) {
      useEngine.setState({ error: lock });
      return null;
    }
    const base = transformOfPart(cover, part);
    const from = live?.part === part ? live : layers.find((l) => l.part === part);
    if (!base || !from) return null;
    return { part, base, from, touches, moved: false, now: base, live: from, snapped: false };
  };
  const held = useRef(hold);
  held.current = hold;

  const begin = (e: GestureResponderEvent) => {
    Keyboard.dismiss();
    const { layers, selected, k, ox, oy } = now.current;
    const touches = touchesOf(e);
    if (touches.length >= 2) {
      press.current = null;
      gesture.current = held.current(selected ?? 'frame', touches);
      return;
    }
    const at: Pt = [(e.nativeEvent.locationX - ox) / k, (e.nativeEvent.locationY - oy) / k];
    const slop = SLOP_PT / k;
    const own = layers.find((l) => l.part === selected);
    const above = layers.filter((l) => l.part !== 'frame');
    const hit =
      above.findLast((l) => nearQuad(at, l.corners, 0)) ??
      above.findLast((l) => nearQuad(at, l.corners, slop)) ??
      layers.find((l) => l.part === 'frame' && nearQuad(at, l.corners, 0)) ??
      null;
    press.current = { at: touches[0], hit, holds: !!own && nearQuad(at, own.corners, slop) };
  };

  const move = (e: GestureResponderEvent) => {
    const touches = touchesOf(e);
    const p = press.current;
    if (p) {
      if (touches.length === 1 && dist(touches[0], p.at) <= MOVED_PT) return;
      press.current = null;
      gesture.current = grab(p, touches);
    }
    const g = gesture.current;
    if (!g) return;
    if (touches.length !== g.touches.length) return void Object.assign(g, { base: g.now, from: g.live, touches });
    if (!g.moved && !touches.some((t, i) => dist(t, g.touches[i]) > MOVED_PT)) return;
    if (!g.moved && now.current.selected !== g.part) choose(g.part);
    g.moved = true;
    const { k, w, h } = now.current;
    const { live, guides, snapped, now: place } = draggedLayer(g.base, g.from, travelled(g.touches, touches, k), [w, h], k);
    if (snapped && !g.snapped) Haptics.selectionAsync().catch(() => {});
    Object.assign(g, { live, now: place, snapped });
    setLive({ ...live, part: g.part, guides });
    showCover(placedPart(g.part, patchOf(g)));
  };

  /** What a finger that starts to move takes: the selected part it holds, else the text or image under it. The picture
   * fills the cover, so it moves only once it is selected, or with two fingers. */
  const grab = (p: NonNullable<typeof press.current>, touches: Pt[]): Gesture | null => {
    const { selected } = now.current;
    const start = touches.length === 1 ? [p.at] : touches;
    if (touches.length >= 2) return held.current(selected ?? 'frame', start);
    if (p.holds && selected !== null) return held.current(selected, start);
    return p.hit && p.hit.part !== 'frame' ? held.current(p.hit.part, start) : null;
  };

  const end = (e: GestureResponderEvent | null) => {
    const p = press.current;
    const g = gesture.current;
    press.current = gesture.current = null;
    if (p) {
      if (e) tap(p.hit?.part ?? null);
      return;
    }
    if (!g?.moved) return setLive(null);
    setLive((l) => l && { ...l, guides: { x: [], y: [] } });
    editCover(placedPart(g.part, patchOf(g))).then((after) => {
      if (!after && !gesture.current) setLive(null);
    });
  };

  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => now.current.k > 0 && now.current.layers.length > 0,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: begin,
      onPanResponderMove: move,
      onPanResponderRelease: end,
      onPanResponderTerminate: () => end(null),
    }),
  ).current;

  const shown = live?.part === selected ? live : layers.find((l) => l.part === selected);
  const toScreen = ([x, y]: Pt): Pt => [ox + x * k, oy + y * k];
  return (
    <View style={styles.stage} onLayout={(e) => setBox(e.nativeEvent.layout)} {...responder.panHandlers}>
      <View
        pointerEvents="none"
        accessible
        accessibilityRole="image"
        accessibilityLabel={[label, ...cover.texts.map((t) => t.text)].join(', ')}
        style={[styles.picture, { left: ox, top: oy, width: w * k, height: h * k }]}>
        {ours && <Image source={{ uri: `file://${ours.path}` }} cachePolicy="none" contentFit="fill" style={StyleSheet.absoluteFill} />}
        {!ours && !error && <ActivityIndicator color={color.fg} />}
        {error && (
          <View style={styles.error}>
            <CircleAlert size={18} color={color.danger} />
            <Text accessibilityRole="alert" style={styles.errorText}>
              {error}
            </Text>
          </View>
        )}
        <View style={styles.rim} />
      </View>
      {shown && <Frame corners={shown.corners.map(toScreen)} />}
      {live && <GuideLines guides={live.guides} size={[w, h]} k={k} ox={ox} oy={oy} />}
    </View>
  );
}

const patchOf = ({ now: { x, y, scale, rotation } }: Gesture) => ({ x, y, scale, rotation });

/** Selects what was tapped; tapping the selected text again opens its words, and any other selected part lets go of it. */
function tap(part: Part | null) {
  const { selected } = useCover.getState();
  if (part !== selected) choose(part);
  else if (typeof part === 'number') useCover.setState({ typing: true });
  else choose(null);
}

/** What the cover on screen waits for, at its top, with one way on. */
export function StatusChip({ text, action, onAction, failed }: { text: string; action?: string; onAction?: () => void; failed?: boolean }) {
  return (
    <View accessibilityLiveRegion="polite" style={styles.chip}>
      {failed && <CircleAlert size={14} color={color.danger} />}
      <Text numberOfLines={2} maxFontSizeMultiplier={FIXED_TEXT} style={styles.chipLabel}>
        {text}
      </Text>
      {action && (
        <Pressable accessibilityRole="button" hitSlop={{ top: 10, bottom: 10, left: 6, right: 10 }} onPress={onAction}>
          <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.chipAction}>
            {action}
          </Text>
        </Pressable>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  stage: { flex: 1, backgroundColor: color.stage, overflow: 'hidden' },
  picture: { position: 'absolute', alignItems: 'center', justifyContent: 'center', borderRadius: 10, overflow: 'hidden' },
  rim: { ...StyleSheet.absoluteFill, borderRadius: 10, borderWidth: 1, borderColor: '#ffffff1a' },
  error: {
    ...StyleSheet.absoluteFill,
    alignItems: 'center',
    justifyContent: 'center',
    gap: 8,
    padding: 20,
    backgroundColor: '#000000cc',
  },
  errorText: { color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18, textAlign: 'center' },
  chip: {
    maxWidth: '92%',
    minHeight: 32,
    borderRadius: 16,
    paddingHorizontal: 12,
    paddingVertical: 6,
    gap: 8,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: '#1c1c20e6',
    borderWidth: 1,
    borderColor: color.rim,
  },
  chipLabel: { flexShrink: 1, color: color.fg, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
  chipAction: { color: color.accent, fontFamily: font.semibold, fontSize: 12 },
});
