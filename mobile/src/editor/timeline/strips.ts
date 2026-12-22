import { create } from 'zustand';

import { runJob, useEngine } from '../../engine';
import type { Project } from '../../types';

type Asset = Project['assets'][number];

/** Pictures of a file, `intervalUs` of its time apart. */
export type Strip = { pictures: string[]; intervalUs: number };

/** The pictures clips are drawn with, by the file they come from; null for a file that has none. */
export const useStrips = create<Record<string, Strip | null>>(() => ({}));

let asked = new Set<string>();
let line = Promise.resolve();

const epochNow = () => useEngine.getState().snapshot?.sessionEpoch;

/** Has the pictures made again when the timeline next shows them, as after the cache they lay in was cleared. */
export function forgetStrips() {
  asked = new Set();
  useStrips.setState({}, true);
}

useEngine.subscribe((now, before) => {
  if (now.snapshot?.sessionEpoch !== before.snapshot?.sessionEpoch) forgetStrips();
});

/** Gets the pictures of a clip's file once, one file after another, so a project of many files does not decode them all at once. */
export function loadStrip(asset: Asset) {
  const { id, path } = asset;
  if (asked.has(path)) return;
  asked.add(path);
  const epoch = epochNow();
  line = line.then(async () => {
    if (epochNow() !== epoch) return;
    const job = await runJob('filmstrip', { assetId: id }).catch(() => null);
    if (epochNow() !== epoch) return;
    const strip: Strip | null = job?.result ?? null;
    useStrips.setState({ [path]: strip && { ...strip, pictures: strip.pictures.map((picture) => `file://${picture}`) } });
  });
}
