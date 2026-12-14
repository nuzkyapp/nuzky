import { useEvent } from 'expo';
import { Directory, File, Paths } from 'expo-file-system';
import { Asset, requestPermissionsAsync } from 'expo-media-library/next';
import * as SMS from 'expo-sms';
import { useVideoPlayer, VideoView } from 'expo-video';
import { Camera, CircleCheck, House, MessageCircle, Music2, Pencil, Share as ShareIcon, SquarePlay } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import {
  ActivityIndicator,
  AppState,
  Image,
  Linking,
  Platform,
  Pressable,
  Share,
  StyleSheet,
  Text,
  View,
  useWindowDimensions,
} from 'react-native';

import { share } from '../../modules/nuzky-engine';
import { localPath, message, runJob } from '../engine';
import { useSettings } from '../settings';
import { color, font, gallery, time } from '../theme';
import type { ThumbnailFormat } from '../../../src/lib/types';

/** Where a finished file goes from the Post it row. */
export type Target = 'tiktok' | 'instagram' | 'shorts' | 'messages' | 'more';

/** A finished file: where it is, its Photos item when it was saved there, and the line under "Saved to Photos". */
type Made = { path: string; photo?: string; meta: string; aspect: number };

export type Exported = Made & { post?: Target };

type Tab = 'video' | 'cover' | 'recap';
type Making = { state: 'making'; progress: number } | { state: 'failed'; error: string } | ({ state: 'done' } & Made);

type Props = {
  result: Exported;
  /** The cover the Cover tab exports, or null without one the phone can draw. */
  cover: ThumbnailFormat | null;
  recap: boolean;
  top: number;
  bottom: number;
  onKeepEditing: (files: string[]) => void;
  onDone: (files: string[]) => void;
};

const exportsDir = () => new Directory(Paths.cache, 'exports');

/** Saves a finished file to Photos when the settings say so, and answers its Photos item. */
export async function saveToPhotos(path: string): Promise<string | undefined> {
  if (!useSettings.getState().saveToAlbum) return undefined;
  return addToPhotos(path);
}

async function addToPhotos(path: string): Promise<string> {
  const permission = await requestPermissionsAsync(true);
  if (!permission.granted) throw new Error('PHOTOS');
  return (await Asset.create(encodeURI(`file://${path}`))).id;
}

const photosError = (e: unknown) => (message(e) === 'PHOTOS' ? `Allow access to ${gallery} in Settings to save it there.` : message(e));

const size = (bytes: number) =>
  bytes >= 1_048_576 ? `${Math.round(bytes / 1_048_576)} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`;

/** The apps each target hands the file to on Android, in order, before the share sheet. */
const ANDROID_APPS: Partial<Record<Target, string[]>> = {
  tiktok: ['com.zhiliaoapp.musically', 'com.ss.android.ugc.trill'],
  instagram: ['com.instagram.android'],
  shorts: ['com.google.android.youtube'],
};

/** Opens the app the file goes to where iOS has a supported way: Instagram's library link for a file in Photos and
 * Messages' composer. TikTok and YouTube have none without their SDKs, so they and More get the share sheet. Android
 * hands the file to the target's app when it is installed. */
async function post(target: Target, made: Made) {
  const video = made.path.endsWith('.mp4');
  const url = Platform.OS === 'android' ? new File(`file://${made.path}`).contentUri : `file://${made.path}`;
  if (Platform.OS === 'android' && target !== 'messages') return share(url, video ? 'video/mp4' : 'image/jpeg', ANDROID_APPS[target]);
  if (target === 'instagram' && made.photo && (await Linking.canOpenURL('instagram://app'))) {
    return Linking.openURL(`instagram://library?LocalIdentifier=${encodeURIComponent(made.photo)}`);
  }
  if (target === 'messages' && (await SMS.isAvailableAsync())) {
    const filename = made.path.split('/').pop() ?? (video ? 'video.mp4' : 'cover.jpg');
    return SMS.sendSMSAsync([], '', { attachments: { uri: url, mimeType: video ? 'video/mp4' : 'image/jpeg', filename } });
  }
  return Share.share({ url });
}

export function ExportDone({ result, cover, recap, top, bottom, onKeepEditing, onDone }: Props) {
  const window = useWindowDimensions();
  const sideways = window.width > window.height;
  const [tab, setTab] = useState<Tab>('video');
  const [made, setMade] = useState<Partial<Record<Tab, Making>>>({ video: { state: 'done', ...result } });
  const [adding, setAdding] = useState<{ tab: Tab; error?: string } | null>(null);
  const files = useRef<string[]>([]);
  const current = made[tab];
  const tabs: Tab[] = ['video', ...(cover ? (['cover'] as const) : []), ...(recap ? (['recap'] as const) : [])];

  useEffect(() => {
    if (!result.post) return;
    const target = result.post;
    if (AppState.currentState === 'active') {
      post(target, result).catch(() => {});
      return;
    }
    const back = AppState.addEventListener('change', (state) => {
      if (state !== 'active') return;
      back.remove();
      post(target, result).catch(() => {});
    });
    return () => back.remove();
  }, [result]);

  const make = async (next: Tab) => {
    setTab(next);
    if (next === 'video' || made[next]) return;
    setMade((m) => ({ ...m, [next]: { state: 'making', progress: 0 } }));
    try {
      const dir = exportsDir();
      if (!dir.exists) dir.create({ intermediates: true });
      const base = `${localPath(dir.uri)}/${result.path
        .split('/')
        .pop()!
        .replace(/\.mp4$/, '')}`;
      const job =
        next === 'cover'
          ? await runJob('exportCover', { format: cover, path: `${base} cover.jpg` })
          : await runJob('exportRecap', { path: `${base} recap.mp4` });
      if (job.error) throw new Error(job.error);
      files.current.push(job.result.path);
      const meta =
        next === 'cover'
          ? `${job.result.width} × ${job.result.height} · ${size(job.result.bytes)}`
          : `Your recording shrinking to the final cut · ${time(job.result.durationUs)} · ${size(job.result.bytes)}`;
      const aspect = next === 'cover' ? job.result.width / job.result.height : 9 / 16;
      setMade((m) => ({ ...m, [next]: { state: 'done', path: job.result.path, meta, aspect } }));
    } catch (e) {
      setMade((m) => ({ ...m, [next]: { state: 'failed', error: photosError(e) } }));
    }
  };

  const addPhoto = async (path: string) => {
    if (adding && !adding.error) return;
    setAdding({ tab });
    try {
      const photo = await addToPhotos(path);
      setMade((m) => ({ ...m, [tab]: { ...m[tab], photo } }));
      setAdding(null);
    } catch (e) {
      setAdding({ tab, error: photosError(e) });
    }
  };

  const tile = (target: Target, icon: React.ReactNode, fill: string, label: string) => (
    <Pressable
      key={label}
      accessibilityRole="button"
      accessibilityLabel={`Post to ${label}`}
      disabled={current?.state !== 'done'}
      onPress={() => current?.state === 'done' && post(target, current).catch(() => {})}
      style={[styles.target, current?.state !== 'done' && styles.dim]}>
      <View style={[styles.tile, { backgroundColor: fill }]}>{icon}</View>
      <Text style={styles.targetLabel}>{label}</Text>
    </Pressable>
  );

  const stage = (
    <View style={styles.stage}>
      {current?.state === 'done' && tab === 'cover' && (
        <Image resizeMode="contain" source={{ uri: `file://${current.path}` }} style={[styles.video, fit(current.aspect)]} />
      )}
      {current?.state === 'done' && tab !== 'cover' && <Player key={current.path} path={current.path} aspect={current.aspect} />}
      {current?.state === 'making' && <ActivityIndicator color={color.fg} />}
      {current?.state === 'failed' && <Text style={styles.failed}>{current.error}</Text>}
    </View>
  );
  const failedAdding = adding?.tab === tab ? adding.error : undefined;
  const saved = current?.state === 'done' && (
    <View style={styles.saved}>
      {current.photo ? (
        <View style={styles.savedLine}>
          <CircleCheck size={18} color={color.ok} />
          <Text style={styles.savedTitle}>Saved to {gallery}</Text>
        </View>
      ) : (
        <Pressable
          accessibilityRole="button"
          disabled={adding?.tab === tab && !failedAdding}
          onPress={() => addPhoto(current.path)}
          style={styles.add}>
          {adding?.tab === tab && !failedAdding ? (
            <ActivityIndicator color={color.fg} />
          ) : (
            <Text style={styles.addLabel}>Save to {gallery}</Text>
          )}
        </Pressable>
      )}
      <Text style={[styles.savedMeta, !!failedAdding && styles.addError]}>{failedAdding ?? current.meta}</Text>
    </View>
  );
  const panel = (
    <View style={[styles.panel, sideways ? styles.sidePanel : { paddingBottom: bottom + 14 }]}>
      <Text style={styles.panelTitle}>Post it</Text>
      <View style={styles.targets}>
        {tile('tiktok', <Music2 size={24} color="#fff" />, '#000', 'TikTok')}
        {tile('instagram', <Camera size={24} color="#fff" />, '#c13584', 'Instagram')}
        {tile('shorts', <SquarePlay size={24} color="#fff" />, '#ff0033', 'Shorts')}
        {tile('messages', <MessageCircle size={24} color="#fff" fill="#fff" />, color.ok, 'Messages')}
        {tile('more', <ShareIcon size={24} color="#fff" />, color.raised, 'More')}
      </View>
      <View style={styles.buttons}>
        <Pressable onPress={() => onKeepEditing(files.current)} style={[styles.button, { backgroundColor: color.raised }]}>
          <Pencil size={16} color={color.fg} />
          <Text style={styles.buttonLabel}>Keep editing</Text>
        </Pressable>
        <Pressable onPress={() => onDone(files.current)} style={[styles.button, { backgroundColor: color.accentStrong }]}>
          <House size={16} color="#fff" />
          <Text style={styles.buttonLabel}>Done</Text>
        </Pressable>
      </View>
    </View>
  );

  return (
    <View style={[StyleSheet.absoluteFill, styles.screen, { paddingTop: top }, sideways && styles.row]}>
      <View style={styles.main}>
        <View style={styles.topBar}>
          {tabs.length > 1 ? (
            <View style={styles.tabs}>
              {tabs.map((t) => (
                <Pressable
                  key={t}
                  accessibilityRole="tab"
                  accessibilityState={{ selected: t === tab }}
                  onPress={() => make(t)}
                  style={[styles.tab, t === tab && styles.tabOn]}>
                  <Text style={[styles.tabLabel, t === tab && styles.tabLabelOn]}>{t[0].toUpperCase() + t.slice(1)}</Text>
                </Pressable>
              ))}
            </View>
          ) : (
            <View style={styles.flex} />
          )}
        </View>
        {stage}
        {saved || <View style={styles.savedSpace} />}
      </View>
      {panel}
    </View>
  );
}

const fit = (aspect: number) => [aspect >= 1 ? { width: '100%' as const } : { height: '100%' as const }, { aspectRatio: aspect }];

/** The finished video, playing on a loop with how far it got along its bottom; a tap pauses it. */
function Player({ path, aspect }: { path: string; aspect: number }) {
  const player = useVideoPlayer(`file://${path}`, (p) => {
    p.loop = true;
    p.timeUpdateEventInterval = 0.1;
    p.play();
  });
  const { currentTime } = useEvent(player, 'timeUpdate', {
    currentTime: 0,
    currentLiveTimestamp: null,
    currentOffsetFromLive: null,
    bufferedPosition: 0,
  });
  const { isPlaying } = useEvent(player, 'playingChange', { isPlaying: true });
  const share = player.duration > 0 ? Math.min(1, currentTime / player.duration) : 0;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={isPlaying ? 'Pause' : 'Play'}
      onPress={() => (isPlaying ? player.pause() : player.play())}
      style={[styles.video, fit(aspect)]}>
      <VideoView player={player} nativeControls={false} contentFit="contain" style={StyleSheet.absoluteFill} />
      <View style={styles.progress}>
        <View style={[styles.progressFill, { width: `${share * 100}%` }]} />
      </View>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  screen: { backgroundColor: color.bg },
  row: { flexDirection: 'row' },
  main: { flex: 1 },
  flex: { flex: 1 },
  topBar: { minHeight: 44, flexDirection: 'row', alignItems: 'center', gap: 10, paddingHorizontal: 16, paddingBottom: 8 },
  tabs: { flex: 1, height: 36, flexDirection: 'row', gap: 2, padding: 2, borderRadius: 9, backgroundColor: color.well },
  tab: { flex: 1, borderRadius: 7, alignItems: 'center', justifyContent: 'center' },
  tabOn: { backgroundColor: color.raised },
  tabLabel: { color: color.muted, fontFamily: font.medium, fontSize: 12 },
  tabLabelOn: { color: color.fg, fontFamily: font.semibold },
  stage: { flex: 1, padding: 8, alignItems: 'center', justifyContent: 'center' },
  video: {
    maxWidth: '100%',
    maxHeight: '100%',
    borderRadius: 12,
    overflow: 'hidden',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'flex-end',
  },
  progress: { width: '89%', height: 3, borderRadius: 2, marginBottom: 14, backgroundColor: '#ffffff40', overflow: 'hidden' },
  progressFill: { height: 3, borderRadius: 2, backgroundColor: '#fff' },
  failed: { color: color.muted, fontFamily: font.regular, fontSize: 14, textAlign: 'center', paddingHorizontal: 24 },
  dim: { opacity: 0.4 },
  saved: { alignItems: 'center', gap: 4, paddingTop: 4, paddingBottom: 16 },
  savedSpace: { height: 61 },
  savedLine: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  savedTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  savedMeta: { color: color.muted, fontFamily: font.regular, fontSize: 12, textAlign: 'center', paddingHorizontal: 16 },
  add: {
    height: 36,
    minWidth: 150,
    paddingHorizontal: 18,
    borderRadius: 18,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  addLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  addError: { color: color.danger },
  panel: {
    backgroundColor: color.panel,
    borderTopLeftRadius: 20,
    borderTopRightRadius: 20,
    gap: 16,
    paddingTop: 16,
    paddingHorizontal: 16,
  },
  sidePanel: { width: 390, alignSelf: 'flex-end', borderTopRightRadius: 0, paddingBottom: 16 },
  panelTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  targets: { flexDirection: 'row', justifyContent: 'space-between' },
  target: { alignItems: 'center', gap: 6 },
  tile: {
    width: 54,
    height: 54,
    borderRadius: 16,
    borderWidth: 1,
    borderColor: '#ffffff1a',
    alignItems: 'center',
    justifyContent: 'center',
  },
  targetLabel: { color: color.muted, fontFamily: font.regular, fontSize: 11 },
  buttons: { flexDirection: 'row', gap: 8 },
  button: { flex: 1, height: 48, borderRadius: 14, flexDirection: 'row', gap: 6, alignItems: 'center', justifyContent: 'center' },
  buttonLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 15 },
});
