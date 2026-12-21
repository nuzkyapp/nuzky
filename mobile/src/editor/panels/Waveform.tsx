import { memo, useEffect, useMemo, useRef } from 'react';
import { Animated, Easing, StyleSheet, View } from 'react-native';
import Svg, { Path } from 'react-native-svg';
import { create } from 'zustand';

import { retime } from '../../../../src/lib/retime';
import { call, useEngine } from '../../engine';
import { color } from '../../theme';
import type { Clip, Project } from '../../types';
import { barOffsets, useBeats } from './Sound';

type Answer = { peaks: number[]; complete: boolean; perSecond: number };
type Peaks = { fine: Uint8Array; coarse: Uint8Array; complete: boolean; perSecond: number };

/** Each sound's waveform by its file, as the engine wrote it beside the prepared sound. */
const usePeaks = create<Record<string, Peaks>>(() => ({}));

const BAR = 3;
const SILENT = 3;
/** Peaks in one of the coarse ones, which a long sound far zoomed out is drawn from. */
const COARSE = 32;

/** The files whose waveform is being loaded, by the session that asked. */
const loading = new Map<string, string | undefined>();

/** Loads the waveform of a file once for all its clips, again each second while its sound is still being prepared. */
function loadPeaks(assetId: string, path: string) {
  const epoch = useEngine.getState().snapshot?.sessionEpoch;
  if (loading.get(path) === epoch || usePeaks.getState()[path]?.complete) return;
  loading.set(path, epoch);
  const load = () =>
    call<Answer>('peaks', { assetId })
      .then(({ peaks, complete, perSecond }) => {
        if (loading.get(path) !== epoch || useEngine.getState().snapshot?.sessionEpoch !== epoch) return;
        const fine = Uint8Array.from(peaks);
        const coarse = new Uint8Array(Math.ceil(fine.length / COARSE));
        fine.forEach((v, i) => {
          const at = Math.floor(i / COARSE);
          if (v > coarse[at]) coarse[at] = v;
        });
        usePeaks.setState({ [path]: { fine, coarse, complete, perSecond } });
        if (complete) loading.delete(path);
        else setTimeout(load, 1000);
      })
      .catch(() => loading.delete(path));
  load();
}

/** The loudest peak from `from` up to `to`. */
function loudest({ fine, coarse }: Peaks, from: number, to: number) {
  const [peaks, k] = to - from > 2 * COARSE ? [coarse, COARSE] : [fine, 1];
  let most = 0;
  for (let i = Math.floor(from / k); i < Math.min(peaks.length, Math.ceil(to / k)); i++) if (peaks[i] > most) most = peaks[i];
  return most;
}

/**
 * The part of a clip's waveform from `from` to `to`, in points from the clip's start, `zoom` points per second:
 * mirrored around its middle, or with `rising` standing on its bottom edge, with its bars' beat. It follows the clip's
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
  rising,
}: {
  project: Project;
  clip: Clip;
  from: number;
  to: number;
  height: number;
  zoom: number;
  bars: string;
  rising?: boolean;
}) {
  const content = clip.content.type === 'media' ? clip.content : null;
  const asset = content ? project.assets.find((a) => a.id === content.assetId) : undefined;
  const peaks = usePeaks((s) => (asset ? s[asset.path] : undefined));
  useBeats((s) => s.shown);

  const assetId = asset?.id;
  const path = asset?.path;
  useEffect(() => {
    if (assetId && path) loadPeaks(assetId, path);
  }, [assetId, path]);

  const { durationUs } = clip;
  const map = useMemo(() => content && retime(content, durationUs), [content, durationUs]);
  const volume = content?.volume ?? 1;
  const { d, read } = useMemo(() => {
    if (!peaks || !map) return { d: '', read: 0 };
    const at = (x: number) => (map.sourceAt((x / zoom) * 1e6) / 1e6) * peaks.perSecond;
    const reach = rising ? height - 3 : height - 8;
    let path = '';
    let read = to;
    for (let i = Math.floor(from / BAR); i * BAR < to; i++) {
      const [a, b] = [at(i * BAR), at((i + 1) * BAR)];
      const [first, last] = [Math.floor(Math.min(a, b)), Math.ceil(Math.max(a, b))];
      if (!peaks.complete && last > peaks.fine.length) {
        read = Math.min(read, i * BAR);
        continue;
      }
      const loud = Math.sqrt(Math.min(1, (loudest(peaks, Math.max(0, first), Math.max(first + 1, last)) / 255) * volume)) * reach;
      if (loud < (rising ? 1 : SILENT)) continue;
      const x = i * BAR - from + 1;
      const h = Math.max(2, loud);
      path += rising ? `M${x} ${height}V${height - h}` : `M${x} ${(height - h) / 2 + 1}V${(height + h) / 2 - 1}`;
    }
    return { d: path, read };
  }, [peaks, map, from, to, height, zoom, rising, volume]);

  if (!content || !asset || to <= from) return null;
  return (
    <View pointerEvents="none" style={[styles.wave, { width: to - from, height }]}>
      <Svg width={to - from} height={height} style={StyleSheet.absoluteFill}>
        <Path d={d} stroke={bars} strokeWidth={2} strokeLinecap={rising ? 'butt' : 'round'} />
      </Svg>
      {read < to && !rising && <Reading left={Math.max(0, read - from)} />}
      {!rising &&
        barOffsets(project, clip)
          .map((offset) => (offset / 1e6) * zoom)
          .filter((x) => x >= from && x <= to)
          .map((x) => <View key={x} style={[styles.beat, { left: x - from - 2.5 }]} />)}
    </View>
  );
});

function Reading({ left }: { left: number }) {
  const pulse = useRef(new Animated.Value(0)).current;
  useEffect(() => {
    const loop = Animated.loop(
      Animated.sequence([
        Animated.timing(pulse, { toValue: 1, duration: 800, easing: Easing.inOut(Easing.ease), useNativeDriver: true }),
        Animated.timing(pulse, { toValue: 0, duration: 800, easing: Easing.inOut(Easing.ease), useNativeDriver: true }),
      ]),
    );
    loop.start();
    return () => loop.stop();
  }, [pulse]);
  return <Animated.View style={[styles.reading, { left, opacity: pulse.interpolate({ inputRange: [0, 1], outputRange: [0.3, 1] }) }]} />;
}

const styles = StyleSheet.create({
  wave: { overflow: 'hidden' },
  reading: { position: 'absolute', right: 0, top: 7, bottom: 7, borderRadius: 4, backgroundColor: '#7fe0a41f' },
  beat: { position: 'absolute', bottom: 2, width: 5, height: 5, borderRadius: 2.5, backgroundColor: color.warn },
});
