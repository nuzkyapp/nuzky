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
import { useRouter } from 'expo-router';
import { AudioLines, Folder, Images, Scan, X } from 'lucide-react-native';
import { useCallback, useEffect, useRef, useState, type ComponentRef } from 'react';
import { FlatList, Linking, Platform, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { showActionSheet } from '../src/ActionSheet';
import { ImportProgress } from '../src/components/ProgressRow';
import { probe } from '../src/editor/panels/Media';
import { call, closeProject, createProject, fileUri, leaveWork, message, result, sameProject, useEngine } from '../src/engine';
import { Import, Stopped, type Progress, type Source } from '../src/importMedia';
import { joinShownCollection } from '../src/library';
import { color, font, gallery, time } from '../src/theme';
import type { Project } from '../src/types';
import { Button, GlassButton, NavBar, Segmented } from '../src/ui';

const FILTERS = ['All', 'Videos', 'Photos', 'Favorites'] as const;
const FORMATS = [
  { value: '9:16', shape: { width: 9, height: 15 } },
  { value: '16:9', shape: { width: 15, height: 9 } },
  { value: '1:1', shape: { width: 12, height: 12 } },
  { value: 'original', label: 'Original' },
] as const;
/** Android has no date of recording for a video that was not filmed on the phone, such as one Nuzky exported. */
const NEWEST = Platform.OS === 'android' ? AssetField.MODIFICATION_TIME : AssetField.CREATION_TIME;
const PAGE = 90;
const COLUMNS = 4;
const PHOTO_US = 3_000_000;
const LIBRARY = Platform.OS === 'ios' ? 'Recents' : 'All photos';

/** Something the project will be made of, in the order it was picked: an item of the library, copied when the project is
 * made, or a file that is in Nuzky's folder already, at `path`. */
type Pick = {
  key: string;
  source: Source;
  path: string | null;
  picture: string | null;
  durationUs: number;
  sound?: boolean;
};

type Access = 'asking' | 'all' | 'limited' | 'denied';

const fromLibrary = (item: AssetMetadata): Pick => ({
  key: item.id,
  source: { uri: item.id, modified: item.modificationTime },
  path: null,
  picture: item.id,
  durationUs: item.mediaType === MediaType.VIDEO ? (item.duration ?? 0) * 1000 : PHOTO_US,
});

type Asset = Project['assets'][number];

async function picked(asset: Asset): Promise<Pick> {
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
  return { key: asset.path, source: { uri: asset.path }, path: asset.path, picture, durationUs, sound: asset.kind === 'audio' };
}

/** How long the project gets: its videos and photos one after another, with the sounds under them from the start. */
function lengthOf(picks: Pick[]) {
  const shown = picks.filter((pick) => !pick.sound);
  return shown.length > 0
    ? shown.reduce((sum, pick) => sum + pick.durationUs, 0)
    : picks.reduce((longest, pick) => Math.max(longest, pick.durationUs), 0);
}

/** The import that runs, those whose files wait in Nuzky's folder for the project, and whether the screen was closed. */
const NO_FILES = () => ({ running: null as Import | null, waiting: [] as Import[], closed: false });

export default function NewProject() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const { width } = useWindowDimensions();
  const [access, setAccess] = useState<Access>('asking');
  const [filter, setFilter] = useState<(typeof FILTERS)[number]>('All');
  const [items, setItems] = useState<AssetMetadata[]>([]);
  const [done, setDone] = useState(false);
  const [chosen, setChosen] = useState<Pick[]>([]);
  const [format, setFormat] = useState<string>('9:16');
  const [progress, setProgress] = useState<Progress | null>(null);
  const [creating, setCreating] = useState(false);
  /** A picker is open, or still getting what was picked in it. */
  const [picking, setPicking] = useState(false);
  const [album, setAlbum] = useState<{ album: Album; title: string } | null>(null);
  const files = useRef(NO_FILES()).current;
  const strip = useRef<ComponentRef<typeof ScrollView>>(null);
  const stripWidth = useRef(0);
  const tile = (width - (COLUMNS - 1) * 2) / COLUMNS;
  const narrow = width < 390;
  const busy = creating || picking || progress !== null;
  const sees = access === 'all' || access === 'limited';

  useEffect(() => {
    files.closed = false;
    requestPermissionsAsync()
      .then((p) => setAccess(!p.granted ? 'denied' : p.accessPrivileges === 'limited' ? 'limited' : 'all'))
      .catch(() => setAccess('denied'));
    return () => {
      files.closed = true;
      files.running?.stop();
      for (const waiting of files.waiting) waiting.discard();
    };
  }, [files]);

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
    const reload = () => load(0).catch((e) => useEngine.setState({ error: message(e) }));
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
      .catch((e) => useEngine.setState({ error: message(e) }));

  const toggle = (pick: Pick) =>
    setChosen((all) => (all.some((x) => x.key === pick.key) ? all.filter((x) => x.key !== pick.key) : [...all, pick]));

  /** Lets `copy` bring files in with the button as its progress; answers their paths, or `null` when it was stopped or failed. */
  const bringIn = async (copy: (running: Import) => Promise<string[]>) => {
    const running = new Import();
    files.running = running;
    try {
      const paths = await copy(running);
      if (files.closed) throw new Stopped();
      files.waiting.push(running);
      return paths;
    } catch (e) {
      running.discard();
      if (!(e instanceof Stopped)) useEngine.setState({ error: message(e) });
      return null;
    } finally {
      files.running = null;
      setProgress(null);
    }
  };

  const addFiles = async (from: 'pickPhotos' | 'pickFiles') => {
    if (busy) return;
    setPicking(true);
    try {
      const paths = await bringIn((running) => running[from](setProgress));
      if (!paths?.length) return;
      const picks = await Promise.all((await probe(paths)).map(picked));
      setChosen((all) => [...all, ...picks]);
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setPicking(false);
    }
  };

  const create = async () => {
    if (busy) return;
    setCreating(true);
    try {
      await leaveWork();
    } catch {
      return setCreating(false);
    }
    const copied = chosen.filter((pick) => !pick.path);
    const copies =
      copied.length > 0
        ? await bringIn((running) =>
            running.run(
              copied.map((pick) => pick.source),
              setProgress,
            ),
          )
        : [];
    if (!copies) return setCreating(false);
    try {
      const { path } = await createProject(
        chosen.map((pick) => pick.path ?? copies[copied.indexOf(pick)]),
        format,
      );
      if (files.closed) return await undoCreate(path);
      if (copies.length > 0) probe(copies).catch(() => {});
      for (const waiting of files.waiting.splice(0)) waiting.done();
      await joinShownCollection(path).catch((e) => useEngine.setState({ error: message(e) }));
      router.dismiss();
      router.push('/editor');
    } catch (e) {
      if (files.closed) return;
      useEngine.setState({ error: message(e) });
      setCreating(false);
    }
  };

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        left={<GlassButton Icon={X} label="Close" onPress={() => router.back()} />}
        title="New project"
        subtitle={sees ? (album?.title ?? LIBRARY) : undefined}
        right={sees ? <GlassButton Icon={Images} label="Choose an album" onPress={chooseAlbum} /> : undefined}
      />
      {access === 'denied' ? (
        <View style={styles.denied}>
          <Text style={styles.deniedText}>Nuzky can't see your library. Pick what this project needs:</Text>
          <Button kind="raised" Icon={Images} label={`Pick from ${gallery}`} disabled={busy} onPress={() => addFiles('pickPhotos')} />
          <Button kind="raised" Icon={Folder} label="Import from Files" disabled={busy} onPress={() => addFiles('pickFiles')} />
          <Pressable accessibilityRole="button" onPress={() => Linking.openSettings()} style={styles.link}>
            <Text style={styles.linkLabel}>Allow access in Settings</Text>
          </Pressable>
        </View>
      ) : (
        <>
          <View style={styles.filterWrap}>
            <Segmented
              label="Show"
              fill
              value={filter}
              options={FILTERS.map((name) => ({ value: name, label: name }))}
              onChange={setFilter}
              style={styles.filter}
              segmentStyle={styles.filterSegment}
              onStyle={styles.plate}
            />
          </View>
          {access === 'limited' && (
            <View style={styles.limited}>
              <Text style={styles.limitedText}>Nuzky sees only what you allowed.</Text>
              <Pressable accessibilityRole="button" onPress={allowMore} style={styles.link}>
                <Text style={styles.linkLabel}>Allow more</Text>
              </Pressable>
            </View>
          )}
          <FlatList<AssetMetadata | null>
            data={sees ? [null, ...items] : []}
            style={styles.flex}
            numColumns={COLUMNS}
            keyExtractor={(item) => item?.id ?? 'files'}
            columnWrapperStyle={styles.gridRow}
            contentContainerStyle={styles.grid}
            onEndReached={() => !done && load(items.length).catch(() => {})}
            renderItem={({ item }) => {
              if (!item)
                return (
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel="Import from Files"
                    disabled={busy}
                    onPress={() => addFiles('pickFiles')}
                    style={[styles.tile, styles.files, { width: tile, height: tile }]}>
                    <Folder size={22} color={color.fg} />
                    <Text style={styles.filesLabel}>Files</Text>
                  </Pressable>
                );
              const order = chosen.findIndex((x) => x.key === item.id);
              const on = order >= 0;
              return (
                <Pressable
                  accessibilityRole="checkbox"
                  accessibilityState={{ checked: on }}
                  accessibilityLabel={item.filename ?? 'Item'}
                  disabled={busy}
                  onPress={() => toggle(fromLibrary(item))}
                  style={[styles.tile, { width: tile, height: tile }]}>
                  <Image source={{ uri: item.id }} style={StyleSheet.absoluteFill} contentFit="cover" recyclingKey={item.id} />
                  {on && <View pointerEvents="none" style={styles.picked} />}
                  <View style={[styles.select, on && styles.selectOn]}>{on && <Text style={styles.order}>{order + 1}</Text>}</View>
                  {item.mediaType === MediaType.VIDEO && item.duration !== null && (
                    <Text style={[styles.duration, { top: tile - 20 }]}>{time(item.duration * 1e3)}</Text>
                  )}
                </Pressable>
              );
            }}
          />
        </>
      )}
      <View style={[styles.panel, { paddingBottom: Math.max(insets.bottom, 20) }]}>
        {chosen.length > 0 && (
          <View style={styles.strip}>
            <ScrollView
              ref={strip}
              horizontal
              showsHorizontalScrollIndicator={false}
              onContentSizeChange={(width) => {
                if (width > stripWidth.current) strip.current?.scrollToEnd({ animated: true });
                stripWidth.current = width;
              }}
              style={styles.flex}
              contentContainerStyle={styles.thumbs}>
              {chosen.map((pick, i) => (
                <Pressable
                  key={pick.key}
                  accessibilityRole="button"
                  accessibilityLabel={`Remove clip ${i + 1}`}
                  disabled={busy}
                  onPress={() => toggle(pick)}
                  style={styles.thumb}>
                  {pick.picture ? (
                    <Image source={{ uri: pick.picture }} style={StyleSheet.absoluteFill} contentFit="cover" recyclingKey={pick.key} />
                  ) : (
                    <View style={styles.sound}>
                      <AudioLines size={18} color={color.fg} />
                    </View>
                  )}
                  <Text style={styles.thumbOrder}>{i + 1}</Text>
                </Pressable>
              ))}
            </ScrollView>
            <View style={styles.total}>
              <Text style={styles.totalLength}>{time(lengthOf(chosen))}</Text>
              <Text style={styles.totalCount}>{chosen.length === 1 ? '1 clip' : `${chosen.length} clips`}</Text>
            </View>
          </View>
        )}
        <View style={styles.formatRow}>
          <Text style={styles.formatLabel}>Format</Text>
          <Segmented
            label="Format"
            value={format}
            disabled={busy}
            options={FORMATS.map((f) => ({
              value: f.value,
              label: 'label' in f ? f.label : f.value,
              icon: (on: boolean) =>
                'shape' in f ? (
                  <View style={[styles.shape, f.shape, { borderColor: on ? color.fg : color.subtle }]} />
                ) : (
                  <Scan size={15} strokeWidth={1.5} absoluteStrokeWidth color={on ? color.fg : color.subtle} />
                ),
            }))}
            onChange={setFormat}
            style={styles.formats}
            segmentStyle={[styles.formatSegment, narrow && styles.formatNarrow]}
            onStyle={styles.plate}
          />
        </View>
        {progress ? (
          <ImportProgress progress={progress} onCancel={() => files.running?.stop()} />
        ) : (
          <Button label={creating ? 'Creating…' : picking ? 'Getting them…' : 'Create project'} disabled={busy} onPress={create} />
        )}
      </View>
    </View>
  );
}

/** Takes back a project that was made after New project was closed: nobody saw it, so it does not go to the Trash. */
async function undoCreate(path: string) {
  if (sameProject(useEngine.getState().snapshot?.path, path)) await closeProject();
  const { ids } = await result<{ ids: string[] }>('trashProjects', { paths: [path] });
  await result('deleteTrashed', { ids });
}

const tabular = { fontVariant: ['tabular-nums' as const] };

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  flex: { flex: 1 },
  denied: { flex: 1, justifyContent: 'center', gap: 12, paddingHorizontal: 20 },
  deniedText: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21, paddingBottom: 4 },
  link: { minHeight: 44, justifyContent: 'center', alignItems: 'center' },
  linkLabel: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
  limited: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12, paddingHorizontal: 16 },
  limitedText: { flexShrink: 1, color: color.muted, fontFamily: font.regular, fontSize: 13 },
  files: { alignItems: 'center', justifyContent: 'center', gap: 6 },
  filesLabel: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  sound: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center' },
  filterWrap: { paddingTop: 4, paddingHorizontal: 16, paddingBottom: 12 },
  filter: { height: 36, borderRadius: 18, backgroundColor: color.panel, gap: 0 },
  filterSegment: { borderRadius: 15 },
  plate: { borderColor: 'transparent' },
  grid: { gap: 2 },
  gridRow: { gap: 2 },
  tile: { backgroundColor: color.raised, overflow: 'hidden' },
  picked: { ...StyleSheet.absoluteFill, backgroundColor: '#00000040', borderWidth: 3, borderColor: color.accent },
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
  panel: {
    backgroundColor: color.panel,
    borderTopLeftRadius: 28,
    borderTopRightRadius: 28,
    borderTopWidth: 1,
    borderColor: color.hairline,
    paddingTop: 16,
    paddingHorizontal: 20,
    gap: 16,
  },
  strip: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  thumbs: { gap: 8 },
  thumb: {
    width: 40,
    height: 52,
    borderRadius: 8,
    overflow: 'hidden',
    backgroundColor: color.raised,
    justifyContent: 'flex-end',
    padding: 4,
  },
  thumbOrder: {
    color: '#fff',
    fontFamily: font.bold,
    fontSize: 11,
    textShadowColor: '#000000b0',
    textShadowOffset: { width: 0, height: 1 },
    textShadowRadius: 4,
  },
  total: { alignItems: 'flex-end', gap: 1 },
  totalLength: { color: color.fg, fontFamily: font.bold, fontSize: 20, letterSpacing: -0.3, ...tabular },
  totalCount: { color: color.muted, fontFamily: font.medium, fontSize: 12, ...tabular },
  formatRow: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 8 },
  formatLabel: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  formats: { borderRadius: 16 },
  formatSegment: { borderRadius: 13 },
  formatNarrow: { paddingHorizontal: 8 },
  shape: { borderWidth: 1.5, borderRadius: 2 },
});
