import { Flag } from 'lucide-react-native';
import { memo, useEffect, useMemo, useRef } from 'react';
import { Animated, Easing, StyleSheet, View } from 'react-native';
import Svg, { Path } from 'react-native-svg';
import { create } from 'zustand';

import { retime, type Retime } from '../../../../src/lib/retime';
import type { SongBeats, Stem } from '../../../../src/lib/types';
import { listen } from '../../../modules/nuzky-engine';
import { call, useEngine } from '../../engine';
import { useReducedMotion } from '../../phone';
import type { Clip, Project } from '../../types';
import { useBeats } from '../beats';

type Answer = { peaks: number[]; complete: boolean; perSecond: number };
type Peaks = { fine: Uint8Array; coarse: Uint8Array; complete: boolean; perSecond: number };

/** Each sound's waveform by its `peaksKey`, as the engine wrote it beside the prepared sound. */
export const usePeaks = create<Record<string, Peaks>>(() => ({}));

const BAR = 3;
/** The dB under full scale a bar spans, as on the desktop; quieter sound draws the lowest bar, so pauses read as pauses. */
const RANGE_DB = 42;
/** Beats closer than this would blur into a band, so only the starts of bars show. */
const MIN_GAP = 6;
/** Peaks in one of the coarse ones, which a long sound far zoomed out is drawn from. */
const COARSE = 32;

/** A file's voice and background, once they are split, each have a waveform of their own. */
const peaksKey = (path: string, stem: Stem = 'full') => (stem === 'full' ? path : `${path}#${stem}`);

/** The waveforms being loaded by their `peaksKey`, by the session that asked. */
const loading = new Map<string, string | undefined>();

/** Loads a waveform once for all the clips that draw it: again each second while its sound is still being prepared, and
 * after each finished job while the voice or the background is not split yet. */
export function loadPeaks(assetId: string, path: string, stem: Stem = 'full') {
  const key = peaksKey(path, stem);
  const epoch = useEngine.getState().snapshot?.sessionEpoch;
  if (loading.get(key) === epoch || usePeaks.getState()[key]?.complete) return;
  loading.set(key, epoch);
  const load = () =>
    call<Answer>('peaks', { assetId, stem })
      .then(({ peaks, complete, perSecond }) => {
        if (loading.get(key) !== epoch || useEngine.getState().snapshot?.sessionEpoch !== epoch) return;
        const fine = Uint8Array.from(peaks);
        const coarse = new Uint8Array(Math.ceil(fine.length / COARSE));
        fine.forEach((v, i) => {
          const at = Math.floor(i / COARSE);
          if (v > coarse[at]) coarse[at] = v;
        });
        usePeaks.setState({ [key]: { fine, coarse, complete, perSecond } });
        if (complete) loading.delete(key);
        else if (stem === 'full') setTimeout(load, 1000);
        else afterJob(load);
      })
      .catch(() => loading.delete(key));
  load();
}

function afterJob(run: () => void) {
  const hearing = listen((kind, value) => {
    if (kind !== 'job' || !value.done) return;
    hearing.remove();
    run();
  });
}

/** The loudest peak from `from` up to `to`. */
function loudest({ fine, coarse }: Peaks, from: number, to: number) {
  const [peaks, k] = to - from > 2 * COARSE ? [coarse, COARSE] : [fine, 1];
  let most = 0;
  for (let i = Math.floor(from / k); i < Math.min(peaks.length, Math.ceil(to / k)); i++) if (peaks[i] > most) most = peaks[i];
  return most;
}

/** The song's beat over the part of its clip from `from` to `to`: a short tick on every beat, a taller one where a bar
 * starts, and where it drops, each in points from `from`. */
function ticks(song: SongBeats | undefined, map: Retime | null, from: number, to: number, zoom: number) {
  const drawn = { beats: [] as number[], bars: [] as number[], drops: [] as number[] };
  if (!song || !map || song.beatsUs.length < 2) return drawn;
  const x = (us: number) => Math.round((map.offsetOf(us) / 1e6) * zoom);
  const inside = (at: number) => at >= from && at < to;
  const gap = Math.abs(map.offsetOf(song.beatsUs[1]) - map.offsetOf(song.beatsUs[0])) * (zoom / 1e6);
  if (gap * 4 < MIN_GAP) return drawn;
  song.beatsUs.forEach((us, i) => {
    const bar = i >= song.firstBar && (i - song.firstBar) % 4 === 0;
    if (inside(x(us)) && (bar || gap >= MIN_GAP)) (bar ? drawn.bars : drawn.beats).push(x(us) - from);
  });
  drawn.drops = song.drops
    .map((drop) => x(drop.atUs))
    .filter(inside)
    .map((at) => at - from);
  return drawn;
}

const lines = (xs: number[], tall: number) => xs.map((x) => `M${x + 0.5} 0V${tall}`).join('');

/**
 * The part of a clip's waveform from `from` to `to`, in points from the clip's start, `zoom` points per second:
 * bars rising from its bottom edge, with `beats` under the beat of a song once it is found. It follows the clip's
 * speed, ramp and direction, and its volume.
 */
export const Waveform = memo(function Waveform({
  project,
  clip,
  from,
  to,
  height,
  zoom,
  bars,
  beats,
  pulse = beats,
}: {
  project: Project;
  clip: Clip;
  from: number;
  to: number;
  height: number;
  zoom: number;
  bars: string;
  beats?: boolean;
  /** The part whose peaks are still being read pulses; a background is empty until its sound is split, as it plays. */
  pulse?: boolean;
}) {
  const content = clip.content.type === 'media' ? clip.content : null;
  const asset = content ? project.assets.find((a) => a.id === content.assetId) : undefined;
  const stem = content?.stem;
  const peaks = usePeaks((s) => (asset ? s[peaksKey(asset.path, stem)] : undefined));
  const song = useBeats((s) => (asset && beats ? s.songs[asset.path] : undefined));

  const assetId = asset?.id;
  const path = asset?.path;
  useEffect(() => {
    if (assetId && path) loadPeaks(assetId, path, stem);
  }, [assetId, path, stem]);

  const { durationUs } = clip;
  const map = useMemo(() => content && retime(content, durationUs), [content, durationUs]);
  const beat = useMemo(() => ticks(song, map, from, to, zoom), [song, map, from, to, zoom]);
  const volume = content?.volume ?? 1;
  const { d, read } = useMemo(() => {
    if (!peaks || !map) return { d: '', read: 0 };
    const at = (x: number) => (map.sourceAt((x / zoom) * 1e6) / 1e6) * peaks.perSecond;
    const reach = height - 2;
    let path = '';
    let read = to;
    for (let i = Math.floor(from / BAR); i * BAR < to; i++) {
      const [a, b] = [at(i * BAR), at((i + 1) * BAR)];
      const [first, last] = [Math.floor(Math.min(a, b)), Math.ceil(Math.max(a, b))];
      if (!peaks.complete && last > peaks.fine.length) {
        read = Math.min(read, i * BAR);
        continue;
      }
      const peak = (loudest(peaks, Math.max(0, first), Math.max(first + 1, last)) / 255) * volume;
      const level = peak > 0 ? Math.min(1, Math.max(0, 1 + (20 * Math.log10(peak)) / RANGE_DB)) : 0;
      path += `M${i * BAR - from + 1} ${height}V${height - Math.max(1, level * reach)}`;
    }
    return { d: path, read };
  }, [peaks, map, from, to, height, zoom, volume]);

  if (!content || !asset || to <= from) return null;
  return (
    <View pointerEvents="none" style={[styles.wave, { width: to - from, height }]}>
      <Svg width={to - from} height={height} style={StyleSheet.absoluteFill}>
        <Path d={d} stroke={bars} strokeWidth={2} />
        {beat.beats.length > 0 && <Path d={lines(beat.beats, 5)} stroke="#ffffff99" strokeWidth={1} />}
        {beat.bars.length > 0 && <Path d={lines(beat.bars, 9)} stroke="#ffffffe6" strokeWidth={1.5} />}
        {beat.drops.length > 0 && <Path d={lines(beat.drops, height)} stroke="#ffffffe6" strokeWidth={1} />}
      </Svg>
      {read < to && pulse && stem !== 'background' && <Reading left={Math.max(0, read - from)} />}
      {beat.drops.map((x) => (
        <View key={x} style={[styles.drop, { left: x + 1 }]}>
          <Flag size={9} color="#fff" />
        </View>
      ))}
    </View>
  );
});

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
  wave: { overflow: 'hidden' },
  reading: { position: 'absolute', right: 0, top: 2, bottom: 0, borderRadius: 3, backgroundColor: '#4cc38a1f' },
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
