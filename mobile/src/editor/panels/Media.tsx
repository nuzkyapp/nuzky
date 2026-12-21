import { getDocumentAsync } from 'expo-document-picker';
import { Directory, File, Paths } from 'expo-file-system';
import { launchImageLibraryAsync, UIImagePickerPreferredAssetRepresentationMode } from 'expo-image-picker';
import { requestPermissionsAsync } from 'expo-media-library/next';
import { ImageOff } from 'lucide-react-native';
import { Linking, Pressable, StyleSheet } from 'react-native';
import { create } from 'zustand';

import { importFailures, withoutSound } from '../../../../src/lib/importText';
import { soundStart } from '../../../../src/lib/soundPlace';
import { clipsOf, removedText } from '../../../../src/lib/usage';
import { Notice } from '../../components/Notice';
import { call, edit, localPath, useEngine } from '../../engine';
import { say } from '../../Messages';
import { gallery } from '../../theme';
import type { Project } from '../../types';
import { MAIN_TRACK, type Selection } from '../state';

export type Asset = Project['assets'][number];

const IMAGE_US = 3_000_000;

/** Whether Photos refused Nuzky, which the editor says over itself once the sheet has closed. */
export const usePhotosDenied = create<{ denied: boolean }>(() => ({ denied: false }));

export function PhotosNotice() {
  const denied = usePhotosDenied((s) => s.denied);
  if (!denied) return null;
  const close = () => usePhotosDenied.setState({ denied: false });
  return (
    <>
      <Pressable accessibilityRole="button" accessibilityLabel="Close" onPress={close} style={styles.dim} />
      <Notice
        Icon={ImageOff}
        title="Nuzky can't see your photos"
        text={`Allow access to ${gallery} in Settings to add videos from your library.`}
        action="Open Settings"
        onAction={() => {
          close();
          Linking.openSettings();
        }}
      />
    </>
  );
}

/** Where Nuzky keeps the files the user picked, a folder for each. */
export const MEDIA = '/nuzky/media/';

const newFolder = () => {
  const folder = new Directory(Paths.document, 'nuzky', 'media', `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`);
  folder.create({ intermediates: true });
  return folder;
};

type Picked = { uri: string; name?: string | null };

/**
 * Takes picked files into Nuzky's folder under their own names, so the project keeps working after Photos or Files
 * change: each into a folder of its own, or all into one with `together`, where two of one name still get two. The
 * copy a picker made is moved, so a long video needs its size only once.
 */
export async function keep(picked: Picked[], together = false): Promise<string[]> {
  const paths: string[] = [];
  let shared: Directory | null = null;
  for (const { uri, name } of picked) {
    const source = new File(uri);
    const own = (name ?? source.name).replace(/[/\\:]/g, '-');
    const folder: Directory = together && shared && !new File(shared, own).exists ? shared : newFolder();
    shared ??= folder;
    const target = new File(folder, own);
    if (source.uri.startsWith(Paths.cache.uri)) await source.move(target);
    else await source.copy(target);
    paths.push(localPath(new File(folder, own).uri));
  }
  return paths;
}

/** Reads files kept in Nuzky's folder, and says which are no media and which videos come without their sound. */
export async function probe(paths: string[]) {
  type Why = { path: string; error: string };
  const { assets, failed, silent } = await call<{ assets: Asset[]; failed: Why[]; silent: Why[] }>('probe', { paths });
  if (failed.length > 0) useEngine.setState({ error: importFailures(failed) });
  if (silent.length > 0) say(withoutSound(silent).join(' '));
  return assets;
}

/** The files chosen in Photos, of `kinds`; null when Photos refused. */
export async function choosePhotos(kinds: ('images' | 'videos')[]): Promise<Picked[] | null> {
  const permission = await requestPermissionsAsync();
  if (!permission.granted) return null;
  const picked = await launchImageLibraryAsync({
    mediaTypes: kinds,
    allowsMultipleSelection: true,
    selectionLimit: 0,
    preferredAssetRepresentationMode: UIImagePickerPreferredAssetRepresentationMode.Current,
  });
  return (picked.assets ?? []).map(({ uri, fileName }) => ({ uri, name: fileName }));
}

/** The files chosen in Files, of the MIME types `types`. */
export async function chooseFiles(types: string[]): Promise<Picked[]> {
  const picked = await getDocumentAsync({ type: types, multiple: true, copyToCacheDirectory: true });
  return picked.assets ?? [];
}

/** Videos and pictures chosen in Photos, probed and kept in Nuzky's folder; null when Photos refused. */
export async function pickPhotos(): Promise<Asset[] | null> {
  const picked = await choosePhotos(['images', 'videos']);
  return picked && probe(await keep(picked));
}

/** Videos, pictures and sounds chosen in Files, probed and kept in Nuzky's folder. */
export const pickFiles = async (types = ['video/*', 'image/*', 'audio/*']) => probe(await keep(await chooseFiles(types)));

/** Deletes kept files the project did not take. */
export function discard(paths: string[]) {
  for (const path of paths) {
    const file = new File(encodeURI(`file://${path}`));
    const folder = file.parentDirectory;
    if (!path.includes(MEDIA) || !file.exists) continue;
    file.delete();
    if (folder.list().length === 0) folder.delete();
  }
}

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
export async function addAtPlayhead(project: Project, assets: Asset[], tUs: number, step?: string) {
  const main = project.tracks.find((t) => t.id === MAIN_TRACK)?.clips ?? [];
  const after = [...main].sort((a, b) => a.startUs - b.startUs).find((c) => c.startUs + c.durationUs / 2 > tUs);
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
 * both one undo step. Files the project refuses are not kept.
 */
export async function importAssets(assets: Asset[], step: string) {
  if (assets.length === 0) return;
  await edit([{ type: 'addAssets', assets }], step).catch((e) => {
    discard(assets.map((a) => a.path));
    throw e;
  });
}

/** Removes assets and their clips, as one undo step. Their files stay, as Undo and other projects may need them. */
export async function removeAssets(project: Project, assets: Asset[]) {
  const clips = assets.reduce((n, a) => n + clipsOf(project, a.id), 0);
  await edit(assets.map((a) => ({ type: 'removeAsset', assetId: a.id })));
  say(removedText(assets.length === 1 ? assets[0].name : `${assets.length} files`, clips));
}

/** What removing assets takes with it, for the button that does it. */
export function removeLabel(project: Project, assets: Asset[]) {
  const clips = assets.reduce((n, a) => n + clipsOf(project, a.id), 0);
  return `Remove from the project${clips > 0 ? ` with ${clips === 1 ? 'its clip' : `${clips} clips`}` : ''}`;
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

export async function loadThumb(asset: Asset) {
  if (useThumbs.getState()[asset.path]) return;
  const uri = asset.kind === 'image' ? `file://${asset.path}` : `file://${await call<string>('assetThumb', { asset })}`;
  useThumbs.setState({ [asset.path]: uri });
}

const styles = StyleSheet.create({ dim: { ...StyleSheet.absoluteFill, backgroundColor: '#00000099' } });
