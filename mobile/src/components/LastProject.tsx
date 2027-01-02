import { File } from 'expo-file-system';
import { useFocusEffect } from 'expo-router';
import { Ellipsis, FileX } from 'lucide-react-native';
import { useCallback, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { Animated, Image, PixelRatio, Pressable, StyleSheet, Text, View, useWindowDimensions, type GestureResponderEvent } from 'react-native';

import { flipCrop, flipsOf } from '../../../src/lib/flip';
import { transformAtPlayhead } from '../../../src/lib/keyframes';
import { NO_CROP } from '../../../src/lib/presets';
import { posterTime } from '../../../src/lib/time';
import { call, startJob, waitJob } from '../engine';
import { RAIL, contentOf, hasRail, leftPageOf, useWhole, type Whole } from '../layout';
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

/** Beside the controls the picture also lies behind what stands under the name, whose place these shares of the height tell. */
const BESIDE = { picture: 0.693, name: 0.566 };
/** Half of a tall window is under the fold, which no button may lie on. */
const OVER_FOLD = 24;
/** Under what stands at the foot of a left page, between it and the name, and how tall it is in the system's usual text. */
const FOOT = 41;
const OVER_FOOT = 14;
const FOOT_ROW = 60;

/** How the last project lies on the window: the room of its picture, whether that is a page of its own, and how far the
 * words stand from its sides. */
function spaceOf(whole: Whole) {
  const { width, height, insets, layout } = whole;
  const page = leftPageOf(whole);
  const { left } = contentOf(whole);
  if (page) return { width: left + page.width, height, tallest: height, top: 0, page: true, left: left + 28, right: 28 };
  const tallest = layout === 'stacked' ? height / 2 - OVER_FOLD - BELOW : height * (hasRail(layout) ? BESIDE.picture : TALLEST);
  return { width, height, tallest, top: insets.top, page: false, ...(hasRail(layout) ? contentPad(whole) : { left: EDGE, right: EDGE }) };
}

/** How far Home's content stands from the window's sides where its controls have an edge. */
export function contentPad({ side, insets }: Whole) {
  const rail = Math.max(RAIL, insets[side]);
  return side === 'left' ? { left: rail + 16, right: EDGE } : { left: EDGE, right: rail + 16 };
}

type Space = ReturnType<typeof spaceOf>;

/** The box a picture fills across the screen: as tall as its shape asks, between a wide one's least and a tall one's most.
 * A wide one starts lower, so the camera's cutout does not cover a face. */
function boxOf(area: Area, ratio: number, { width, tallest, top, page }: Space): Box & { top: number } {
  if (page) return { width, height: tallest, top: 0 };
  const natural = (width * area.height) / (area.width * ratio);
  const bottom = Math.round(Math.max(top + SHORTEST, Math.min(tallest, natural)));
  const start = Math.round(Math.max(0, Math.min(top - 16, bottom - natural)));
  return { width, height: bottom - start, top: start };
}

/** The `cover` it shows, or null for a frame, and what of the project it was drawn for. Without a `uri` only the part its
 * poster is to show is known. */
type Picture = { cover: HomeProject['cover'] | null; area: Area; drawnFor?: string; uri?: string };

/** The last picture drawn of each project by its path. */
const pictures = new Map<string, Picture>();

function usePicture(project: HomeProject) {
  const whole = useWhole();
  const space = useMemo(() => spaceOf(whole), [whole]);
  const { path, width: pw, height: ph, durationUs } = project;
  const cover = project.cover ?? null;
  const ratio = cover ? (cover === 'cover_9x16' ? 9 / 16 : 16 / 9) : pw / ph;
  const key = `${project.modifiedMs}:${space.width}x${space.height}`;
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
      const pixels = (area: Area) => covering(area, ratio, boxOf(area, ratio, space)).width * PixelRatio.get();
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
    }, [key, wanted, still, cover, ratio, path, pw, ph, durationUs, space]),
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
  const box = boxOf(area, ratio, space);
  const file = (uri: string | null | undefined) => (uri ? `file://${uri}` : undefined);
  return {
    wanted,
    space,
    box,
    /** Under the picture until it has faded in. */
    poster: known || cover ? file(project.poster) : undefined,
    uri: still ? file(still) : known?.uri,
    style: covering(area, ratio, box),
    onError,
  };
}

/** How tall the last project's picture is until the projects are known. */
export function useTallest() {
  const whole = useWhole();
  const { tallest } = spaceOf(whole);
  return hasRail(whole.layout) ? nameEnd(Math.round(tallest), whole) : Math.round(tallest) + BELOW;
}

/** How far down the name ends, under a picture `h` tall. */
const nameEnd = (h: number, { layout, height }: Whole) =>
  hasRail(layout) ? Math.max(h - Math.round(height * (BESIDE.picture - BESIDE.name)), Math.min(h + BELOW, Math.round(height * BESIDE.name))) : h + BELOW;

/** The project opened or edited last, across the top of the screen from under the status bar, fading into the page. */
export function LastProject({
  project,
  edited,
  working,
  scrollY,
  switcher,
  foot,
  off,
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
  /** What stands under the name where the project has a page of its own. */
  foot?: ReactNode;
  /** It waits while other projects are chosen. */
  off?: boolean;
  onNameTop: (y: number) => void;
  onOpen: () => void;
  /** Opens the menu of Home, where that has no other place. */
  onMore?: (event: GestureResponderEvent) => void;
}) {
  const whole = useWhole();
  const { insets, layout, side } = whole;
  const { wanted, space, box, poster, uri, style, onError } = usePicture(project);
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
  const { page } = space;
  /** On a page of its own it stays while the projects beside it scroll. */
  const [stays] = useState(() => new Animated.Value(page ? 1 : 0));
  useLayoutEffect(() => {
    const hold = () => stays.setValue(page ? 1 : 0);
    hold();
    // The same commit writes the style it knew before the list was scrolled over the native one.
    const again = requestAnimationFrame(hold);
    return () => cancelAnimationFrame(again);
  }, [stays, page, whole]);
  const [held] = useState(() => Animated.multiply(scrollY, stays));
  const total = page ? space.height : wanted ? nameEnd(h, whole) : insets.top + (stacked ? 250 : 140);
  const [footRow, setFootRow] = useState(FOOT_ROW);
  const nameOver = page ? FOOT + (foot ? footRow + OVER_FOOT : 0) : 0;
  /** How far the picture's end lies under the name's. */
  const under = page ? 0 : total - h;
  const pulled = [
    { translateY: scrollY.interpolate({ inputRange: [-h, 0], outputRange: [page ? 0 : -h / 2, 0], extrapolate: 'clamp' }) },
    { scale: scrollY.interpolate({ inputRange: [-h, 0], outputRange: [page ? 1 : 2, 1], extrapolate: 'clamp' }) },
  ];
  const atScreenTop = scrollY.interpolate({ inputRange: [-h, 0], outputRange: [page ? 0 : -h, 0], extrapolate: 'clamp' });
  const length = project.durationUs > 0 ? time(project.durationUs) : 'Empty';
  return (
    <Animated.View
      pointerEvents={off ? 'none' : 'box-none'}
      accessibilityElementsHidden={off}
      needsOffscreenAlphaCompositing={off}
      style={[styles.whole, page ? [styles.page, { width: space.width }] : { marginLeft: -space.left, marginRight: -space.right }, layout === 'stacked' && styles.overFold, off && styles.off, { transform: [{ translateY: held }] }]}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`Continue ${project.name}`}
        accessibilityHint={project.missing ? 'Media missing' : undefined}
        accessibilityActions={[{ name: 'menu', label: 'Rename, duplicate, move or delete' }]}
        onAccessibilityAction={() => projectMenu(project)}
        onPress={onOpen}
        onLongPress={() => projectMenu(project)}
        style={{ height: total }}>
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
            {wanted && hasRail(layout) && !page && <View pointerEvents="none" style={[styles.shade, side === 'left' ? styles.shadeLeft : styles.shadeRight, { height: h }]} />}
            {wanted && (
              <View
                pointerEvents="none"
                style={[styles.fade, { top: h - (page ? h / 2 : under < 0 ? h * 0.6 : stacked ? 220 : 130), bottom: under }]}
              />
            )}
            <View onLayout={(e) => onNameTop(e.nativeEvent.layout.y)} style={[styles.info, { left: space.left, right: space.right, bottom: nameOver }, stacked && styles.stacked]}>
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
      {working && (
        <View pointerEvents="box-none" style={[styles.stop, { right: space.right - EDGE, bottom: nameOver }]}>
          <StopWork />
        </View>
      )}
      {switcher && (
        <View pointerEvents="box-none" style={[styles.switcher, { left: space.left, right: space.right + 56, top: insets.top + (hasRail(layout) ? 20 : 4) }]}>
          {switcher}
        </View>
      )}
      {foot && page && <View onLayout={(e) => setFootRow(e.nativeEvent.layout.height)} style={[styles.foot, { left: space.left, right: space.right }]}>{foot}</View>}
      {onMore && <GlassButton Icon={Ellipsis} label="More" onPress={onMore} style={[styles.more, { right: space.right, top: insets.top + (hasRail(layout) ? 20 : 4) }]} />}
    </Animated.View>
  );
}

const styles = StyleSheet.create({
  whole: { marginBottom: 8 },
  page: { position: 'absolute', left: 0, top: 0, marginBottom: 0 },
  /** What stands under the name starts under the fold. */
  overFold: { marginBottom: 28 },
  off: { opacity: 0.4 },
  stop: { position: 'absolute', width: 44 + EDGE, height: 44 },
  foot: { position: 'absolute', bottom: FOOT },
  shade: { position: 'absolute', top: 0, width: RAIL + 52 },
  shadeLeft: { left: 0, backgroundImage: 'linear-gradient(90deg, #00000080 0%, #00000000 100%)' },
  shadeRight: { right: 0, backgroundImage: 'linear-gradient(270deg, #00000080 0%, #00000000 100%)' },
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
  info: { position: 'absolute', flexDirection: 'row', alignItems: 'flex-end', gap: 16 },
  stacked: { flexDirection: 'column', alignItems: 'stretch', gap: 12 },
  text: { flex: 1 },
  name: { color: color.fg, fontFamily: font.bold, fontSize: 28, lineHeight: 32, letterSpacing: -0.7 },
  line: { flexDirection: 'row', alignItems: 'center', gap: 6, marginTop: 3 },
  meta: { flexShrink: 1, color: '#ffffffc4', fontFamily: font.medium, fontSize: 15, fontVariant: ['tabular-nums'] },
  continue: { minHeight: 46, borderRadius: 23, paddingHorizontal: 20, alignItems: 'center', justifyContent: 'center', backgroundColor: color.fg },
  continueLabel: { color: '#000', fontFamily: font.semibold, fontSize: 16 },
  pressed: { opacity: 0.7 },
  stopRoom: { width: 44 },
  more: { position: 'absolute' },
  switcher: { position: 'absolute', flexDirection: 'row' },
});
