import { getDocumentAsync } from 'expo-document-picker';
import { Directory, File, Paths } from 'expo-file-system';
import { launchImageLibraryAsync, UIImagePickerPreferredAssetRepresentationMode } from 'expo-image-picker';
import { requestPermissionsAsync } from 'expo-media-library/next';
import { ImageOff } from 'lucide-react-native';
import { Linking, Pressable, StyleSheet } from 'react-native';
import { create } from 'zustand';

import { Notice } from '../../components/Notice';
import { call, edit, localPath, useEngine } from '../../engine';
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

/**
 * Copies a picked file into a folder of its own in Nuzky's folder, under its own name, so the project keeps working
 * after Photos or Files change.
 */
export function keep(source: File, name: string) {
  const folder = new Directory(Paths.document, 'nuzky', 'media', `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`);
  folder.create({ intermediates: true });
  const target = new File(folder, name.replace(/[/\\:]/g, '-'));
  source.copySync(target);
  return localPath(target.uri);
}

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

/** Videos and pictures chosen in Photos, probed and kept in Nuzky's folder; null when Photos refused. */
export async function pickPhotos(): Promise<Asset[] | null> {
  const permission = await requestPermissionsAsync();
  if (!permission.granted) return null;
  const picked = await launchImageLibraryAsync({
    mediaTypes: ['images', 'videos'],
    allowsMultipleSelection: true,
    selectionLimit: 0,
    preferredAssetRepresentationMode: UIImagePickerPreferredAssetRepresentationMode.Current,
  });
  if (picked.canceled) return [];
  return probe(picked.assets.map((item) => keep(new File(item.uri), item.fileName ?? new File(item.uri).name)));
}

/** Videos, pictures and sounds chosen in Files, probed and kept in Nuzky's folder. */
export async function pickFiles(): Promise<Asset[]> {
  const picked = await getDocumentAsync({ type: ['video/*', 'image/*', 'audio/*'], multiple: true, copyToCacheDirectory: true });
  if (picked.canceled) return [];
  return probe(picked.assets.map((item) => keep(new File(item.uri), item.name)));
}

const lengthOf = (asset: Asset) => (asset.kind === 'image' ? IMAGE_US : asset.durationUs);

/** The asset entries a batch needs for media the project does not have yet. */
function newAssets(project: Project, assets: Asset[]) {
  const fresh = assets.filter((a) => !project.assets.some((p) => p.id === a.id));
  return fresh.length > 0 ? [{ type: 'addAssets', assets: fresh }] : [];
}

/**
 * Puts each asset on the timeline at the playhead as one undo step: videos and pictures one after another into the
 * main track at the cut the playhead is nearest, or with `atEnd` after its last clip, sound on a sound track.
 */
export async function addAtPlayhead(project: Project, assets: Asset[], tUs: number, atEnd = false) {
  const main = project.tracks.find((t) => t.id === MAIN_TRACK)?.clips ?? [];
  const after = atEnd ? undefined : [...main].sort((a, b) => a.startUs - b.startUs).find((c) => c.startUs + c.durationUs / 2 > tUs);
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

const styles = StyleSheet.create({ dim: { ...StyleSheet.absoluteFill, backgroundColor: '#00000099' } });
