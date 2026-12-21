import { Flag } from 'lucide-react-native';
import { useEffect, useMemo, useRef } from 'react';
import { Animated, Easing, StyleSheet, View } from 'react-native';
import Svg, { Path } from 'react-native-svg';
import { create } from 'zustand';

import { retime, type Retime } from '../../../../src/lib/retime';
import type { SongBeats } from '../../../../src/lib/types';
import { call } from '../../engine';
import { useReducedMotion } from '../../phone';
import { color } from '../../theme';
import type { Clip, Project } from '../../types';
import { useBeats } from '../beats';

type Peaks = { peaks: number[]; complete: boolean; perSecond: number };

/** Each sound's waveform by its file, as the engine wrote it beside the prepared sound. */
const usePeaks = create<Record<string, Peaks>>(() => ({}));

const BAR = 3;
const CHUNK = 1200;
const BARS = '#7fe0a466';
const SILENT = 3;
/** Beats closer than this would blur into a band, so only the starts of bars show. */
const MIN_GAP = 6;

/** The song's beat over its clip, `x` along it: a short tick on every beat, a taller one where a bar starts, and where it
 * drops. */
function ticks(song: SongBeats | undefined, map: Retime, width: number, pxPerSecond: number) {
  const drawn = { beats: [] as number[], bars: [] as number[], drops: [] as number[] };
  if (!song || song.beatsUs.length < 2) return drawn;
  const x = (us: number) => Math.round((map.offsetOf(us) / 1e6) * pxPerSecond);
  const inside = (at: number) => at >= 0 && at < width;
  const gap = Math.abs(map.offsetOf(song.beatsUs[1]) - map.offsetOf(song.beatsUs[0])) * (pxPerSecond / 1e6);
  if (gap * 4 < MIN_GAP) return drawn;
  song.beatsUs.forEach((us, i) => {
    const bar = i >= song.firstBar && (i - song.firstBar) % 4 === 0;
    if (inside(x(us)) && (bar || gap >= MIN_GAP)) (bar ? drawn.bars : drawn.beats).push(x(us));
  });
  drawn.drops = song.drops.map((drop) => x(drop.atUs)).filter(inside);
  return drawn;
}

/**
 * The waveform of a sound clip, mirrored around its middle and `height` tall at its loudest, with the beat of a song once
 * it is found; `pxPerSecond` wide per second of the timeline. It is drawn in pieces so a long sound needs no huge picture.
 */
export function Waveform({
  project,
  clip,
  width,
  height,
  pxPerSecond,
}: {
  project: Project;
  clip: Clip;
  width: number;
  height: number;
  pxPerSecond: number;
}) {
  const content = clip.content.type === 'media' ? clip.content : null;
  const asset = content ? project.assets.find((a) => a.id === content.assetId) : undefined;
  const peaks = usePeaks((s) => (asset ? s[asset.path] : undefined));
  const song = useBeats((s) => (asset ? s.songs[asset.path] : undefined));

  const assetId = asset?.id;
  const path = asset?.path;
  useEffect(() => {
    if (!assetId || !path || peaks?.complete) return;
    let alive = true;
    const load = () =>
      call<Peaks>('peaks', { assetId })
        .then((p) => {
          if (!alive) return;
          usePeaks.setState({ [path]: p });
          if (!p.complete) setTimeout(load, 1000);
        })
        .catch(() => {});
    load();
    return () => {
      alive = false;
    };
  }, [assetId, path, peaks?.complete]);

  const { sourceInUs = 0, speed = 1, reverse, ramp } = content ?? {};
  const { durationUs } = clip;
  const map = useMemo(
    () => retime({ sourceInUs, speed: speed || 1, reverse, ramp }, durationUs),
    [sourceInUs, speed, reverse, ramp, durationUs],
  );
  const beat = useMemo(() => ticks(song, map, width, pxPerSecond), [song, map, width, pxPerSecond]);
  const pieces = useMemo(() => {
    const bars = Math.floor(width / BAR);
    const at = (px: number) => Math.floor((map.sourceAt((px / pxPerSecond) * 1e6) / 1e6) * (peaks?.perSecond ?? 0));
    const level = (i: number) => {
      if (!peaks) return null;
      const [a, b] = [at(i * BAR), at((i + 1) * BAR)];
      const from = Math.max(0, Math.min(a, b));
      const to = Math.max(from + 1, Math.max(a, b));
      if (to > peaks.peaks.length) return null;
      let loudest = 0;
      for (let k = from; k < to && k < peaks.peaks.length; k++) loudest = Math.max(loudest, peaks.peaks[k]);
      return Math.sqrt(loudest / 255);
    };
    const reach = height - 8;
    return Array.from({ length: Math.ceil(width / CHUNK) }, (_, piece) => {
      const to = Math.min(bars, Math.floor(((piece + 1) * CHUNK) / BAR));
      let d = '';
      for (let i = Math.floor((piece * CHUNK) / BAR); i < to; i++) {
        const loud = level(i);
        if (loud === null || loud * reach < SILENT) continue;
        const h = Math.max(2, loud * reach);
        d += `M${i * BAR - piece * CHUNK + 1} ${(height - h) / 2 + 1}V${(height + h) / 2 - 1}`;
      }
      const lines = (xs: number[], tall: number) =>
        xs
          .filter((x) => x >= piece * CHUNK && x < (piece + 1) * CHUNK)
          .map((x) => `M${x - piece * CHUNK + 0.5} 0V${tall}`)
          .join('');
      return { sound: d, beats: lines(beat.beats, 5), bars: lines(beat.bars, 9), drops: lines(beat.drops, height) };
    });
  }, [peaks, beat, map, width, height, pxPerSecond]);
  const read = !peaks
    ? 0
    : peaks.complete
      ? width
      : reverse
        ? 0
        : Math.max(0, Math.min(width, (map.offsetOf((peaks.peaks.length / peaks.perSecond) * 1e6) / 1e6) * pxPerSecond));

  if (!content || !asset) return null;
  return (
    <View pointerEvents="none" style={[styles.wave, { width, height }]}>
      {pieces.map(({ sound, beats, bars, drops }, piece) => (
        <Svg
          key={piece}
          width={Math.min(CHUNK, width - piece * CHUNK)}
          height={height}
          style={{ left: piece * CHUNK, position: 'absolute' }}>
          <Path d={sound} stroke={BARS} strokeWidth={2} strokeLinecap="round" />
          {beats !== '' && <Path d={beats} stroke="#ffffff99" strokeWidth={1} />}
          {bars !== '' && <Path d={bars} stroke="#ffffffe6" strokeWidth={1.5} />}
          {drops !== '' && <Path d={drops} stroke="#ffffffe6" strokeWidth={1} />}
        </Svg>
      ))}
      {read < width && <Reading left={read} />}
      {beat.drops.map((x) => (
        <View key={x} style={[styles.drop, { left: x + 1 }]}>
          <Flag size={9} color="#fff" />
        </View>
      ))}
    </View>
  );
}

function Reading({ left }: { left: number }) {
  const pulse = useRef(new Animated.Value(0)).current;
  const still = useReducedMotion();
  useEffect(() => {
    if (still) return pulse.setValue(1);
    const loop = Animated.loop(
      Animated.sequence([
        Animated.timing(pulse, { toValue: 1, duration: 800, easing: Easing.inOut(Easing.ease), useNativeDriver: true }),
        Animated.timing(pulse, { toValue: 0, duration: 800, easing: Easing.inOut(Easing.ease), useNativeDriver: true }),
      ]),
    );
    loop.start();
    return () => loop.stop();
  }, [pulse, still]);
  return <Animated.View style={[styles.reading, { left, opacity: pulse.interpolate({ inputRange: [0, 1], outputRange: [0.3, 1] }) }]} />;
}

const styles = StyleSheet.create({
  wave: { position: 'absolute', left: 0, top: 0, overflow: 'hidden' },
  reading: { position: 'absolute', right: 0, top: 7, bottom: 7, borderRadius: 4, backgroundColor: '#7fe0a41f' },
  drop: {
    position: 'absolute',
    top: 0,
    width: 13,
    height: 13,
    borderBottomRightRadius: 4,
    backgroundColor: '#000000a0',
    alignItems: 'center',
    justifyContent: 'center',
  },
});
