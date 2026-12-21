import { Image } from 'expo-image';
import { Directory, File, Paths } from 'expo-file-system';
import { Album, Asset, AssetField, MediaType, Query, requestPermissionsAsync, type AssetMetadata } from 'expo-media-library/next';
import { useRouter } from 'expo-router';
import { ImageOff, Images, Scan, X } from 'lucide-react-native';
import { useCallback, useEffect, useState } from 'react';
import {
  ActivityIndicator,
  FlatList,
  Linking,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  useWindowDimensions,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { showActionSheet } from '../src/ActionSheet';
import { Notice } from '../src/components/Notice';
import { probe } from '../src/editor/panels/Media';
import { createProject, localPath, message, useEngine } from '../src/engine';
import { color, font, gallery, time } from '../src/theme';
import { Button, GlassButton, NavBar, Segmented } from '../src/ui';

const FILTERS = ['All', 'Videos', 'Photos', 'Favorites'] as const;
const FORMATS = [
  { value: '9:16', shape: { width: 9, height: 15 } },
  { value: '16:9', shape: { width: 15, height: 9 } },
  { value: '1:1', shape: { width: 12, height: 12 } },
  { value: 'original', label: 'Original' },
] as const;
const PAGE = 90;
const COLUMNS = 4;
const PHOTO_US = 3_000_000;
const LIBRARY = Platform.OS === 'ios' ? 'Recents' : 'All photos';

async function copyIn(id: string) {
  const asset = new Asset(id);
  const source = new File(await asset.getUri());
  const folder = new Directory(Paths.document, 'nuzky', 'media', id.replace(/[^A-Za-z0-9]/g, ''));
  if (!folder.exists) folder.create({ intermediates: true });
  const target = new File(folder, source.name);
  if (!target.exists) await source.copy(target);
  return localPath(target.uri);
}

const length = (item: AssetMetadata) => (item.mediaType === MediaType.VIDEO ? (item.duration ?? 0) * 1000 : PHOTO_US);

export default function NewProject() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const { width } = useWindowDimensions();
  const [access, setAccess] = useState<'asking' | 'granted' | 'denied'>('asking');
  const [filter, setFilter] = useState<(typeof FILTERS)[number]>('All');
  const [items, setItems] = useState<AssetMetadata[]>([]);
  const [done, setDone] = useState(false);
  const [chosen, setChosen] = useState<AssetMetadata[]>([]);
  const [format, setFormat] = useState<string>('9:16');
  const [creating, setCreating] = useState(false);
  const [album, setAlbum] = useState<{ album: Album; title: string } | null>(null);
  const tile = (width - (COLUMNS - 1) * 2) / COLUMNS;
  const narrow = width < 390;

  useEffect(() => {
    requestPermissionsAsync()
      .then((p) => setAccess(p.granted ? 'granted' : 'denied'))
      .catch(() => setAccess('denied'));
  }, []);

  const load = useCallback(
    async (offset: number) => {
      let query = new Query().orderBy({ key: AssetField.CREATION_TIME, ascending: false }).limit(PAGE).offset(offset);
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
    if (access === 'granted') load(0).catch((e) => useEngine.setState({ error: message(e) }));
  }, [access, load]);

  const chooseAlbum = async () => {
    const albums = await Album.getAll();
    const titles = await Promise.all(albums.map((a) => a.getTitle()));
    showActionSheet({ options: [LIBRARY, ...titles, 'Cancel'], cancelButtonIndex: titles.length + 1, userInterfaceStyle: 'dark' }, (i) => {
      if (i === 0) setAlbum(null);
      else if (i <= titles.length) setAlbum({ album: albums[i - 1], title: titles[i - 1] });
    });
  };

  const toggle = (item: AssetMetadata) =>
    setChosen((all) => (all.some((x) => x.id === item.id) ? all.filter((x) => x.id !== item.id) : [...all, item]));

  const create = async () => {
    setCreating(true);
    try {
      const paths = [];
      for (const item of chosen) paths.push(await copyIn(item.id));
      await createProject(paths, format);
      probe(paths).catch(() => {});
      router.dismiss();
      router.push('/editor');
    } catch (e) {
      useEngine.setState({ error: message(e) });
      setCreating(false);
    }
  };

  const total = chosen.reduce((sum, item) => sum + length(item), 0);

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        left={<GlassButton Icon={X} label="Close" onPress={() => router.back()} />}
        title="New project"
        subtitle={album?.title ?? LIBRARY}
        right={<GlassButton Icon={Images} label="Choose an album" onPress={chooseAlbum} />}
      />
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
      <FlatList
        data={items}
        numColumns={COLUMNS}
        keyExtractor={(item) => item.id}
        columnWrapperStyle={styles.gridRow}
        contentContainerStyle={styles.grid}
        onEndReached={() => !done && load(items.length).catch(() => {})}
        renderItem={({ item }) => {
          const order = chosen.findIndex((x) => x.id === item.id);
          const on = order >= 0;
          return (
            <Pressable
              accessibilityRole="checkbox"
              accessibilityState={{ checked: on }}
              accessibilityLabel={item.filename ?? 'Item'}
              onPress={() => toggle(item)}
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
      <View style={[styles.panel, { paddingBottom: Math.max(insets.bottom, 20) }]}>
        {chosen.length > 0 && (
          <View style={styles.strip}>
            <ScrollView horizontal showsHorizontalScrollIndicator={false} style={styles.flex} contentContainerStyle={styles.thumbs}>
              {chosen.map((item, i) => (
                <View key={item.id} style={styles.thumb}>
                  <Image source={{ uri: item.id }} style={StyleSheet.absoluteFill} contentFit="cover" recyclingKey={item.id} />
                  <Text style={styles.thumbOrder}>{i + 1}</Text>
                </View>
              ))}
            </ScrollView>
            <View style={styles.total}>
              <Text style={styles.totalLength}>{time(total)}</Text>
              <Text style={styles.totalCount}>{chosen.length === 1 ? '1 clip' : `${chosen.length} clips`}</Text>
            </View>
          </View>
        )}
        <View style={styles.formatRow}>
          <Text style={styles.formatLabel}>Format</Text>
          <Segmented
            label="Format"
            value={format}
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
        <Button label={creating ? 'Creating…' : 'Create project'} disabled={creating} onPress={create} />
      </View>
      {creating && <ActivityIndicator style={StyleSheet.absoluteFill} color={color.fg} />}
      {access === 'denied' && (
        <Notice
          Icon={ImageOff}
          title="Nuzky can't see your photos"
          text={`Allow access to ${gallery} in Settings to add videos from your library.`}
          action="Open Settings"
          onAction={() => Linking.openSettings()}
        />
      )}
    </View>
  );
}

const tabular = { fontVariant: ['tabular-nums' as const] };

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  flex: { flex: 1 },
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
