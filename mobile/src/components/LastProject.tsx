import { File } from 'expo-file-system';
import { useFocusEffect } from 'expo-router';
import { Ellipsis, FileX } from 'lucide-react-native';
import { useCallback, useRef, useState, type ReactNode } from 'react';
import { Animated, Image, PixelRatio, Pressable, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { flipCrop, flipsOf } from '../../../src/lib/flip';
import { transformAtPlayhead } from '../../../src/lib/keyframes';
import { NO_CROP } from '../../../src/lib/presets';
import { posterTime } from '../../../src/lib/time';
import { call, startJob, waitJob } from '../engine';
import { projectMenu } from '../library';
import { FIXED_TEXT, LARGE_TEXT, color, font, time } from '../theme';
import type { HomeProject, Project } from '../types';
import { GlassButton } from '../ui';
import { StopWork, WorkLine } from './WorkLine';

const EDGE = 20;
const LONGEST = 1920;
const TALLEST = 0.53;
/** The least a wide picture shows under the status bar. */
const SHORTEST = 230;
/** How far the name reaches under the picture. */
const BELOW = 24;
/** How far down a wide picture fades in, under the status bar. */
const FADE_IN = 40;

type Area = { x: number; y: number; width: number; height: number };
type Box = { width: number; height: number };

const WHOLE: Area = { x: 0, y: 0, width: 1, height: 1 };

/** The part of the frame that the main video's clip at `tUs` covers. */
async function pictured(path: string, tUs: number): Promise<Area> {
  const project = JSON.parse(await new File(`file://${path}`).text()) as Project;
  const { width: cw, height: ch } = project.canvas;
  const clip = project.tracks.find((t) => t.id === 'main')?.clips.find((c) => c.startUs <= tUs && c.startUs + c.durationUs > tUs);
  if (clip?.content.type !== 'media') return WHOLE;
  const content = clip.content;
  const asset = project.assets.find((a) => a.id === content.assetId);
  const t = transformAtPlayhead(clip, tUs);
  if (!asset?.width || !asset.height || t.rotation % 360 !== 0) return WHOLE;
  const fit = Math.min(cw / asset.width, ch / asset.height) * t.scale;
  const [w, h] = [asset.width * fit, asset.height * fit];
  const [left, top] = [cw * (0.5 + t.x) - w / 2, ch * (0.5 + t.y) - h / 2];
  const crop = flipCrop(t.crop ?? NO_CROP, flipsOf(clip));
  const [x0, y0] = [Math.max(0, left + crop.left * w), Math.max(0, top + crop.top * h)];
  const [x1, y1] = [Math.min(cw, left + (1 - crop.right) * w), Math.min(ch, top + (1 - crop.bottom) * h)];
  if (x1 - x0 < 1 || y1 - y0 < 1) return WHOLE;
  return { x: x0 / cw, y: y0 / ch, width: (x1 - x0) / cw, height: (y1 - y0) / ch };
}

/** Where a picture of the shape `ratio` lies so `area` of it fills the box, a tall one around its upper third, where a
 * face is. */
function covering(area: Area, ratio: number, box: Box) {
  const width = Math.max(box.width / area.width, (box.height / area.height) * ratio);
  const height = width / ratio;
  const top = box.height / 2 - (area.y + area.height / 3) * height;
  return {
    width,
    height,
    left: box.width / 2 - (area.x + area.width / 2) * width,
    top: Math.min(-area.y * height, Math.max(box.height - (area.y + area.height) * height, top)),
  };
}

/** The box a picture fills across the screen: as tall as its shape asks, between a wide one's least and a tall one's most.
 * A wide one starts lower, so the camera's cutout does not cover a face. */
function boxOf(area: Area, ratio: number, window: Box, top: number): Box & { top: number } {
  const natural = (window.width * area.height) / (area.width * ratio);
  const bottom = Math.round(Math.max(top + SHORTEST, Math.min(window.height * TALLEST, natural)));
  const start = Math.round(Math.max(0, Math.min(top - 16, bottom - natural)));
  return { width: window.width, height: bottom - start, top: start };
}

/** The `cover` it shows, or null for a frame, and what of the project it was drawn for. Without a `uri` only the part its
 * poster is to show is known. */
type Picture = { cover: HomeProject['cover'] | null; area: Area; drawnFor?: string; uri?: string };

/** The last picture drawn of each project by its path. */
const pictures = new Map<string, Picture>();

function usePicture(project: HomeProject) {
  const window = useWindowDimensions();
  const insets = useSafeAreaInsets();
  const { path, width: pw, height: ph, durationUs } = project;
  const cover = project.cover ?? null;
  const ratio = cover ? (cover === 'cover_9x16' ? 9 / 16 : 16 / 9) : pw / ph;
  const key = `${project.modifiedMs}:${window.width}x${window.height}`;
  /** The picture of its card, when a file is gone and the frame itself could be black. */
  const still = project.missing && !cover ? project.poster : null;
  const wanted = durationUs > 0 && (!project.missing || !!project.poster);
  const [, redraw] = useState(0);
  useFocusEffect(
    useCallback(() => {
      if (!wanted || still || pictures.get(path)?.drawnFor === key) return;
      let live = true;
      let job: string | undefined;
      const stop = () => {
        if (job) call('cancel', { id: job }).catch(() => {});
      };
      const keep = (picture: Picture) => {
        pictures.set(path, picture);
        redraw((n) => n + 1);
      };
      const pixels = (area: Area) => covering(area, ratio, boxOf(area, ratio, window, insets.top)).width * PixelRatio.get();
      const drawCover = async () => {
        job = await startJob('projectCover', { path, width: Math.round(pixels(WHOLE)) }).catch(() => undefined);
        if (!live) return stop();
        const drawn = job && (await waitJob(job)).result;
        if (live && drawn) keep({ cover, area: WHOLE, drawnFor: drawn.provisional ? undefined : key, uri: `file://${drawn.path}` });
      };
      const drawFrame = async () => {
        if (pictures.get(path)?.cover !== null) {
          const area = await pictured(path, posterTime(durationUs)).catch(() => WHOLE);
          if (!live) return;
          keep({ cover, area });
        }
        job = await startJob('projectMoment', { path }).catch(() => undefined);
        if (!live) return stop();
        const best = job && (await waitJob(job)).result;
        if (!live) return;
        const tUs: number = best ?? posterTime(durationUs);
        const area = await pictured(path, tUs).catch(() => WHOLE);
        if (!live) return;
        const scale = Math.min(pixels(area) / pw, LONGEST / Math.max(pw, ph));
        const frame = await call<string>('projectFrame', {
          path,
          tUs,
          width: Math.round(pw * scale) & ~1,
          height: Math.round(ph * scale) & ~1,
        }).catch(() => null);
        if (live) keep({ cover, area, drawnFor: key, uri: frame ? `file://${frame}` : undefined });
      };
      void (cover ? drawCover() : drawFrame());
      return () => {
        live = false;
        stop();
      };
    }, [key, wanted, still, cover, ratio, path, pw, ph, durationUs, window, insets.top]),
  );
  // The file is gone once the cache was cleared: the poster shows until it is drawn again.
  const onError = () => {
    const known = pictures.get(path);
    if (still || !known?.uri) return;
    pictures.set(path, { cover: known.cover, area: known.area });
    redraw((n) => n + 1);
  };
  const last = still ? undefined : pictures.get(path);
  const known = last?.cover === cover ? last : undefined;
  const area = known?.area ?? WHOLE;
  const box = boxOf(area, ratio, window, insets.top);
  const file = (uri: string | null | undefined) => (uri ? `file://${uri}` : undefined);
  return {
    wanted,
    box,
    /** Under the picture until it has faded in. */
    poster: known || cover ? file(project.poster) : undefined,
    uri: still ? file(still) : known?.uri,
    style: covering(area, ratio, box),
    onError,
  };
}

/** How tall the last project's picture is until the projects are known. */
export const useTallest = () => Math.round(useWindowDimensions().height * TALLEST) + BELOW;

/** The project opened or edited last, across the top of the screen from under the status bar, fading into the page. */
export function LastProject({
  project,
  edited,
  working,
  scrollY,
  switcher,
  onNameTop,
  onOpen,
  onMore,
}: {
  project: HomeProject;
  edited: string;
  working: boolean;
  scrollY: Animated.Value;
  /** What stands at the top left, over the picture. */
  switcher?: ReactNode;
  onNameTop: (y: number) => void;
  onOpen: () => void;
  onMore: () => void;
}) {
  const insets = useSafeAreaInsets();
  const { wanted, box, poster, uri, style, onError } = usePicture(project);
  const large = useWindowDimensions().fontScale >= LARGE_TEXT;
  const stacked = large && !working;
  const grows = large ? LARGE_TEXT : FIXED_TEXT;
  const [seen] = useState(() => new Animated.Value(0));
  const shown = useRef(false);
  const appear = () => {
    if (shown.current) return;
    shown.current = true;
    Animated.timing(seen, { toValue: 1, duration: 250, useNativeDriver: true }).start();
  };
  const h = box.top + box.height;
  const pulled = [
    { translateY: scrollY.interpolate({ inputRange: [-h, 0], outputRange: [-h / 2, 0], extrapolate: 'clamp' }) },
    { scale: scrollY.interpolate({ inputRange: [-h, 0], outputRange: [2, 1], extrapolate: 'clamp' }) },
  ];
  const atScreenTop = scrollY.interpolate({ inputRange: [-h, 0], outputRange: [-h, 0], extrapolate: 'clamp' });
  const length = project.durationUs > 0 ? time(project.durationUs) : 'Empty';
  return (
    <View style={styles.whole}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`Continue ${project.name}`}
        accessibilityHint={project.missing ? 'Media missing' : undefined}
        accessibilityActions={[{ name: 'menu', label: 'Rename, duplicate, move or delete' }]}
        onAccessibilityAction={() => projectMenu(project)}
        onPress={onOpen}
        onLongPress={() => projectMenu(project)}
        style={{ height: wanted ? h + BELOW : insets.top + (stacked ? 250 : 140) }}>
        {({ pressed }) => (
          <>
            {wanted && (
              <Animated.View style={[styles.picture, { height: h, transform: pulled }]}>
                <View style={[styles.frame, box]}>
                  {poster && <Image source={{ uri: poster }} fadeDuration={0} style={[styles.image, style]} />}
                  {uri && <Animated.Image source={{ uri }} fadeDuration={0} onLoad={appear} onError={onError} style={[styles.image, style, { opacity: seen }]} />}
                  {box.top > 0 && <View style={styles.fadeIn} />}
                </View>
              </Animated.View>
            )}
            {wanted && <Animated.View pointerEvents="none" style={[styles.top, { height: insets.top + 48, transform: [{ translateY: atScreenTop }] }]} />}
            {wanted && <View pointerEvents="none" style={[styles.fade, { top: h - (stacked ? 220 : 130), bottom: BELOW }]} />}
            <View onLayout={(e) => onNameTop(e.nativeEvent.layout.y)} style={[styles.info, stacked && styles.stacked]}>
              <View style={!stacked && styles.text}>
                <Text numberOfLines={2} maxFontSizeMultiplier={grows} style={styles.name}>
                  {project.name}
                </Text>
                {working ? (
                  <WorkLine />
                ) : (
                  <View style={styles.line}>
                    {project.missing && <FileX size={15} color={color.warn} />}
                    <Text numberOfLines={1} maxFontSizeMultiplier={grows} style={styles.meta}>
                      {project.missing ? 'Media missing' : `${length}, ${edited}`}
                    </Text>
                  </View>
                )}
              </View>
              {working ? (
                <View style={styles.stopRoom} />
              ) : (
                <View style={[styles.continue, pressed && styles.pressed]}>
                  <Text maxFontSizeMultiplier={grows} style={styles.continueLabel}>
                    Continue
                  </Text>
                </View>
              )}
            </View>
          </>
        )}
      </Pressable>
      {working && <StopWork />}
      {switcher && <View pointerEvents="box-none" style={[styles.switcher, { top: insets.top + 4 }]}>{switcher}</View>}
      <GlassButton Icon={Ellipsis} label="More" onPress={onMore} style={[styles.more, { top: insets.top + 4 }]} />
    </View>
  );
}

const styles = StyleSheet.create({
  whole: { marginHorizontal: -EDGE, marginBottom: 8 },
  picture: { position: 'absolute', top: 0, left: 0, right: 0 },
  frame: { position: 'absolute', left: 0, overflow: 'hidden' },
  image: { position: 'absolute' },
  top: { position: 'absolute', top: 0, left: 0, right: 0, backgroundImage: 'linear-gradient(180deg, #00000080 0%, #00000000 100%)' },
  fadeIn: {
    position: 'absolute',
    top: 0,
    left: 0,
    right: 0,
    height: FADE_IN,
    backgroundImage: `linear-gradient(180deg, ${color.bg} 0%, ${color.bg}00 100%)`,
  },
  fade: {
    position: 'absolute',
    left: 0,
    right: 0,
    backgroundImage: `linear-gradient(180deg, ${color.bg}00 0%, ${color.bg}b0 55%, ${color.bg} 100%)`,
  },
  info: { position: 'absolute', left: EDGE, right: EDGE, bottom: 0, flexDirection: 'row', alignItems: 'flex-end', gap: 16 },
  stacked: { flexDirection: 'column', alignItems: 'stretch', gap: 12 },
  text: { flex: 1 },
  name: { color: color.fg, fontFamily: font.bold, fontSize: 28, lineHeight: 32, letterSpacing: -0.7 },
  line: { flexDirection: 'row', alignItems: 'center', gap: 6, marginTop: 3 },
  meta: { flexShrink: 1, color: '#ffffffc4', fontFamily: font.medium, fontSize: 15, fontVariant: ['tabular-nums'] },
  continue: { minHeight: 46, borderRadius: 23, paddingHorizontal: 20, alignItems: 'center', justifyContent: 'center', backgroundColor: color.fg },
  continueLabel: { color: '#000', fontFamily: font.semibold, fontSize: 16 },
  pressed: { opacity: 0.7 },
  stopRoom: { width: 44 },
  more: { position: 'absolute', right: EDGE },
  switcher: { position: 'absolute', left: EDGE, right: EDGE + 56, flexDirection: 'row' },
});
