import { create } from 'zustand';

import { sessionEpoch, startJob, useEngine, waitJob } from '../../engine';
import type { Project } from '../../types';

type Asset = Project['assets'][number];

/** Pictures of a file, `intervalUs` of its time apart; null for one not drawn yet. */
export type Strip = { pictures: (string | null)[]; intervalUs: number };

/** The pictures as the engine names them; `exact` once each is near enough to its place. */
type Drawn = { pictures: (string | null)[]; intervalUs: number; exact: boolean };

/** The pictures clips are drawn with, by the file they come from; null for a file that has none. */
export const useStrips = create<Record<string, Strip | null>>(() => ({}));

let asked = new Set<string>();
/** The files the timeline shows that have no pictures yet, and those that show only their nearest keyframes. */
let bare: Asset[] = [];
let rough: Asset[] = [];
let working = false;

/** Has the pictures made again when the timeline next shows them, as after the cache they lay in was cleared. */
export function forgetStrips() {
  asked = new Set();
  bare = [];
  rough = [];
  useStrips.setState({}, true);
}

useEngine.subscribe((now, before) => {
  if (now.snapshot?.sessionEpoch !== before.snapshot?.sessionEpoch) forgetStrips();
});

/** Gets the pictures of a clip's file once. */
export function loadStrip(asset: Asset) {
  if (asked.has(asset.path)) return;
  asked.add(asset.path);
  bare.push(asset);
  work();
}

/**
 * Draws one file after another, so a project of many files does not decode them all at once: first the keyframes of the
 * files on the screen, then of the rest of the timeline, so scrolling there finds them, and only then the exact pictures.
 */
async function work() {
  if (working) return;
  working = true;
  try {
    for (;;) {
      const next = bare.shift() ?? ahead();
      if (next) {
        const strip = await draw(next, false);
        if (strip && !strip.exact) rough.push(next);
        continue;
      }
      const inexact = rough.shift();
      if (!inexact) return;
      await draw(inexact, true);
    }
  } finally {
    working = false;
  }
}

/** The next file with a picture on the timeline that nothing asked for yet. */
function ahead(): Asset | undefined {
  const { snapshot } = useEngine.getState();
  if (!snapshot) return undefined;
  const { project, missing } = snapshot;
  for (const { clips } of project.tracks) {
    for (const { content } of clips) {
      if (content.type !== 'media') continue;
      const asset = project.assets.find((a) => a.id === content.assetId);
      if (!asset || asset.kind === 'audio' || missing.includes(asset.id) || asked.has(asset.path)) continue;
      asked.add(asset.path);
      return asset;
    }
  }
  return undefined;
}

/** Draws the pictures of a file and shows them as they come. */
async function draw({ id, path }: Asset, exact: boolean): Promise<Drawn | null> {
  const epoch = sessionEpoch();
  let shown: Drawn | null = null;
  const show = (drawn: Drawn | null | undefined) => {
    if (!drawn || drawn === shown || sessionEpoch() !== epoch || !asked.has(path)) return;
    shown = drawn;
    const pictures = drawn.pictures.map((picture) => picture && `file://${picture}`);
    useStrips.setState({ [path]: { pictures, intervalUs: drawn.intervalUs } });
  };
  try {
    const job = await startJob('filmstrip', { assetId: id, exact });
    const unsubscribe = useEngine.subscribe((s) => show(s.jobs[job]?.result));
    const { result } = await waitJob(job);
    unsubscribe();
    show(result);
  } catch {
    // The clip keeps its plain colour.
  }
  if (sessionEpoch() !== epoch || !asked.has(path)) return null;
  if (!shown && !exact) useStrips.setState({ [path]: null });
  return shown;
}
