import { useEffect, useState } from 'react';

import type { LayerBounds } from '../../../src/lib/types';
import { call, useEngine } from '../engine';
import type { Project } from '../types';

/** The layers of the picture under the playhead, bottom to top, read again as it moves and the project changes. */
export function useLayers(wanted: boolean) {
  const tUs = useEngine((s) => (s.transport.playing ? null : s.transport.tUs));
  const revision = useEngine((s) => s.snapshot?.revision);
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const [layers, setLayers] = useState<LayerBounds[]>([]);
  const asked = wanted && tUs !== null;
  useEffect(() => {
    if (!asked) return;
    let stale = false;
    call<LayerBounds[]>('layers', { tUs })
      .then((all) => !stale && setLayers(all))
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [asked, tUs, revision, epoch]);
  return [layers, setLayers] as const;
}

/** How the canvas lies in the preview's box: points per canvas pixel, and the corner it starts at. */
export function placeCanvas(project: Project, box: { width: number; height: number }) {
  const { width: cw, height: ch } = project.canvas;
  const k = Math.min(box.width / cw, box.height / ch);
  return { cw, ch, k, ox: (box.width - cw * k) / 2, oy: (box.height - ch * k) / 2 };
}
