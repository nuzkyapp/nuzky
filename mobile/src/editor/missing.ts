import { Alert } from 'react-native';
import { create } from 'zustand';

import { fileName, relinkedText } from '../../../src/lib/importText';
import { lengthText } from '../../../src/lib/time';
import { clipAssets } from '../../../src/lib/usage';
import type { Asset } from '../../../src/lib/types';
import { showActionSheet } from '../ActionSheet';
import { acceptLate, message, result, useEngine } from '../engine';
import { Import, together } from '../importMedia';
import { sayDone, sayWhy } from '../Messages';
import { gallery } from '../theme';
import type { Snapshot } from '../types';
import { undoOffer } from './clipActions';
import { AI_EDITING } from './state';

/** The assets whose files are gone; `used` leaves out those no clip shows or plays. */
export function lostAssets({ project, missing }: Pick<Snapshot, 'project' | 'missing'>, used = false): Asset[] {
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

/** What tells a file from another one: its length, its picture's size, or both. */
const facts = ({ kind, durationUs, width, height }: Asset) =>
  [kind !== 'image' && lengthText(durationUs), kind !== 'audio' && `${width} × ${height}`].filter(Boolean).join(', ');

/** Asks whether a picked file that is no copy of the lost one takes its place in every clip. */
const askOther = (lost: Asset, picked: Asset) =>
  new Promise<boolean>((resolve) =>
    Alert.alert(
      `Is this the same ${lostKind(lost)}?`,
      `${picked.name} is ${facts(picked)}. ${lost.name} was ${facts(lost)}. Every clip of ${lost.name} will use the picked file.`,
      [
        { text: 'Cancel', style: 'cancel', onPress: () => resolve(false) },
        { text: 'Use it', onPress: () => resolve(true) },
      ],
      { cancelable: true, onDismiss: () => resolve(false) },
    ),
  );

type Relinked = { snapshot: Snapshot; relinked: string[]; other?: undefined } | { other: Asset };

/**
 * Lets the user pick the lost file of `asset` again and points the project at it as one undo step: its clips, their
 * settings and its credit stay. Other lost files picked with it are found by their names. A file of another length or
 * shape asks first.
 */
export async function findLost(asset: Asset) {
  if (useFinding.getState().assetId) return;
  const { snapshot } = useEngine.getState();
  if (!snapshot) return;
  if (snapshot.openRunLabel) return sayWhy(AI_EDITING);
  useFinding.setState({ assetId: asset.id });
  const files = new Import();
  try {
    const picked = await choose(asset, files);
    if (picked.length === 0) return;
    const paths = await together(picked);
    const same = (path: string) => fileName(path).toLowerCase() === fileName(asset.path).toLowerCase();
    const path = paths.find(same) ?? paths[0];
    const args = { assetId: asset.id, path, epoch: snapshot.sessionEpoch };
    let done = await result<Relinked>('relink', args);
    if (done.other) {
      if (!(await askOther(asset, done.other))) return files.discard();
      done = await result<Relinked>('relink', { ...args, sure: true });
    }
    files.done();
    if (done.other || !acceptLate(done.snapshot)) return;
    const text = relinkedText(asset.name, done.relinked.length - 1, done.snapshot.missing.length);
    sayDone(text, done.snapshot, undoOffer(done.snapshot));
  } catch (e) {
    files.discard();
    useEngine.setState({ error: message(e) });
  } finally {
    useFinding.setState({ assetId: null });
  }
}
