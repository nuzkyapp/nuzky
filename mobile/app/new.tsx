import { Image } from 'expo-image';
import { Directory, File, Paths } from 'expo-file-system';
import { Album, Asset, AssetField, MediaType, Query, requestPermissionsAsync, type AssetMetadata } from 'expo-media-library/next';
import { useRouter } from 'expo-router';
import { ImageOff, Proportions, RectangleHorizontal, RectangleVertical, Square, X } from 'lucide-react-native';
import { useCallback, useEffect, useState } from 'react';
import { ActivityIndicator, FlatList, Linking, Pressable, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { showActionSheet } from '../src/ActionSheet';
import { Notice } from '../src/components/Notice';
import { createProject, localPath, message, useEngine } from '../src/engine';
import { Glass } from '../src/Glass';
import { color, font, gallery, liquidGlass, time } from '../src/theme';
import { Button } from '../src/ui';

const FILTERS = ['All', 'Videos', 'Photos'] as const;
const FORMATS = [
  { value: '9:16', label: '9:16', Icon: RectangleVertical },
  { value: '16:9', label: '16:9', Icon: RectangleHorizontal },
  { value: '1:1', label: '1:1', Icon: Square },
  { value: 'original', label: 'Original', Icon: Proportions },
] as const;
const PAGE = 90;

/** Copies the chosen Photos items into Nuzky's own folder, so the project keeps working after Photos changes. */
async function copyIn(id: string) {
  const asset = new Asset(id);
  const source = new File(await asset.getUri());
  const folder = new Directory(Paths.document, 'nuzky', 'media', id.replace(/[^A-Za-z0-9]/g, ''));
  if (!folder.exists) folder.create({ intermediates: true });
  const target = new File(folder, source.name);
  if (!target.exists) await source.copy(target);
  return localPath(target.uri);
}

export default function NewProject() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const { width } = useWindowDimensions();
  const [access, setAccess] = useState<'asking' | 'granted' | 'denied'>('asking');
  const [filter, setFilter] = useState<(typeof FILTERS)[number]>('All');
  const [items, setItems] = useState<AssetMetadata[]>([]);
  const [done, setDone] = useState(false);
  const [chosen, setChosen] = useState<string[]>([]);
  const [format, setFormat] = useState<string>('9:16');
  const [creating, setCreating] = useState(false);
  const [album, setAlbum] = useState<Album | null>(null);
  const [panelHeight, setPanelHeight] = useState(0);
  const tile = (width - 4) / 3;

  useEffect(() => {
    requestPermissionsAsync()
      .then((p) => setAccess(p.granted ? 'granted' : 'denied'))
      .catch(() => setAccess('denied'));
  }, []);

  const load = useCallback(
    async (offset: number) => {
      let query = new Query().orderBy({ key: AssetField.CREATION_TIME, ascending: false }).limit(PAGE).offset(offset);
      if (album) query = query.album(album);
      if (filter === 'Videos') query = query.eq(AssetField.MEDIA_TYPE, MediaType.VIDEO);
      else if (filter === 'Photos') query = query.eq(AssetField.MEDIA_TYPE, MediaType.IMAGE);
      else query = query.within(AssetField.MEDIA_TYPE, [MediaType.VIDEO, MediaType.IMAGE]);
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
    showActionSheet(
      { options: ['All photos', ...titles, 'Cancel'], cancelButtonIndex: titles.length + 1, userInterfaceStyle: 'dark' },
      (i) => {
        if (i === 0) setAlbum(null);
        else if (i <= titles.length) setAlbum(albums[i - 1]);
      },
    );
  };

  const toggle = (id: string) => setChosen((all) => (all.includes(id) ? all.filter((x) => x !== id) : [...all, id]));

  const create = async () => {
    setCreating(true);
    try {
      const paths = [];
      for (const id of chosen) paths.push(await copyIn(id));
      await createProject(paths, format);
      router.dismiss();
      router.push('/editor');
    } catch (e) {
      useEngine.setState({ error: message(e) });
      setCreating(false);
    }
  };

  return (
    <View style={[styles.screen, { paddingTop: insets.top + 8 }]}>
      <View style={styles.header}>
        <Pressable accessibilityRole="button" accessibilityLabel="Close" onPress={() => router.back()} style={styles.close}>
          <X size={18} color={color.fg} />
        </Pressable>
        <Text pointerEvents="none" style={styles.title}>
          New project
        </Text>
        <Pressable accessibilityRole="button" accessibilityLabel="Choose an album" onPress={chooseAlbum} style={styles.album}>
          <Text style={styles.albumLabel}>Albums</Text>
        </Pressable>
      </View>
      <View style={styles.chips}>
        {FILTERS.map((name) => (
          <Pressable
            key={name}
            accessibilityRole="button"
            accessibilityState={{ selected: name === filter }}
            onPress={() => setFilter(name)}
            style={[styles.chip, name === filter && styles.chipOn]}>
            <Text style={[styles.chipLabel, name === filter && styles.chipLabelOn]}>{name}</Text>
          </Pressable>
        ))}
      </View>
      <FlatList
        data={items}
        numColumns={3}
        keyExtractor={(item) => item.id}
        columnWrapperStyle={styles.gridRow}
        contentContainerStyle={[styles.grid, { paddingBottom: (liquidGlass ? panelHeight : 0) + 8 }]}
        onEndReached={() => !done && load(items.length).catch(() => {})}
        renderItem={({ item }) => {
          const order = chosen.indexOf(item.id);
          return (
            <Pressable
              accessibilityRole="checkbox"
              accessibilityState={{ checked: order >= 0 }}
              accessibilityLabel={item.filename ?? 'Item'}
              onPress={() => toggle(item.id)}
              style={[styles.tile, { width: tile }, order >= 0 && styles.tileOn]}>
              <Image source={{ uri: item.id }} style={StyleSheet.absoluteFill} contentFit="cover" recyclingKey={item.id} />
              <View style={[styles.select, order >= 0 && styles.selectOn]}>
                {order >= 0 && <Text style={styles.order}>{order + 1}</Text>}
              </View>
              {item.mediaType === MediaType.VIDEO && item.duration !== null && (
                <View style={styles.duration}>
                  <Text style={styles.durationLabel}>{time(item.duration * 1e3)}</Text>
                </View>
              )}
            </Pressable>
          );
        }}
      />
      <View style={liquidGlass ? styles.floating : null} onLayout={(e) => setPanelHeight(e.nativeEvent.layout.height)}>
        <Glass radius={28} fill solid={color.panel} style={liquidGlass ? undefined : styles.solidPanel}>
          <View style={[styles.panel, { paddingBottom: liquidGlass ? 16 : insets.bottom }]}>
            <Text style={styles.panelLabel}>Format</Text>
            <View style={styles.formats}>
              {FORMATS.map(({ value, label, Icon }) => (
                <Pressable
                  key={value}
                  accessibilityRole="radio"
                  accessibilityState={{ selected: value === format }}
                  onPress={() => setFormat(value)}
                  style={[styles.format, value === format && styles.formatOn]}>
                  <Icon size={16} color={value === format ? color.fg : color.muted} />
                  <Text style={[styles.formatLabel, value === format && styles.formatLabelOn]}>{label}</Text>
                </Pressable>
              ))}
            </View>
            <Button
              label={
                creating
                  ? 'Creating…'
                  : chosen.length
                    ? `Create with ${chosen.length} ${chosen.length === 1 ? 'clip' : 'clips'}`
                    : 'Create empty project'
              }
              disabled={creating}
              onPress={create}
            />
          </View>
        </Glass>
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

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  header: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', paddingHorizontal: 16, paddingBottom: 12 },
  album: { minWidth: 36, height: 44, alignItems: 'flex-end', justifyContent: 'center' },
  albumLabel: { color: color.accent, fontFamily: font.regular, fontSize: 17 },
  close: { width: 36, height: 36, borderRadius: 18, backgroundColor: color.panel, alignItems: 'center', justifyContent: 'center' },
  title: {
    position: 'absolute',
    top: 0,
    left: 0,
    right: 0,
    lineHeight: 44,
    textAlign: 'center',
    color: color.fg,
    fontFamily: font.semibold,
    fontSize: 17,
  },
  chips: { flexDirection: 'row', gap: 8, paddingHorizontal: 16, paddingBottom: 10 },
  chip: { height: 30, borderRadius: 15, paddingHorizontal: 14, justifyContent: 'center', backgroundColor: color.panel },
  chipOn: { backgroundColor: color.fg },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  chipLabelOn: { color: '#000' },
  grid: { gap: 2, paddingBottom: 8 },
  gridRow: { gap: 2 },
  tile: { height: 128, backgroundColor: color.raised, overflow: 'hidden' },
  tileOn: { borderWidth: 2, borderColor: color.accent },
  select: {
    position: 'absolute',
    top: 6,
    right: 6,
    width: 24,
    height: 24,
    borderRadius: 12,
    borderWidth: 1.5,
    borderColor: '#ffffffd9',
    backgroundColor: '#00000040',
    alignItems: 'center',
    justifyContent: 'center',
  },
  selectOn: { backgroundColor: color.accentStrong, borderColor: '#fff' },
  order: { color: '#fff', fontFamily: font.bold, fontSize: 12 },
  duration: {
    position: 'absolute',
    left: 6,
    bottom: 6,
    height: 18,
    borderRadius: 9,
    paddingHorizontal: 6,
    justifyContent: 'center',
    backgroundColor: '#1c1c20b8',
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: '#ffffff1f',
  },
  durationLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 11 },
  floating: { position: 'absolute', left: 8, right: 8, bottom: 24 },
  solidPanel: { borderBottomLeftRadius: 0, borderBottomRightRadius: 0 },
  panel: { paddingHorizontal: 16, paddingTop: 16, gap: 12 },
  panelLabel: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  formats: { flexDirection: 'row', backgroundColor: color.well, borderRadius: 10, padding: 3, gap: 2 },
  format: { flex: 1, height: 34, borderRadius: 8, flexDirection: 'row', gap: 6, alignItems: 'center', justifyContent: 'center' },
  formatOn: { backgroundColor: color.raised },
  formatLabel: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  formatLabelOn: { color: color.fg, fontFamily: font.semibold },
});
