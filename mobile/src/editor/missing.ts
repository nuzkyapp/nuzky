import { create } from 'zustand';

import { fileName, relinkedText } from '../../../src/lib/importText';
import { clipAssets } from '../../../src/lib/usage';
import type { Asset } from '../../../src/lib/types';
import { showActionSheet } from '../ActionSheet';
import { acceptLate, message, result, useEngine } from '../engine';
import { Import, together } from '../importMedia';
import { say } from '../Messages';
import { gallery } from '../theme';
import type { Snapshot } from '../types';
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

/** The files picked for a lost one, copied into Nuzky's folder: sounds in Files, videos and photos there or in Photos. */
async function choose({ kind }: Asset, into: Import): Promise<string[]> {
  if (kind === 'audio') return into.pickFiles(() => {}, ['audio/*']);
  const from = await new Promise<number>((resolve) =>
    showActionSheet({ options: [gallery, 'Files', 'Cancel'], cancelButtonIndex: 2 }, resolve),
  );
  if (from === 0) return into.pickPhotos(() => {});
  return from === 1 ? into.pickFiles(() => {}, [`${kind}/*`]) : [];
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
  const files = new Import();
  try {
    const picked = await choose(asset, files);
    if (picked.length === 0) return;
    const paths = await together(picked);
    const same = (path: string) => fileName(path).toLowerCase() === fileName(asset.path).toLowerCase();
    const path = paths.find(same) ?? paths[0];
    const args = { assetId: asset.id, path, epoch: snapshot.sessionEpoch };
    const done = await result<{ snapshot: Snapshot; relinked: string[] }>('relink', args);
    files.done();
    if (acceptLate(done.snapshot)) say(relinkedText(asset.name, done.relinked.length - 1, done.snapshot.missing.length));
  } catch (e) {
    files.discard();
    useEngine.setState({ error: message(e) });
  } finally {
    useFinding.setState({ assetId: null });
  }
}
