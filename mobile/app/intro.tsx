import { Image, type ImageRef } from 'expo-image';
import {
  Album,
  AssetField,
  MediaType,
  Query,
  addListener,
  presentPermissionsPicker,
  requestPermissionsAsync,
  type AssetMetadata,
} from 'expo-media-library/next';
import { Stack, useRouter } from 'expo-router';
import { Check, Folder, Images, Video } from 'lucide-react-native';
import { useCallback, useEffect, useMemo, useRef, useState, type ComponentRef } from 'react';
import {
  ActivityIndicator,
  Animated,
  FlatList,
  Linking,
  Platform,
  Pressable,
  StyleSheet,
  Text,
  View,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { showActionSheet } from '../src/ActionSheet';
import { ImportProgress } from '../src/components/ProgressRow';
import { fail, leaveWork } from '../src/engine';
import { Glass } from '../src/Glass';
import { Import, Stopped, type Progress } from '../src/importMedia';
import { beginWith, leavePicking, skipPicking, useIntro } from '../src/intro';
import { Arrive, type Rect } from '../src/intro/motion';
import { useRoom } from '../src/layout';
import { say } from '../src/Messages';
import { EdgeButtons } from '../src/Screen';
import { FIXED_TEXT, LARGE_TEXT, color, font, gallery, time } from '../src/theme';
import { Button, GlassButton } from '../src/ui';
import { useBack } from '../src/useBack';

/** Android has no date of recording for a video that was not filmed on the phone, such as one Nuzky exported. */
const NEWEST = Platform.OS === 'android' ? AssetField.MODIFICATION_TIME : AssetField.CREATION_TIME;
const LIBRARY = Platform.OS === 'ios' ? 'Recents' : 'All videos';
const PAGE = 60;
const COLUMNS = 3;
const GAP = 2;
/** How many videos stand beside the chosen one, and before Record under it. */
const BESIDE = 3;
const UNDER = 2;
const DAY_MS = 86_400_000;
/** Getting a video that takes longer than this shows how far it is. */
const WAIT_MS = 400;
/** How long everything but the chosen video takes to fade before that travels to the preview. */
const CLEAR_MS = 120;

type Access = 'asking' | 'all' | 'limited' | 'denied';

/** "Today", "Yesterday" or "12 Dec". */
function day(ms: number | null) {
  if (!ms) return '';
  const start = new Date().setHours(0, 0, 0, 0);
  if (ms >= start) return 'Today';
  if (ms >= start - DAY_MS) return 'Yesterday';
  return new Date(ms).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
}

/** Where `view` stands on the screen. */
const placeOf = (view: ComponentRef<typeof View> | null) =>
  new Promise<Rect | null>((resolve) =>
    view ? view.measureInWindow((left, top, width, height) => resolve({ left, top, width, height })) : resolve(null),
  );

/** The first step of the intro: a video of the person talking, the newest one chosen already. */
export default function PickVideo() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const { width, height } = useRoom();
  const [access, setAccess] = useState<Access>('asking');
  const [items, setItems] = useState<AssetMetadata[] | null>(null);
  const [more, setMore] = useState(false);
  const [chosenId, setChosen] = useState<string | null>(null);
  const [album, setAlbum] = useState<{ album: Album; title: string } | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [opening, setOpening] = useState(false);
  const [slow, setSlow] = useState(false);
  /** The project is ready and the chosen video is on its way into it. */
  const [leaving, setLeaving] = useState(false);
  const [around] = useState(() => new Animated.Value(1));
  const big = useRef<ComponentRef<typeof View>>(null);
  const running = useRef<Import | null>(null);
  const sees = access === 'all' || access === 'limited';
  const busy = opening || progress !== null;

  const cell = (width - (COLUMNS - 1) * GAP) / COLUMNS;
  const foot = Math.max(insets.bottom, 16) + 12;
  const headTop = insets.top + 15;
  const rows = height - headTop - 82 - 16 - 52 - foot;
  /** Four rows fill the screen, as tall as it leaves them, but never flatter than a square. */
  const row = Math.max(cell, (rows - 3 * GAP) / 4);

  const chosen = items?.find((item) => item.id === chosenId) ?? items?.[0] ?? null;
  const others = useMemo(() => (items ?? []).filter((item) => item.id !== chosen?.id), [items, chosen?.id]);

  useEffect(() => {
    requestPermissionsAsync()
      .then((p) => setAccess(!p.granted ? 'denied' : p.accessPrivileges === 'limited' ? 'limited' : 'all'))
      .catch(() => setAccess('denied'));
    return () => running.current?.stop();
  }, []);

  const load = useCallback(
    async (offset: number) => {
      let query = new Query()
        .orderBy({ key: NEWEST, ascending: false })
        .limit(PAGE)
        .offset(offset)
        .eq(AssetField.MEDIA_TYPE, MediaType.VIDEO);
      if (album) query = query.album(album.album);
      const page = await query.exeForMetadata();
      setItems((all) => (offset === 0 ? page : [...(all ?? []), ...page]));
      setMore(page.length === PAGE);
    },
    [album],
  );

  useEffect(() => {
    if (!sees) return;
    const reload = () => load(0).catch(fail);
    reload();
    const changes = addListener(reload);
    return () => changes.remove();
  }, [sees, load]);

  useBack(() => {
    if (busy) running.current?.stop();
    else {
      leavePicking();
      router.dismissTo('/');
    }
    return true;
  });

  /** Copies the video in with the button as its progress, then opens its project. `picture` travels there from where it
   * stands. */
  const open = async (copy: (into: Import) => Promise<string[]>, picture?: Promise<ImageRef | null>) => {
    if (busy) return;
    setOpening(true);
    const into = new Import();
    const wait = setTimeout(() => setSlow(true), WAIT_MS);
    const stay = () => {
      clearTimeout(wait);
      setSlow(false);
      setProgress(null);
      setOpening(false);
    };
    try {
      await leaveWork();
      running.current = into;
      const [path] = await copy(into);
      if (!path) {
        into.discard();
        return stay();
      }
      await beginWith(path);
      into.done();
      clearTimeout(wait);
      const [held, rect] = await Promise.all([picture ?? null, placeOf(big.current)]);
      if (held && rect) await travel(held, rect);
      router.replace('/editor');
    } catch (e) {
      into.discard();
      if (!(e instanceof Stopped) && String(e) !== 'Error') fail(e);
      stay();
    } finally {
      running.current = null;
    }
  };

  /** Clears everything around the chosen video, so the editor can take it from there. */
  const travel = (picture: ImageRef, rect: Rect) =>
    new Promise<void>((resolve) => {
      useIntro.setState({ opening: { picture, rect } });
      setLeaving(true);
      Animated.timing(around, { toValue: 0, duration: CLEAR_MS, useNativeDriver: true }).start(() => resolve());
    });

  const fromPhotos = () => open((into) => into.pickPhotos(setProgress, true));
  const fromFiles = () => open((into) => into.pickFiles(setProgress, ['video/*'], false));
  const openChosen = () =>
    chosen
      ? open(
          (into) => into.run([{ uri: chosen.id, name: chosen.filename, modified: chosen.modificationTime }], setProgress),
          Image.loadAsync({ uri: chosen.id }, { maxWidth: 1080 }).catch(() => null),
        )
      : say('Pick a video first, or record one.');

  const chooseAlbum = async () => {
    try {
      const albums = sees ? await Album.getAll() : [];
      const titles = await Promise.all(albums.map((a) => a.getTitle()));
      const places = [LIBRARY, ...titles, 'Import from Files', ...(access === 'limited' ? ['Allow more videos'] : []), 'Cancel'];
      showActionSheet({ title: 'Videos from', options: places, cancelButtonIndex: places.length - 1, userInterfaceStyle: 'dark' }, (i) => {
        if (places[i] === 'Import from Files') fromFiles();
        else if (places[i] === 'Allow more videos')
          presentPermissionsPicker()
            .then(() => load(0))
            .catch(fail);
        else if (i === 0) setAlbum(null);
        else if (i <= titles.length) setAlbum({ album: albums[i - 1], title: titles[i - 1] });
      });
    } catch (e) {
      fail(e);
    }
  };

  const tile = (item: AssetMetadata) => (
    <Pressable
      key={item.id}
      accessibilityRole="radio"
      accessibilityLabel={`Video, ${day(item.creationTime ?? item.modificationTime)}, ${time((item.duration ?? 0) * 1000)}`}
      accessibilityState={{ selected: false }}
      disabled={busy}
      onPress={() => setChosen(item.id)}
      style={[styles.tile, { width: cell, height: row }]}>
      <Image source={{ uri: item.id }} style={StyleSheet.absoluteFill} contentFit="cover" recyclingKey={item.id} />
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.length}>
        {time((item.duration ?? 0) * 1000)}
      </Text>
    </Pressable>
  );
  const record = (
    <Pressable
      key="record"
      accessibilityRole="button"
      accessibilityLabel="Record a video of yourself"
      disabled={busy}
      onPress={() => router.push('/intro-record')}
      style={({ pressed }) => [styles.tile, styles.record, { width: cell, height: row }, pressed && styles.pressed]}>
      <Video size={28} color={color.fg} />
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.recordLabel}>
        Record
      </Text>
    </Pressable>
  );

  const rest = others.slice(BESIDE + UNDER);
  const mosaic = chosen && (
    <>
      <View style={styles.row}>
        <Arrive key={chosen.id} style={{ width: cell * 2 + GAP, height: row * 3 + GAP * 2 }}>
          <View
            ref={big}
            collapsable={false}
            accessible
            accessibilityRole="radio"
            accessibilityLabel={`Video, ${day(chosen.creationTime ?? chosen.modificationTime)}, ${time((chosen.duration ?? 0) * 1000)}`}
            accessibilityState={{ selected: true }}
            style={[styles.tile, StyleSheet.absoluteFill]}>
            <Image source={{ uri: chosen.id }} style={StyleSheet.absoluteFill} contentFit="cover" />
            <Animated.View pointerEvents="none" style={[StyleSheet.absoluteFill, { opacity: around }]}>
              <View style={styles.chosenFoot}>
                <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.chosenText}>
                  {day(chosen.creationTime ?? chosen.modificationTime)}
                </Text>
                <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.chosenText}>
                  {time((chosen.duration ?? 0) * 1000)}
                </Text>
              </View>
              <View pointerEvents="none" style={styles.chosenEdge} />
              <View style={styles.badge}>
                <Check size={16} color="#fff" strokeWidth={2.5} />
              </View>
            </Animated.View>
          </View>
        </Arrive>
        <Animated.View style={[styles.column, { opacity: around }]}>{others.slice(0, BESIDE).map(tile)}</Animated.View>
      </View>
      <Animated.View style={[styles.row, { opacity: around }]}>
        {others.slice(BESIDE, BESIDE + UNDER).map(tile)}
        {record}
      </Animated.View>
    </>
  );

  return (
    <View style={styles.screen}>
      <Stack.Screen options={{ animation: leaving ? 'none' : 'fade' }} />
      <Animated.View style={[styles.head, { paddingTop: headTop, opacity: around }]}>
        <Text accessibilityRole="header" maxFontSizeMultiplier={FIXED_TEXT} style={styles.title}>
          Start with a video{'\n'}of you talking
        </Text>
        <EdgeButtons>
          <GlassButton
            Icon={Images}
            iconSize={20}
            label={`Choose where from, now ${album?.title ?? LIBRARY}`}
            disabled={busy}
            onPress={chooseAlbum}
          />
        </EdgeButtons>
      </Animated.View>
      {access === 'denied' ? (
        <View style={styles.empty}>
          <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.emptyText}>
            Nuzky can&apos;t see your library. Pick one video, or record yourself.
          </Text>
          <Button kind="raised" Icon={Video} label="Record yourself" disabled={busy} onPress={() => router.push('/intro-record')} />
          <Button kind="raised" Icon={Images} label={`Pick from ${gallery}`} disabled={busy} onPress={fromPhotos} />
          <Button kind="raised" Icon={Folder} label="Import from Files" disabled={busy} onPress={fromFiles} />
          <Pressable accessibilityRole="button" onPress={() => Linking.openSettings()} style={styles.link}>
            <Text style={styles.linkLabel}>Allow access in Settings</Text>
          </Pressable>
        </View>
      ) : !items ? (
        <View style={styles.empty}>{sees && <ActivityIndicator color={color.muted} />}</View>
      ) : !chosen ? (
        <View style={styles.empty}>
          <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.emptyText}>
            {access === 'limited'
              ? 'None of the items you allowed is a video.'
              : album
                ? `${album.title} has no videos.`
                : 'There are no videos on this phone yet.'}{' '}
            Record a few seconds instead.
          </Text>
          <Button Icon={Video} label="Record yourself" disabled={busy} onPress={() => router.push('/intro-record')} />
          <Button kind="raised" Icon={Folder} label="Import from Files" disabled={busy} onPress={fromFiles} />
          {access === 'limited' && (
            <Pressable
              accessibilityRole="button"
              onPress={() =>
                presentPermissionsPicker()
                  .then(() => load(0))
                  .catch(fail)
              }
              style={styles.link}>
              <Text style={styles.linkLabel}>Allow more videos</Text>
            </Pressable>
          )}
        </View>
      ) : (
        <FlatList
          accessibilityRole="radiogroup"
          data={rest}
          numColumns={COLUMNS}
          keyExtractor={(item) => item.id}
          style={styles.grid}
          contentContainerStyle={styles.gridRows}
          columnWrapperStyle={styles.row}
          scrollEnabled={!busy}
          showsVerticalScrollIndicator={false}
          ListHeaderComponent={<View style={styles.gridRows}>{mosaic}</View>}
          onEndReached={() => more && load(items.length).catch(() => {})}
          renderItem={({ item }) => (leaving ? <View style={{ width: cell, height: row }} /> : tile(item))}
          extraData={leaving}
        />
      )}
      <Animated.View style={[styles.foot, { paddingBottom: foot, opacity: around }]}>
        {slow && progress ? (
          <View style={styles.progress}>
            <ImportProgress progress={progress} onCancel={() => running.current?.stop()} />
          </View>
        ) : (
          <>
            <Glass radius={26}>
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Skip intro"
                disabled={busy}
                onPress={() => skipPicking(router)}
                style={styles.skip}>
                <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.skipLabel}>
                  Skip intro
                </Text>
              </Pressable>
            </Glass>
            <Button label="Open it" disabled={!chosen} onPress={openChosen} style={styles.open} />
          </>
        )}
      </Animated.View>
    </View>
  );
}

const shade = { textShadowColor: '#000000b0', textShadowOffset: { width: 0, height: 1 }, textShadowRadius: 4 };

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  head: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', paddingHorizontal: 16, paddingBottom: 16 },
  title: { flexShrink: 1, color: color.fg, fontFamily: font.bold, fontSize: 28, lineHeight: 33, letterSpacing: -0.5 },
  grid: { flex: 1 },
  gridRows: { gap: GAP },
  row: { flexDirection: 'row', gap: GAP },
  column: { gap: GAP },
  tile: { backgroundColor: color.well, overflow: 'hidden' },
  pressed: { opacity: 0.8 },
  length: {
    position: 'absolute',
    left: 8,
    bottom: 7,
    color: '#fff',
    fontFamily: font.semibold,
    fontSize: 12,
    fontVariant: ['tabular-nums'],
    ...shade,
  },
  chosenEdge: { ...StyleSheet.absoluteFill, borderWidth: 3, borderColor: color.accent },
  chosenFoot: { position: 'absolute', left: 14, right: 14, bottom: 14, flexDirection: 'row', justifyContent: 'space-between' },
  chosenText: { color: '#fff', fontFamily: font.semibold, fontSize: 15, fontVariant: ['tabular-nums'], ...shade },
  badge: {
    position: 'absolute',
    top: 12,
    right: 12,
    width: 28,
    height: 28,
    borderRadius: 14,
    borderWidth: 1.5,
    borderColor: '#fff',
    backgroundColor: color.accentStrong,
    alignItems: 'center',
    justifyContent: 'center',
  },
  record: { backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center', gap: 8 },
  recordLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  empty: { flex: 1, justifyContent: 'center', gap: 12, paddingHorizontal: 20 },
  emptyText: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21, paddingBottom: 4 },
  link: { minHeight: 44, justifyContent: 'center', alignItems: 'center' },
  linkLabel: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
  foot: { flexDirection: 'row', gap: 10, paddingTop: 16, paddingHorizontal: 16, backgroundColor: color.bg },
  progress: { flex: 1 },
  skip: { height: 52, paddingHorizontal: 20, justifyContent: 'center' },
  skipLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  open: { flex: 1 },
});
