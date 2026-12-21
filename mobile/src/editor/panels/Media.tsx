import { create } from 'zustand';

import { call, edit, useEngine } from '../../engine';
import { Import, Stopped, type Progress } from '../../importMedia';
import type { Project } from '../../types';
import { MAIN_TRACK, type Selection } from '../state';

export type Asset = Project['assets'][number];

const IMAGE_US = 3_000_000;

async function probe(paths: string[]) {
  const result = await call<{ assets: Asset[]; failed: { path: string }[] }>('probe', { paths });
  if (result.failed.length > 0) {
    const names = result.failed.map((f) => f.path.split('/').pop()!);
    useEngine.setState({
      error: `${names.join(', ')} ${names.length === 1 ? 'is not a video, audio or image file' : 'are not video, audio or image files'}`,
    });
  }
  return result.assets;
}

/** The import of what is being picked, and how far it is once the picker is closed. */
export const picking = create<{ running: Import | null; progress: Progress | null }>(() => ({ running: null, progress: null }));

/** Lets `pick` copy files into Nuzky's folder and probes them; `picking` can stop it. */
async function bringIn(pick: (running: Import, onProgress: (progress: Progress) => void) => Promise<string[]>): Promise<Asset[]> {
  const running = new Import();
  picking.setState({ running, progress: null });
  try {
    const paths = await pick(running, (progress) => picking.setState({ progress }));
    const assets = paths.length > 0 ? await probe(paths) : [];
    running.done();
    return assets;
  } catch (e) {
    running.discard();
    if (e instanceof Stopped) return [];
    throw e;
  } finally {
    picking.setState({ running: null, progress: null });
  }
}

/** Videos and pictures chosen in Photos, probed and kept in Nuzky's folder. */
export const pickPhotos = () => bringIn((running, onProgress) => running.pickPhotos(onProgress));

/** Videos, pictures and sounds chosen in Files, probed and kept in Nuzky's folder. */
export const pickFiles = () => bringIn((running, onProgress) => running.pickFiles(onProgress));

const lengthOf = (asset: Asset) => (asset.kind === 'image' ? IMAGE_US : asset.durationUs);

/** The asset entries a batch needs for media the project does not have yet. */
function newAssets(project: Project, assets: Asset[]) {
  const fresh = assets.filter((a) => !project.assets.some((p) => p.id === a.id));
  return fresh.length > 0 ? [{ type: 'addAssets', assets: fresh }] : [];
}

/**
 * Puts each asset on the timeline at the playhead as one undo step: videos and pictures one after another into the
 * main track at the cut the playhead is nearest, sound on a sound track.
 */
export async function addAtPlayhead(project: Project, assets: Asset[], tUs: number) {
  const main = project.tracks.find((t) => t.id === MAIN_TRACK)?.clips ?? [];
  const after = [...main].sort((a, b) => a.startUs - b.startUs).find((c) => c.startUs + c.durationUs / 2 > tUs);
  let at = after ? after.startUs : Math.max(0, ...main.map((c) => c.startUs + c.durationUs));
  const cmds: object[] = newAssets(project, assets);
  for (const asset of assets) {
    if (asset.kind === 'audio') {
      cmds.push({ type: 'addClip', assetId: asset.id, startUs: Math.round(tUs), trackId: null });
    } else {
      cmds.push({ type: 'addClip', assetId: asset.id, startUs: at, trackId: MAIN_TRACK });
      at += lengthOf(asset);
    }
  }
  return place(cmds);
}

/** Puts each video or picture over the main track from the playhead, as one undo step. */
export function addOverlays(project: Project, assets: Asset[], tUs: number) {
  const visual = assets.filter((a) => a.kind !== 'audio');
  return place([
    ...newAssets(project, visual),
    ...visual.map((a) => ({ type: 'addOverlay', assetId: a.id, startUs: Math.round(tUs), durationUs: null })),
  ]);
}

/** Shows `asset` in the selected clip instead of its own media, keeping the clip's place and length. */
export function replaceClip(project: Project, selection: Selection, asset: Asset) {
  return place([...newAssets(project, [asset]), { type: 'replaceClip', clipId: selection.clipId, assetId: asset.id }]);
}

async function place(cmds: object[]): Promise<Selection[]> {
  const after = await edit(cmds);
  return selections(after.project, after.select);
}

/** The clips named by a snapshot's `select`, with their tracks. */
export function selections(project: Project, clipIds: string[]): Selection[] {
  return project.tracks.flatMap((t) => t.clips.filter((c) => clipIds.includes(c.id)).map((c) => ({ trackId: t.id, clipId: c.id })));
}

/** A picture of the first frame of each video or picture, made once by the engine. */
export const useThumbs = create<Record<string, string>>(() => ({}));

export async function loadThumb(asset: Asset) {
  if (useThumbs.getState()[asset.path]) return;
  const uri = asset.kind === 'image' ? `file://${asset.path}` : `file://${await call<string>('assetThumb', { asset })}`;
  useThumbs.setState({ [asset.path]: uri });
}
