import { create } from 'zustand';

import { fileName, relinkedText } from '../../../src/lib/importText';
import { clipAssets } from '../../../src/lib/usage';
import type { Asset } from '../../../src/lib/types';
import { showActionSheet } from '../ActionSheet';
import { acceptLate, ask, message, useEngine } from '../engine';
import { say } from '../Messages';
import { gallery } from '../theme';
import type { Snapshot } from '../types';
import { MEDIA, chooseFiles, choosePhotos, discard, keep } from './panels/Media';
import { AI_EDITING } from './state';

/** The assets whose files are gone; `used` leaves out those no clip shows or plays. */
export function lostAssets({ project, missing }: Snapshot, used = false): Asset[] {
  const shown = new Set(project.tracks.flatMap((t) => t.clips.flatMap(clipAssets)));
  return project.assets.filter((a) => missing.includes(a.id) && (!used || shown.has(a.id)));
}

/** What the user calls a lost file: a sound, a photo or a video. */
export const lostKind = ({ kind }: Asset) => (kind === 'audio' ? 'sound' : kind === 'image' ? 'photo' : 'video');

/** The lost asset being looked for. */
export const useFinding = create<{ assetId: string | null }>(() => ({ assetId: null }));

/** The files picked for a lost one: sounds in Files, videos and photos there or in Photos; null when Photos refused. */
async function choose({ kind }: Asset) {
  if (kind === 'audio') return chooseFiles(['audio/*']);
  const from = await new Promise<number>((resolve) =>
    showActionSheet({ options: [gallery, 'Files', 'Cancel'], cancelButtonIndex: 2 }, resolve),
  );
  if (from === 0) return choosePhotos([kind === 'image' ? 'images' : 'videos']);
  return from === 1 ? chooseFiles([`${kind}/*`]) : [];
}

/**
 * Lets the user pick the lost file of `asset` again and points the project at it as one undo step: its clips, their
 * settings and its credit stay. Other lost files picked with it are found by their names.
 */
export async function findLost(asset: Asset) {
  if (useFinding.getState().assetId) return;
  const { snapshot } = useEngine.getState();
  if (!snapshot) return;
  if (snapshot.openRunLabel) return useEngine.setState({ error: AI_EDITING });
  useFinding.setState({ assetId: asset.id });
  try {
    const picked = await choose(asset);
    if (picked === null) throw new Error(`Allow access to ${gallery} in Settings to find it there.`);
    if (picked.length === 0) return;
    const paths = await keep(picked, true);
    const same = (path: string) => fileName(path).toLowerCase() === fileName(asset.path).toLowerCase();
    const path = paths.find(same) ?? paths[0];
    const args = { assetId: asset.id, path, epoch: snapshot.sessionEpoch };
    const done = await ask<{ snapshot: Snapshot; relinked: string[] }>('relink', args).catch((e) => {
      discard(paths);
      throw e;
    });
    // The engine may name the same place by another path, as iOS does with /private in front of /var.
    const kept = (path: string) => path.slice(path.indexOf(MEDIA));
    const taken = new Set(done.snapshot.project.assets.map((a) => kept(a.path)));
    discard(paths.filter((p) => !taken.has(kept(p))));
    if (acceptLate(done.snapshot)) say(relinkedText(asset.name, done.relinked.length - 1, done.snapshot.missing.length));
  } catch (e) {
    useEngine.setState({ error: message(e) });
  } finally {
    useFinding.setState({ assetId: null });
  }
}
