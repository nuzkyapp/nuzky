import { useEffect } from 'react';
import { StyleSheet, View } from 'react-native';
import { create } from 'zustand';

import { call } from '../../engine';
import { color } from '../../theme';
import type { Clip, Project } from '../../types';
import { barOffsets, useBeats } from './Sound';

type Peaks = { peaks: number[]; complete: boolean; perSecond: number };

/** Each sound's waveform by its file, as the engine wrote it beside the prepared sound. */
const usePeaks = create<Record<string, Peaks>>(() => ({}));

const BAR = 4;
const HEIGHT = 22;

/** The waveform of a sound clip with its bars' beat, `pxPerSecond` wide per second of the timeline. */
export function Waveform({ project, clip, width, pxPerSecond }: { project: Project; clip: Clip; width: number; pxPerSecond: number }) {
  const content = clip.content.type === 'media' ? clip.content : null;
  const asset = content ? project.assets.find((a) => a.id === content.assetId) : undefined;
  const peaks = usePeaks((s) => (asset ? s[asset.path] : undefined));
  useBeats((s) => s.shown);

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

  if (!content || !asset) return null;
  const speed = content.speed || 1;
  const bars = Math.floor(width / BAR);
  const level = (i: number) => {
    if (!peaks || peaks.peaks.length === 0) return 0;
    const from = Math.floor(((content.sourceInUs + ((i * BAR) / pxPerSecond) * 1e6 * speed) / 1e6) * peaks.perSecond);
    const to = Math.max(
      from + 1,
      Math.floor(((content.sourceInUs + (((i + 1) * BAR) / pxPerSecond) * 1e6 * speed) / 1e6) * peaks.perSecond),
    );
    let loudest = 0;
    for (let k = from; k < to && k < peaks.peaks.length; k++) loudest = Math.max(loudest, peaks.peaks[k]);
    return Math.sqrt(loudest / 255);
  };
  return (
    <View style={styles.wave}>
      {Array.from({ length: bars }, (_, i) => (
        <View key={i} style={[styles.bar, { height: Math.max(2, level(i) * HEIGHT) }]} />
      ))}
      {barOffsets(project, clip).map((offset) => (
        <View key={offset} style={[styles.beat, { left: (offset / 1e6) * pxPerSecond - 2.5 }]} />
      ))}
    </View>
  );
}

const styles = StyleSheet.create({
  wave: { height: HEIGHT, flexDirection: 'row', alignItems: 'center', gap: BAR - 2, overflow: 'hidden' },
  bar: { width: 2, borderRadius: 1, backgroundColor: '#ffffffa6' },
  beat: { position: 'absolute', bottom: 2, width: 5, height: 5, borderRadius: 2.5, backgroundColor: color.warn },
});
