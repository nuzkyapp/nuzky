import { Image } from 'expo-image';
import {
  addListener,
  Album,
  AssetField,
  MediaType,
  presentPermissionsPicker,
  Query,
  requestPermissionsAsync,
  type AssetMetadata,
} from 'expo-media-library/next';
import { Folder, Images } from 'lucide-react-native';
import { useCallback, useEffect, useState } from 'react';
import { FlatList, Linking, Platform, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { showActionSheet } from '../ActionSheet';
import { call, fail, fileUri } from '../engine';
import { useLayout, useRoom } from '../layout';
import type { Source } from '../importMedia';
import { FIXED_TEXT, color, font, gallery, time } from '../theme';
import type { Project } from '../types';
import { Button } from '../ui';

export const FILTERS = ['All', 'Videos', 'Photos', 'Favorites'] as const;
type Filter = (typeof FILTERS)[number];

/** Android has no date of recording for a video that was not filmed on the phone, such as one Nuzky exported. */
const NEWEST = Platform.OS === 'android' ? AssetField.MODIFICATION_TIME : AssetField.CREATION_TIME;
const PAGE = 90;
const COLUMNS = 4;
const PHOTO_US = 3_000_000;
const LIBRARY = Platform.OS === 'ios' ? 'Recents' : 'All photos';

/** A video, photo or sound picked for a project: of the library, or with a `path` one Nuzky has a copy of already. */
export type Pick = {
  key: string;
  source: Source;
  path: string | null;
  picture: string | null;
  durationUs: number;
  kind: 'video' | 'image' | 'audio';
  /** The file's name, where the system tells it. */
  name?: string;
};

export const fromLibrary = (item: AssetMetadata): Pick => ({
  key: item.id,
  source: { uri: item.id, modified: item.modificationTime },
  path: null,
  picture: item.id,
  durationUs: item.mediaType === MediaType.VIDEO ? (item.duration ?? 0) * 1000 : PHOTO_US,
  kind: item.mediaType === MediaType.VIDEO ? 'video' : 'image',
  name: item.filename ?? undefined,
});

type Asset = Project['assets'][number];

/** A file a picker brought, once the engine read it. */
export async function fromAsset(asset: Asset): Promise<Pick> {
  const picture =
    asset.kind === 'audio'
      ? null
      : asset.kind === 'image'
        ? fileUri(asset.path)
        : await call<string>('assetThumb', { asset }).then(
            (path) => `file://${path}`,
            () => null,
          );
  const durationUs = asset.kind === 'image' ? PHOTO_US : asset.durationUs;
  return { key: asset.path, source: { uri: asset.path }, path: asset.path, picture, durationUs, kind: asset.kind, name: asset.name };
}

type Access = 'asking' | 'all' | 'limited' | 'denied';

/** The phone's own videos and photos, page by page, once the user lets Nuzky see them. */
export function usePhotoLibrary(filter: Filter = 'All') {
  const [access, setAccess] = useState<Access>('asking');
  const [items, setItems] = useState<AssetMetadata[]>([]);
  const [done, setDone] = useState(false);
  const [album, setAlbum] = useState<{ album: Album; title: string } | null>(null);
  const sees = access === 'all' || access === 'limited';

  useEffect(() => {
    requestPermissionsAsync()
      .then((p) => setAccess(!p.granted ? 'denied' : p.accessPrivileges === 'limited' ? 'limited' : 'all'))
      .catch(() => setAccess('denied'));
  }, []);

  const load = useCallback(
    async (offset: number) => {
      let query = new Query().orderBy({ key: NEWEST, ascending: false }).limit(PAGE).offset(offset);
      if (album) query = query.album(album.album);
      if (filter === 'Videos') query = query.eq(AssetField.MEDIA_TYPE, MediaType.VIDEO);
      else if (filter === 'Photos') query = query.eq(AssetField.MEDIA_TYPE, MediaType.IMAGE);
      else query = query.within(AssetField.MEDIA_TYPE, [MediaType.VIDEO, MediaType.IMAGE]);
      if (filter === 'Favorites') query = query.eq(AssetField.IS_FAVORITE, true);
      const page = await query.exeForMetadata();
      setItems((all) => (offset === 0 ? page : [...all, ...page]));
      setDone(page.length < PAGE);
    },
    [album, filter],
  );

  useEffect(() => {
    if (!sees) return;
    const reload = () => load(0).catch(fail);
    reload();
    if (access !== 'limited') return;
    const changes = addListener(reload);
    return () => changes.remove();
  }, [sees, access, load]);

  const chooseAlbum = async () => {
    const albums = await Album.getAll();
    const titles = await Promise.all(albums.map((a) => a.getTitle()));
    showActionSheet({ options: [LIBRARY, ...titles, 'Cancel'], cancelButtonIndex: titles.length + 1, userInterfaceStyle: 'dark' }, (i) => {
      if (i === 0) setAlbum(null);
      else if (i <= titles.length) setAlbum({ album: albums[i - 1], title: titles[i - 1] });
    });
  };

  const allowMore = () =>
    presentPermissionsPicker()
      .then(() => load(0))
      .catch(fail);

  return { access, sees, items, title: album?.title ?? LIBRARY, more: () => !done && load(items.length).catch(() => {}), chooseAlbum, allowMore };
}

export type PhotoLibrary = ReturnType<typeof usePhotoLibrary>;

/** The library as squares, four to a row, after one that imports from Files; without access, the system's pickers in its place. */
export function LibraryGrid({
  library: { access, sees, items, more, allowMore },
  busy,
  orderOf,
  noteOf,
  onPick,
  onFiles,
  onPhotos,
  alone,
}: {
  library: PhotoLibrary;
  busy: boolean;
  /** The place of an item among the picked ones from 0, or -1. */
  orderOf: (key: string) => number;
  /** What keeps an item from being picked now, in a word or two. */
  noteOf?: (item: Pick) => string | null;
  onPick: (item: Pick) => void;
  onFiles: () => void;
  onPhotos: () => void;
  /** It has a page to itself, down to the end of the window, and Files is a button beside it. */
  alone?: boolean;
}) {
  const { width } = useRoom();
  const { bottom } = useSafeAreaInsets();
  const stacked = useLayout() === 'stacked';
  const tile = (width - (COLUMNS - 1) * 2) / COLUMNS;
  if (access === 'denied')
    return (
      <View style={[styles.denied, stacked && styles.deniedOver, alone && styles.alone]}>
        <Text style={styles.deniedText}>Nuzky can't see your library. Pick what this project needs:</Text>
        <Button kind="raised" Icon={Images} label={`Pick from ${gallery}`} disabled={busy} onPress={onPhotos} />
        <Button kind="raised" Icon={Folder} label="Import from Files" disabled={busy} onPress={onFiles} />
        <Pressable accessibilityRole="button" onPress={() => Linking.openSettings()} style={styles.link}>
          <Text style={styles.linkLabel}>Allow access in Settings</Text>
        </Pressable>
      </View>
    );
  return (
    <>
      {access === 'limited' && (
        <View style={[styles.limited, alone && styles.alone]}>
          <Text style={styles.limitedText}>Nuzky sees only what you allowed.</Text>
          <Pressable accessibilityRole="button" onPress={allowMore} style={styles.link}>
            <Text style={styles.linkLabel}>Allow more</Text>
          </Pressable>
        </View>
      )}
      <FlatList<AssetMetadata | null>
        data={sees ? (alone ? items : [null, ...items]) : []}
        style={styles.flex}
        numColumns={COLUMNS}
        keyExtractor={(item) => item?.id ?? 'files'}
        columnWrapperStyle={styles.gridRow}
        contentContainerStyle={[styles.grid, alone && { paddingBottom: bottom }]}
        onEndReached={more}
        renderItem={({ item }) => {
          if (!item)
            return (
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Import from Files"
                disabled={busy}
                onPress={onFiles}
                style={[styles.tile, styles.files, { width: tile, height: tile }]}>
                <Folder size={22} color={color.fg} />
                <Text style={styles.filesLabel}>Files</Text>
              </Pressable>
            );
          const pick = fromLibrary(item);
          const order = orderOf(item.id);
          const on = order >= 0;
          const note = on ? null : noteOf?.(pick);
          return (
            <Pressable
              accessibilityRole="checkbox"
              accessibilityState={{ checked: on, disabled: !!note }}
              accessibilityLabel={item.filename ?? 'Item'}
              accessibilityHint={note ?? undefined}
              disabled={busy}
              onPress={() => onPick(pick)}
              style={[styles.tile, { width: tile, height: tile }]}>
              <Image source={{ uri: item.id }} style={StyleSheet.absoluteFill} contentFit="cover" recyclingKey={item.id} />
              {on && <View pointerEvents="none" style={styles.picked} />}
              {note && <View pointerEvents="none" style={styles.unfit} />}
              <View style={[styles.select, on && styles.selectOn]}>{on && <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.order}>{order + 1}</Text>}</View>
              {note ? (
                <View style={[styles.note, { top: tile - 26 }]}>
                  <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.noteLabel}>
                    {note}
                  </Text>
                </View>
              ) : (
                item.mediaType === MediaType.VIDEO &&
                item.duration !== null && <Text maxFontSizeMultiplier={FIXED_TEXT} style={[styles.duration, { top: tile - 20 }]}>{time(item.duration * 1e3)}</Text>
              )}
            </Pressable>
          );
        }}
      />
    </>
  );
}

const tabular = { fontVariant: ['tabular-nums' as const] };

const styles = StyleSheet.create({
  flex: { flex: 1 },
  denied: { flex: 1, justifyContent: 'center', gap: 12, paddingHorizontal: 20 },
  /** Ends over the fold of a tall window. */
  deniedOver: { justifyContent: 'flex-start', paddingTop: 24 },
  alone: { paddingHorizontal: 28 },
  deniedText: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21, paddingBottom: 4 },
  link: { minHeight: 44, justifyContent: 'center', alignItems: 'center' },
  linkLabel: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
  limited: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12, paddingHorizontal: 16 },
  limitedText: { flexShrink: 1, color: color.muted, fontFamily: font.regular, fontSize: 13 },
  files: { alignItems: 'center', justifyContent: 'center', gap: 6 },
  filesLabel: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  grid: { gap: 2 },
  gridRow: { gap: 2 },
  tile: { backgroundColor: color.raised, overflow: 'hidden' },
  picked: { ...StyleSheet.absoluteFill, backgroundColor: '#00000040', borderWidth: 3, borderColor: color.accent },
  unfit: { ...StyleSheet.absoluteFill, backgroundColor: '#00000073' },
  select: {
    position: 'absolute',
    top: 6,
    right: 6,
    width: 22,
    height: 22,
    borderRadius: 11,
    borderWidth: 1.5,
    borderColor: '#ffffffd0',
    backgroundColor: '#00000030',
    alignItems: 'center',
    justifyContent: 'center',
  },
  selectOn: { backgroundColor: color.accentStrong, borderColor: '#fff' },
  order: { color: '#fff', fontFamily: font.bold, fontSize: 12, ...tabular },
  duration: {
    position: 'absolute',
    left: 8,
    color: '#fff',
    fontFamily: font.semibold,
    fontSize: 11,
    textShadowColor: '#000000b0',
    textShadowOffset: { width: 0, height: 1 },
    textShadowRadius: 4,
    ...tabular,
  },
  note: { position: 'absolute', left: 6, right: 6, alignItems: 'flex-start' },
  noteLabel: { overflow: 'hidden', borderRadius: 6, paddingHorizontal: 6, paddingVertical: 2, backgroundColor: '#000000c0', color: '#fff', fontFamily: font.semibold, fontSize: 11 },
});
