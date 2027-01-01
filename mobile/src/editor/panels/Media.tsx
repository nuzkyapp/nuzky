import { useEffect } from 'react';
import { create } from 'zustand';

import { importFailures, withoutSound } from '../../../../src/lib/importText';
import { soundStart } from '../../../../src/lib/soundPlace';
import { clipsOf, removedText } from '../../../../src/lib/usage';
import { call, edit, useEngine } from '../../engine';
import { Import, Stopped, type Progress } from '../../importMedia';
import { say, sayDone } from '../../Messages';
import type { Project } from '../../types';
import { MAIN_TRACK, type Selection } from '../state';

export type Asset = Project['assets'][number];

const IMAGE_US = 3_000_000;

/** Reads files kept in Nuzky's folder, and says which are no media and which videos come without their sound. */
export async function probe(paths: string[]) {
  type Why = { path: string; error: string };
  const { assets, failed, silent } = await call<{ assets: Asset[]; failed: Why[]; silent: Why[] }>('probe', { paths });
  if (failed.length > 0) useEngine.setState({ error: importFailures(failed) });
  if (silent.length > 0) say(withoutSound(silent).join(' '));
  return assets;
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

/** One picture chosen in Photos, probed and kept in Nuzky's folder; null when none was. */
export const pickPicture = () =>
  bringIn((running, onProgress) => running.pickPicture(onProgress)).then((assets) => assets.find((a) => a.kind === 'image') ?? null);

/** Files of `types` chosen in Files, probed and kept in Nuzky's folder. */
export const pickFiles = (types?: string[]) => bringIn((running, onProgress) => running.pickFiles(onProgress, types));

const lengthOf = (asset: Asset) => (asset.kind === 'image' ? IMAGE_US : asset.durationUs);

/** The asset entries a batch needs for media the project does not have yet. */
export function newAssets(project: Project, assets: Asset[]) {
  const fresh = assets.filter((a) => !project.assets.some((p) => p.id === a.id));
  return fresh.length > 0 ? [{ type: 'addAssets' as const, assets: fresh }] : [];
}

/**
 * Puts each asset on the timeline at the playhead as one undo step: videos and pictures one after another into the
 * main track at the cut the playhead is nearest, or with `atEnd` after its last clip, sound on a sound track.
 */
export async function addAtPlayhead(project: Project, assets: Asset[], tUs: number, step?: string, atEnd = false) {
  const main = project.tracks.find((t) => t.id === MAIN_TRACK)?.clips ?? [];
  const after = atEnd ? undefined : [...main].sort((a, b) => a.startUs - b.startUs).find((c) => c.startUs + c.durationUs / 2 > tUs);
  let at = after ? after.startUs : Math.max(0, ...main.map((c) => c.startUs + c.durationUs));
  const cmds: object[] = newAssets(project, assets);
  for (const asset of assets) {
    if (asset.kind === 'audio') {
      cmds.push({ type: 'addClip', assetId: asset.id, startUs: soundStart(project, Math.round(tUs)), trackId: null });
    } else {
      cmds.push({ type: 'addClip', assetId: asset.id, startUs: at, trackId: MAIN_TRACK });
      at += lengthOf(asset);
    }
  }
  return place(cmds, step);
}

/** Puts each video or picture over the main track from the playhead, as one undo step. */
export function addOverlays(project: Project, assets: Asset[], tUs: number, step?: string) {
  const visual = assets.filter((a) => a.kind !== 'audio');
  const cmds = visual.map((a) => ({ type: 'addOverlay', assetId: a.id, startUs: Math.round(tUs), durationUs: null }));
  return place([...newAssets(project, visual), ...cmds], step);
}

/** Shows `asset` in the selected clip instead of its own media, keeping the clip's place and length. */
export function replaceClip(project: Project, selection: Selection, asset: Asset, step?: string) {
  return place([...newAssets(project, [asset]), { type: 'replaceClip', clipId: selection.clipId, assetId: asset.id }], step);
}

/**
 * Brings new assets into the project without putting them on the timeline. Placing them next with the same `step` makes
 * both one undo step. Files the project refuses go when Nuzky next frees what no project uses.
 */
export async function importAssets(assets: Asset[], step: string) {
  if (assets.length > 0) await edit([{ type: 'addAssets', assets }], step);
}

/** Removes assets and their clips, as one undo step. Their files stay, as Undo and other projects may need them. */
export async function removeAssets(project: Project, assets: Asset[]) {
  const clips = assets.reduce((n, a) => n + clipsOf(project, a.id), 0);
  const done = await edit(assets.map((a) => ({ type: 'removeAsset', assetId: a.id })));
  const several = assets.length > 1;
  sayDone(removedText(several ? `${assets.length} files` : assets[0].name, clips, several), done);
}

/** What removing assets takes with it, for the button that does it. */
export function removeLabel(project: Project, assets: Asset[]) {
  const clips = assets.reduce((n, a) => n + clipsOf(project, a.id), 0);
  return `Remove from the project${clips > 0 ? ` with ${clips === 1 ? `${assets.length > 1 ? 'their' : 'its'} clip` : `${clips} clips`}` : ''}`;
}

/** The picture of a file, drawn when it is first asked for; undefined until then, and for a sound. */
export function useThumb(asset: Asset | undefined) {
  const thumb = useThumbs((s) => (asset ? s[asset.path] : undefined));
  useEffect(() => {
    if (asset && !thumb && asset.kind !== 'audio') loadThumb(asset).catch(() => {});
  }, [asset, thumb]);
  return thumb;
}

async function place(cmds: object[], step?: string): Promise<Selection[]> {
  const after = await edit(cmds, step);
  return selections(after.project, after.select);
}

/** The clips named by a snapshot's `select`, with their tracks. */
export function selections(project: Project, clipIds: string[]): Selection[] {
  return project.tracks.flatMap((t) => t.clips.filter((c) => clipIds.includes(c.id)).map((c) => ({ trackId: t.id, clipId: c.id })));
}

/** A picture of the first frame of each video or picture, made once by the engine. */
export const useThumbs = create<Record<string, string>>(() => ({}));

let lastDrawn: Promise<void> = Promise.resolve();

/** Videos are drawn one after another: the engine answers calls in turn, so thirty asked for at once hold up Play and Undo. */
export async function loadThumb(asset: Asset) {
  const known = () => !!useThumbs.getState()[asset.path];
  if (known()) return;
  if (asset.kind === 'image') return useThumbs.setState({ [asset.path]: `file://${asset.path}` });
  const drawn = lastDrawn.then(async () => {
    if (!known()) useThumbs.setState({ [asset.path]: `file://${await call<string>('assetThumb', { asset })}` });
  });
  lastDrawn = drawn.catch(() => {});
  await drawn;
}
