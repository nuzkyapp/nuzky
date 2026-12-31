import { Image } from 'expo-image';
import { Check, ImageOff, type LucideIcon } from 'lucide-react-native';
import { useEffect, useEffectEvent, useMemo, useState } from 'react';
import { ActivityIndicator, Animated, Easing, Pressable, StyleSheet, Text, View } from 'react-native';

import type { EditCmd, TileFrame } from '../../../src/lib/types';
import { result, sessionEpoch, useEngine } from '../engine';
import { sayWhy } from '../Messages';
import { useReducedMotion } from '../phone';
import { TeamMark } from '../team/parts';
import { FIXED_TEXT, color, font } from '../theme';
import type { Project } from '../types';
import { useLuts } from './looks';
import { SideRow } from './parts';

/** What a tile shows: the project with `cmds` applied, at `atUs`; a tile that moves plays `fromUs` to `untilUs`. */
export type Scene = { cmds: EditCmd[]; atUs: number; fromUs?: number; untilUs?: number };

export type Tile = {
  id: string;
  label: string;
  /** What a screen reader says in place of the label. */
  name?: string;
  scene?: Scene;
  /** Stands for the picture until it is drawn, and where there is none. */
  Icon?: LucideIcon;
  /** The chosen one, or the one whose settings show. */
  on: boolean;
  /** In a list that takes several: whether this one is among them. */
  checked?: boolean;
  /** It adds something to the list. */
  adds?: boolean;
  /** How many the tile shows once it is pressed, in place of a picture. */
  count?: number;
  /** The team that shares it. */
  team?: string;
  busy?: boolean;
  /** Why it cannot be pressed now, or null. */
  why?: string | null;
  onPress: () => void;
  /** What touching and holding it does. */
  hold?: { label: string; run: () => void };
};

type Size = { width: number; height: number };

/** A tile of a look, which shows the middle of the frame. */
const LOOK: Size = { width: 58, height: 76 };
/** How large a tile in the canvas's shape is, in square points, and its longest side. */
const FRAME_AREA = 9200;
const FRAME_SIDE = 128;
/** How many stills are asked for at once, so the first show while the others are drawn. */
const AT_ONCE = 4;
/** The widest strip of a tile's pictures side by side, in pixels: older phones draw no picture wider than 8192. */
const STRIP_PX = 6000;
/** The most frames the engine draws of what moves for `us`, by `MOTION_FPS` and `MAX_MOTION_FRAMES` in `crates/core/src/tiles.rs`. */
const motionFrames = (us: number) => Math.min(60, Math.ceil((us / 1e6) * (us <= 2_000_000 ? 30 : 15)));

/** The size of a tile that shows the whole frame, for what moves in it. */
export function frameTile({ canvas }: Project): Size {
  const ratio = canvas.width / canvas.height;
  const width = Math.min(FRAME_SIDE, Math.sqrt(FRAME_AREA * ratio), FRAME_SIDE * ratio);
  return { width: Math.round(width), height: Math.round(width / ratio) };
}

/**
 * The pictures of the tiles by their ids: the stills, those on screen first, then what the tiles on screen play. A tile
 * keeps the picture it has until the new one is drawn, and nothing is drawn while the video plays.
 */
function usePictures(tiles: Tile[], width: number, moving: boolean, onScreen: (index: number) => boolean) {
  const revision = useEngine((s) => s.snapshot?.revision);
  const busy = useEngine((s) => s.transport.playing || s.scrubbing);
  const [stills, setStills] = useState<Record<string, TileFrame | null>>({});
  const [motions, setMotions] = useState<Record<string, { key: string; frame: TileFrame | null }>>({});
  const [drawn, setDrawn] = useState('');
  const luts = useLuts((s) => s.list);
  const key = `${revision} ${width} ${luts?.map((lut) => lut.id)} ${JSON.stringify(tiles.map((t) => t.scene ?? null))}`;
  const seen = tiles.filter((_, i) => onScreen(i)).map((t) => t.id);

  const ask = (some: Tile[], motion: boolean) =>
    result<(TileFrame | null)[]>('tiles', {
      epoch: sessionEpoch(),
      motion,
      requests: some.map(({ scene }) => {
        const { cmds, atUs, fromUs = atUs, untilUs = atUs } = scene!;
        const strip = STRIP_PX / Math.max(1, motionFrames(untilUs - fromUs) + 1);
        const [at, from, until] = [atUs, fromUs, untilUs].map(Math.round);
        const px = Math.round(motion ? Math.min((width * 2) / 3, strip) : width);
        return { width: px, scene: { type: 'edits', cmds, atUs: at, fromUs: from, untilUs: until } };
      }),
    });
  const drawStills = useEffectEvent(async (live: () => boolean) => {
    const shown = tiles.filter((t) => t.scene);
    const order = [...shown.filter((t) => seen.includes(t.id)), ...shown.filter((t) => !seen.includes(t.id))];
    for (let i = 0; i < order.length; i += AT_ONCE) {
      const some = order.slice(i, i + AT_ONCE);
      const frames = await ask(some, false);
      if (!live()) return;
      setStills((all) => ({ ...all, ...Object.fromEntries(some.map((t, k) => [t.id, frames[k]])) }));
    }
    setDrawn(key);
  });
  const drawMotions = useEffectEvent(async (live: () => boolean) => {
    for (const tile of tiles) {
      if (!tile.scene || !seen.includes(tile.id) || motions[tile.id]?.key === key) continue;
      const [frame] = await ask([tile], true);
      if (!live()) return;
      setMotions((all) => ({ ...all, [tile.id]: { key, frame } }));
    }
  });
  useEffect(() => {
    if (busy) return;
    let live = true;
    drawStills(() => live).catch(() => {});
    return () => {
      live = false;
    };
  }, [key, busy]);
  const visible = seen.join('\n');
  useEffect(() => {
    if (busy || !moving || drawn !== key) return;
    let live = true;
    drawMotions(() => live).catch(() => {});
    return () => {
      live = false;
    };
  }, [key, busy, moving, drawn, visible]);
  return {
    still: (id: string) => stills[id],
    motion: (id: string) => (moving && !busy && seen.includes(id) ? (motions[id]?.frame ?? null) : null),
  };
}

type Props = {
  label: string;
  project: Project;
  tiles: Tile[];
  /** The tiles show the whole frame and play what they do, as an animation or a transition. */
  frames?: boolean;
  /** The tiles play what they do; nothing moves with Reduce Motion. */
  moving?: boolean;
};

/**
 * A sideways row of tiles, each with a picture the export's renderer draws of the project as pressing the tile would
 * leave it. It starts at the chosen one.
 */
export function TileRow(props: Props) {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  return <Row key={epoch} {...props} />;
}

function Row({ label, project, tiles, frames, moving = frames }: Props) {
  const still = useReducedMotion();
  const { canvas } = project;
  const size = frames ? frameTile(project) : LOOK;
  const cover = Math.max(size.width / canvas.width, size.height / canvas.height);
  const frame = { width: canvas.width * cover, height: canvas.height * cover };
  const [shown, setShown] = useState({ first: 0, last: -1 });
  const look = (first: number, last: number) => setShown((was) => (was.first === first && was.last === last ? was : { first, last }));
  const pictures = usePictures(tiles, Math.round(frame.width * 3), !!moving && !still, (i) => i >= shown.first && i <= shown.last);
  const several = tiles.some((t) => t.checked !== undefined);
  return (
    <View accessibilityRole={several ? undefined : 'radiogroup'} accessibilityLabel={label}>
      <SideRow onView={look}>
        {(reveal) =>
          tiles.map((tile) => {
            const picture = pictures.still(tile.id);
            const motion = pictures.motion(tile.id);
            const Icon = tile.Icon ?? (picture === null ? ImageOff : null);
            const { hold, why, on } = tile;
            return (
              <Pressable
                key={tile.id}
                accessibilityRole={tile.adds ? 'button' : several ? 'checkbox' : 'radio'}
                accessibilityLabel={tile.name ?? tile.label}
                accessibilityHint={why ?? undefined}
                accessibilityState={{
                  selected: on,
                  checked: tile.adds ? undefined : several ? !!tile.checked : on,
                  disabled: !!why,
                  busy: tile.busy,
                }}
                accessibilityActions={hold && [{ name: 'activate' }, { name: 'longpress', label: hold.label }]}
                onAccessibilityAction={(e) => (e.nativeEvent.actionName === 'longpress' ? hold?.run() : tile.onPress())}
                onPress={() => (why ? sayWhy(why) : tile.onPress())}
                onLongPress={hold && (() => (why ? sayWhy(why) : hold.run()))}
                onLayout={on ? reveal : undefined}
                style={[styles.tile, { width: size.width }, !!why && styles.off]}>
                <View style={[styles.picture, size, tile.adds && styles.adds]}>
                  {tile.busy ? (
                    <ActivityIndicator color={color.fg} />
                  ) : motion && motion.frames > 1 ? (
                    <Motion motion={motion} frame={frame} size={size} />
                  ) : picture ? (
                    <Image source={{ uri: picture.url }} cachePolicy="memory" contentFit="cover" style={StyleSheet.absoluteFill} />
                  ) : (
                    Icon && <Icon size={20} color={on ? color.accent : tile.adds ? color.muted : color.fg} />
                  )}
                  {tile.count !== undefined && (
                    <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.count}>
                      {tile.count}
                    </Text>
                  )}
                  {on && <View pointerEvents="none" style={styles.ring} />}
                  {tile.team && (
                    <View style={styles.team}>
                      <TeamMark name={tile.team} size={14} />
                    </View>
                  )}
                  {tile.checked && (
                    <View style={styles.check}>
                      <Check size={11} color="#fff" strokeWidth={3} />
                    </View>
                  )}
                </View>
                <Text
                  numberOfLines={1}
                  adjustsFontSizeToFit
                  minimumFontScale={0.85}
                  maxFontSizeMultiplier={FIXED_TEXT}
                  style={[styles.label, on && styles.labelOn]}>
                  {tile.label}
                </Text>
              </Pressable>
            );
          })
        }
      </SideRow>
    </View>
  );
}

/** Pictures side by side, stepped through under a window as wide as the tile. */
function Motion({ motion, frame, size }: { motion: TileFrame; frame: Size; size: Size }) {
  const { url, frames, fps } = motion;
  const at = useMemo(() => new Animated.Value(0), []);
  useEffect(() => {
    at.setValue(0);
    const play = Animated.timing(at, { toValue: frames, duration: (frames / fps) * 1000, easing: Easing.linear, useNativeDriver: true });
    const loop = Animated.loop(play);
    loop.start();
    return () => loop.stop();
  }, [at, url, frames, fps]);
  const steps = Array.from({ length: frames }, (_, i) => i);
  const translateX = at.interpolate({
    inputRange: steps.flatMap((i) => [i, i + 0.999]),
    outputRange: steps.flatMap((i) => [-i * frame.width, -i * frame.width]),
    extrapolate: 'clamp',
  });
  const place = { left: (size.width - frame.width) / 2, top: (size.height - frame.height) / 2 };
  return (
    <Animated.View style={[styles.strip, place, { width: frame.width * frames, height: frame.height, transform: [{ translateX }] }]}>
      <Image source={{ uri: url }} cachePolicy="memory" contentFit="fill" style={StyleSheet.absoluteFill} />
    </Animated.View>
  );
}

const styles = StyleSheet.create({
  tile: { alignItems: 'center', gap: 6 },
  picture: { borderRadius: 8, overflow: 'hidden', backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  adds: { backgroundColor: 'transparent', borderWidth: 1, borderStyle: 'dashed', borderColor: '#ffffff29' },
  ring: { ...StyleSheet.absoluteFill, borderRadius: 8, borderWidth: 2, borderColor: color.accent },
  check: {
    position: 'absolute',
    top: 5,
    right: 5,
    width: 18,
    height: 18,
    borderRadius: 9,
    backgroundColor: color.accentStrong,
    alignItems: 'center',
    justifyContent: 'center',
  },
  strip: { position: 'absolute' },
  count: { color: color.muted, fontFamily: font.semibold, fontSize: 17, fontVariant: ['tabular-nums'] },
  team: { position: 'absolute', top: 4, left: 4 },
  label: { alignSelf: 'stretch', marginHorizontal: -2, textAlign: 'center', color: color.muted, fontFamily: font.medium, fontSize: 11 },
  labelOn: { color: color.fg },
  off: { opacity: 0.4 },
});
