import { useEffect, useMemo } from 'react';
import { StyleSheet, View } from 'react-native';
import Svg, { Path } from 'react-native-svg';
import { create } from 'zustand';

import { call } from '../../engine';
import { color } from '../../theme';
import type { Clip, Project } from '../../types';
import { barOffsets, useBeats } from './Sound';

type Peaks = { peaks: number[]; complete: boolean; perSecond: number };

/** Each sound's waveform by its file, as the engine wrote it beside the prepared sound. */
const usePeaks = create<Record<string, Peaks>>(() => ({}));

const BAR = 3;
const CHUNK = 1200;
const BARS = '#7fe0a466';

/**
 * The waveform of a sound clip, mirrored around its middle and `height` tall at its loudest, with its bars' beat;
 * `pxPerSecond` wide per second of the timeline. It is drawn in pieces so a long sound needs no huge picture.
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

  const sourceInUs = content?.sourceInUs ?? 0;
  const speed = content?.speed || 1;
  const pieces = useMemo(() => {
    const bars = Math.floor(width / BAR);
    const level = (i: number) => {
      if (!peaks || peaks.peaks.length === 0) return 0;
      const at = (px: number) => Math.floor(((sourceInUs + (px / pxPerSecond) * 1e6 * speed) / 1e6) * peaks.perSecond);
      const from = at(i * BAR);
      const to = Math.max(from + 1, at((i + 1) * BAR));
      let loudest = 0;
      for (let k = from; k < to && k < peaks.peaks.length; k++) loudest = Math.max(loudest, peaks.peaks[k]);
      return Math.sqrt(loudest / 255);
    };
    const reach = height - 8;
    return Array.from({ length: Math.ceil(width / CHUNK) }, (_, piece) => {
      const to = Math.min(bars, Math.floor(((piece + 1) * CHUNK) / BAR));
      let d = '';
      for (let i = Math.floor((piece * CHUNK) / BAR); i < to; i++) {
        const h = Math.max(2, level(i) * reach);
        d += `M${i * BAR - piece * CHUNK + 1} ${(height - h) / 2 + 1}V${(height + h) / 2 - 1}`;
      }
      return d;
    });
  }, [peaks, width, height, sourceInUs, speed, pxPerSecond]);

  if (!content || !asset) return null;
  return (
    <View pointerEvents="none" style={[styles.wave, { width, height }]}>
      {pieces.map((d, piece) => (
        <Svg
          key={piece}
          width={Math.min(CHUNK, width - piece * CHUNK)}
          height={height}
          style={{ left: piece * CHUNK, position: 'absolute' }}>
          <Path d={d} stroke={BARS} strokeWidth={2} strokeLinecap="round" />
        </Svg>
      ))}
      {barOffsets(project, clip).map((offset) => (
        <View key={offset} style={[styles.beat, { left: (offset / 1e6) * pxPerSecond - 2.5 }]} />
      ))}
    </View>
  );
}

const styles = StyleSheet.create({
  wave: { position: 'absolute', left: 0, top: 0, overflow: 'hidden' },
  beat: { position: 'absolute', bottom: 2, width: 5, height: 5, borderRadius: 2.5, backgroundColor: color.warn },
});
