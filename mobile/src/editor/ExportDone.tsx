import { useEvent } from 'expo';
import { Directory, File } from 'expo-file-system';
import { Asset, getPermissionsAsync, requestPermissionsAsync } from 'expo-media-library/next';
import { router } from 'expo-router';
import { useVideoPlayer, VideoView } from 'expo-video';
import {
  AudioLines,
  Captions,
  ChevronLeft,
  CircleCheck,
  Copy,
  Folder,
  ListVideo,
  Pause,
  Play,
  Scissors,
  Share as ShareIcon,
} from 'lucide-react-native';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import {
  ActivityIndicator,
  Image,
  Linking,
  Platform,
  Pressable,
  ScrollView,
  Share,
  StyleSheet,
  Text,
  View,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { needsPerson, thumbnailOf } from '../../../src/lib/coverParts';
import { isCaptionTrack } from '../../../src/lib/project';
import { share } from '../../modules/nuzky-engine';
import { saveCaptions } from '../captionFiles';
import { BrandIcon } from '../components/BrandIcons';
import { copyCredits } from '../credits';
import { call, fileUri, message, runJob, sessionEpoch, useEngine } from '../engine';
import { fill, saveFile, saveToFolder } from '../files';
import { leftPageOf, rightPage, useRoom, useWhole } from '../layout';
import { say } from '../Messages';
import { getVision } from '../models';
import { Screen } from '../Screen';
import { onCellular, useSettings } from '../settings';
import { FIXED_TEXT, color, font, gallery, time } from '../theme';
import { useChapterList } from '../transcript';
import { Button, GlassButton, NavBar, Segmented } from '../ui';
import { useBack } from '../useBack';
import { fileSize, fit } from './export/size';
import { withoutText, type Without } from './looks';
import { Note } from './parts';
import { US, posterTime } from '../../../src/lib/time';
import type { ThumbnailFormat } from '../../../src/lib/types';

type Target = 'tiktok' | 'instagram' | 'shorts' | 'more';

type Made = {
  path: string;
  photo?: string;
  meta: string;
  aspect: number;
  durationUs?: number;
  /** The captions, chapters and credits written beside it. */
  beside?: string[];
};

export type Exported = Made & {
  /** The effects and LUTs the video went without, unknown for a file the AI made. */
  without?: Without;
  /** Why it is not in Photos, where it was to be saved. */
  photoError?: string;
  /** It is the whole video, so the project's captions and chapters fit it. */
  whole?: boolean;
};

type Tab = 'video' | 'cover';
type Making = { state: 'making'; progress: number } | { state: 'failed'; error: string } | ({ state: 'done' } & Made);

type Props = {
  result: Exported;
  title: string;
  /** The cover the Cover tab exports, or null without one the phone can draw. */
  cover: ThumbnailFormat | null;
  /** Where Back leads, when not to the export's settings. */
  back?: string;
  onBack: () => void;
  onKeepEditing: () => void;
};

const BRAND = { tiktok: '#000000', instagram: '#ff0069', youtube: '#ff0000' };
const DOT = '  ·  ';

export const exportFacts = (width: number, height: number, durationUs: number, fps: number, codec: string, bytes: number) =>
  [`${width} × ${height}`, time(durationUs), `${fps} fps`, codec, fileSize(bytes, 1)].join(DOT);

export async function addToPhotos(path: string): Promise<string> {
  const permission = await requestPermissionsAsync(true);
  if (!permission.granted) throw new Error('PHOTOS');
  return (await Asset.create(fileUri(path))).id;
}

export const photosError = (e: unknown) =>
  message(e) === 'PHOTOS' ? `Allow access to ${gallery} in Settings to save it there.` : message(e);

/** Saves a finished file to Photos when the settings say so. One that Photos does not take is still there to share or to
 * keep in Files. */
export async function saveToPhotos(path: string): Promise<Pick<Exported, 'photo' | 'photoError'>> {
  if (!useSettings.getState().saveToAlbum) return {};
  try {
    return { photo: await addToPhotos(path) };
  } catch (e) {
    return { photoError: photosError(e) };
  }
}

/** The apps each target hands the file to on Android, in order, before the share sheet. */
const ANDROID_APPS: Partial<Record<Target, string[]>> = {
  tiktok: ['com.zhiliaoapp.musically', 'com.ss.android.ugc.trill'],
  instagram: ['com.instagram.android'],
  shorts: ['com.google.android.youtube'],
};

const TYPES: Record<string, string> = {
  mp4: 'video/mp4',
  png: 'image/png',
  m4a: 'audio/mp4',
  mp3: 'audio/mpeg',
  wav: 'audio/wav',
  flac: 'audio/flac',
  zip: 'application/zip',
  srt: 'application/x-subrip',
  txt: 'text/plain',
};
const typeOf = (path: string) => TYPES[path.split('.').pop()!.toLowerCase()] ?? 'image/jpeg';
/** Whether it is the sound alone, which Photos and the video apps do not take. */
const isSound = (path: string) => typeOf(path).startsWith('audio/');

/** Hands a finished file to an app, or to the share sheet. */
export async function post(target: Target, made: Pick<Made, 'path' | 'photo'>) {
  const url = Platform.OS === 'android' ? new File(fileUri(made.path)).contentUri : fileUri(made.path);
  if (Platform.OS === 'android') return share(url, typeOf(made.path), ANDROID_APPS[target]);
  if (target === 'instagram' && made.photo && (await Linking.canOpenURL('instagram://app'))) {
    return Linking.openURL(`instagram://library?LocalIdentifier=${encodeURIComponent(made.photo)}`);
  }
  return Share.share({ url });
}

const stem = (path: string) => path.replace(/\.\w+$/, '');
const creditsFile = (path: string) => new File(fileUri(`${stem(path)}.credits.txt`));

/** The credits the engine wrote beside an exported video or sound that uses CC BY sounds or footage. */
export function creditsOf(path: string) {
  const file = creditsFile(path);
  return file.exists ? file.textSync() : null;
}

/** Copies a finished file where the user picks, and into a folder with the captions, chapters and credits under its name. */
export function saveToFiles({ path, beside }: Pick<Made, 'path' | 'beside'>): Promise<boolean> {
  const file = path.split('/').pop()!;
  const texts = beside ?? (creditsFile(path).exists ? [`${stem(path)}.credits.txt`] : []);
  if (texts.length === 0) return saveFile(file, typeOf(path), path);
  const endings = texts.map((text) => text.slice(stem(path).length));
  const write = async (target: File, folder: Directory, name: string) => {
    await fill(target, path);
    for (const [i, text] of texts.entries()) await fill(folder.createFile(stem(name) + endings[i], typeOf(text)), text);
  };
  return saveToFolder(file, typeOf(path), write, endings);
}

export function ExportDone(props: Props) {
  return (
    <View accessibilityViewIsModal style={[StyleSheet.absoluteFill, styles.screen]}>
      <Screen uses="pages">
        <Done {...props} />
      </Screen>
    </View>
  );
}

function Done({ result, title, cover, back = 'Back to export settings', onBack, onKeepEditing }: Props) {
  const room = useRoom();
  const whole = useWhole();
  const insets = useSafeAreaInsets();
  /** The video's page; the rest then has the right one. */
  const page = leftPageOf(whole);
  const stacked = whole.layout === 'stacked';
  const sideways = !page && room.width > room.height;
  /** A page lying down, whose picture stands where the export's settings had it, under the whole bar. */
  const lying = whole.layout === 'sideways';
  const side = Math.min(SIDE, room.width * 0.6);
  const beside = page ?? (lying ? { left: 0, top: 0, width: room.width - side, height: room.height } : null);
  const large = !!page || stacked;
  const [tab, setTab] = useState<Tab>('video');
  const [made, setMade] = useState<Partial<Record<Tab, Making>>>({ video: { state: 'done', ...result } });
  const [adding, setAdding] = useState<{ tab: Tab; error?: string } | null>(
    result.photoError ? { tab: 'video', error: result.photoError } : null,
  );
  const [box, setBox] = useState<{ width: number; height: number } | null>(null);
  useBack(() => {
    onBack();
    return true;
  });
  const picking = useRef(false);
  const [credits] = useState(() => creditsOf(result.path));
  const captioned = useEngine((s) => !!s.snapshot?.project.tracks.some((t) => isCaptionTrack(t) && t.clips.length > 0));
  const chapters = useChapterList();
  const download = useEngine((s) => Object.values(s.jobs).find((job) => job.kind === 'vision-models' && !job.done));
  const current = made[tab];
  const done = current?.state === 'done' ? current : null;
  const tabs: Tab[] = ['video', ...(cover ? (['cover'] as const) : [])];
  const sound = isSound(result.path);

  const make = async (next: Tab) => {
    setTab(next);
    if (next === 'video' || (made[next] && made[next].state !== 'failed')) return;
    const epoch = sessionEpoch();
    setMade((m) => ({ ...m, [next]: { state: 'making', progress: 0 } }));
    try {
      const drawn = cover && thumbnailOf(useEngine.getState().snapshot?.project, cover);
      if (drawn && needsPerson(drawn) && !(await getVision('mask', await onCellular()))) return showVideo();
      if (epoch !== sessionEpoch()) return;
      const job = await runJob('exportCover', { format: cover, path: `${stem(result.path)} cover.jpg`, epoch });
      if (job.error) throw new Error(job.error);
      const meta = [`${job.result.width} × ${job.result.height}`, fileSize(job.result.bytes, 1)].join(DOT);
      const aspect = job.result.width / job.result.height;
      setMade((m) => ({ ...m, [next]: { state: 'done', path: job.result.path, meta, aspect } }));
      if (job.result.note) say(job.result.note);
    } catch (e) {
      setMade((m) => ({ ...m, [next]: { state: 'failed', error: photosError(e) } }));
    }
  };

  const showVideo = () => {
    setTab('video');
    setMade(({ video }) => ({ video }));
  };

  const editCover = () => {
    showVideo();
    router.push('/cover');
  };

  const addPhoto = async (path: string) => {
    if (adding && !adding.error) return;
    setAdding({ tab });
    try {
      // The system does not ask again once it was refused; only Settings can change that.
      const { granted, canAskAgain } = await getPermissionsAsync(true);
      if (!granted && !canAskAgain) await Linking.openSettings();
      const photo = await addToPhotos(path);
      setMade((m) => ({ ...m, [tab]: { ...m[tab], photo } }));
      setAdding(null);
    } catch (e) {
      setAdding({ tab, error: photosError(e) });
    }
  };

  const toFiles = async (file: Made) => {
    if (picking.current) return;
    picking.current = true;
    try {
      if (!(await saveToFiles(file))) return;
      say('Saved to Files.');
      setAdding((now) => (now?.error ? null : now));
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      picking.current = false;
    }
  };

  const target = (key: string, label: string, fill: string, icon: ReactNode, onPress: (file: Made) => void) => (
    <Pressable
      key={key}
      accessibilityRole="button"
      accessibilityLabel={label === 'Save to Files' ? label : `Post to ${label}`}
      disabled={!done}
      onPress={() => done && onPress(done)}
      style={[styles.target, large && styles.targetBeside, !done && styles.dim]}>
      <View style={[styles.tile, large && styles.tileBeside, { backgroundColor: fill }]}>{icon}</View>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.targetLabel}>
        {label}
      </Text>
    </Pressable>
  );

  const below = sideways ? Math.max(insets.bottom, 16) + (lying ? NAMED : 0) : stacked ? 20 : 0;
  const still = !!done && typeOf(done.path).startsWith('image/');
  // A sound and a YouTube thumbnail are nothing to post to the apps for short videos.
  const plain = sound || (still && done.aspect > 1);
  const most = page ? { width: page.width - 56, height: page.height - 40 } : box && (lying ? { width: box.width - 32, height: Math.min(box.height - 20 - below, 356) } : { width: Math.min(box.width - 40, 358), height: Math.min(box.height - 4 - below, 398) });
  const card = most && fit(done?.aspect ?? result.aspect, most.width, most.height);
  const hero = (
    <View style={[styles.hero, { paddingBottom: below }, beside && [styles.heroBeside, beside], lying && styles.heroLying]} onLayout={(e) => setBox(e.nativeEvent.layout)}>
      {card && still && (
        <View style={[styles.card, card]}>
          <Image resizeMode="cover" source={{ uri: fileUri(done.path) }} style={styles.cardInside} />
          <View pointerEvents="none" style={styles.cardRim} />
        </View>
      )}
      {card && done && !still && <Player key={done.path} path={done.path} durationUs={done.durationUs} size={card} sound={sound} />}
      {current?.state === 'making' && <ActivityIndicator color={color.fg} />}
      {current?.state === 'making' && download && (
        <>
          <Text style={styles.failed}>{`Downloading the person model · ${Math.floor((download.progress ?? 0) * 100)}%`}</Text>
          <Button kind="raised" height={44} label="Stop" onPress={() => call('cancel', { id: download.id }).catch(() => {})} />
        </>
      )}
      {current?.state === 'failed' && (
        <>
          <Text style={styles.failed}>{current.error}</Text>
          <Button kind="raised" height={44} label="Try again" onPress={() => make(tab)} />
          <Button kind="raised" height={44} label="Edit the cover" onPress={editCover} />
        </>
      )}
    </View>
  );

  const failedAdding = adding?.tab === tab ? adding.error : undefined;
  const saved = (
    <View style={[styles.saved, page && styles.savedBeside]}>
      {sound ? null : done?.photo ? (
        <View style={styles.savedLine}>
          <CircleCheck size={page ? 26 : 20} color={color.ok} />
          <Text style={[styles.savedTitle, page && styles.savedTitleLarge]}>Saved to {gallery}</Text>
        </View>
      ) : (
        <Pressable
          accessibilityRole="button"
          disabled={!done || (adding?.tab === tab && !failedAdding)}
          onPress={() => done && addPhoto(done.path)}
          style={[styles.add, !done && styles.dim]}>
          {adding?.tab === tab && !failedAdding ? (
            <ActivityIndicator color={color.fg} />
          ) : (
            <Text style={styles.addLabel}>Save to {gallery}</Text>
          )}
        </Pressable>
      )}
      {page && (
        <Text numberOfLines={2} style={styles.project}>
          {title}
        </Text>
      )}
      <Text numberOfLines={2} style={[styles.facts, page && styles.factsBeside, !!failedAdding && styles.factsError]}>
        {failedAdding ?? done?.meta ?? ''}
      </Text>
    </View>
  );

  const lacking = tab === 'video' && result.without && withoutText(result.without, 'the video was exported');
  const body = (
    <View style={[styles.body, { paddingBottom: Math.max(insets.bottom, 20) }, sideways && styles.sideBody, page && styles.bodyBeside, stacked && styles.bodyUnder]}>
      {saved}
      {!!lacking && <Note text={lacking} />}
      {plain && done ? (
        <View style={styles.beside}>
          <Button label="Save to Files" Icon={Folder} onPress={() => toFiles(done)} style={styles.half} />
          <Button label="Share" kind="raised" Icon={ShareIcon} onPress={() => post('more', done).catch(() => {})} style={styles.half} />
        </View>
      ) : (
        <View style={[styles.targets, page && styles.targetsBeside, stacked && styles.targetsUnder]}>
          {target('tiktok', 'TikTok', BRAND.tiktok, <BrandIcon name="tiktok" />, (f) => post('tiktok', f).catch(() => {}))}
          {target('instagram', 'Instagram', BRAND.instagram, <BrandIcon name="instagram" />, (f) => post('instagram', f).catch(() => {}))}
          {tab === 'video' &&
            !still &&
            target('shorts', 'YouTube Shorts', BRAND.youtube, <BrandIcon name="youtubeShorts" />, (f) => post('shorts', f).catch(() => {}))}
          {target('files', 'Save to Files', color.raised, <Folder size={28} color="#fff" strokeWidth={1.75} />, toFiles)}
        </View>
      )}
      {credits && (
        <View style={styles.credits}>
          <Text style={styles.creditsText}>The description needs credits</Text>
          <Button label="Copy credits" kind="raised" Icon={Copy} height={44} onPress={() => copyCredits(credits)} />
        </View>
      )}
      {!sound && result.whole && (captioned || chapters) && (
        <View style={styles.beside}>
          {captioned && (
            <Button
              label="Captions as .srt"
              kind="raised"
              Icon={Captions}
              height={44}
              onPress={() => saveCaptions(title)}
              style={styles.half}
            />
          )}
          {chapters && (
            <Button
              label="Chapters"
              kind="raised"
              Icon={ListVideo}
              height={44}
              reason={chapters.problem}
              onPress={() => Share.share({ message: chapters.text }).catch(() => {})}
              style={styles.half}
            />
          )}
        </View>
      )}
      <Button label="Back to editing" kind="raised" Icon={Scissors} height={page ? 56 : 52} onPress={onKeepEditing} style={stacked && styles.last} />
    </View>
  );

  return (
    <View style={[styles.flex, { paddingTop: insets.top, paddingLeft: insets.left, paddingRight: insets.right }, page && rightPage(whole), lying && { paddingLeft: room.width - side }]}>
      <NavBar
        left={<GlassButton Icon={ChevronLeft} label={back} onPress={onBack} />}
        title={page ? undefined : title}
        right={
          !plain && (
            <GlassButton Icon={ShareIcon} label="Share" disabled={!done} onPress={() => done && post('more', done).catch(() => {})} />
          )
        }
        style={page && styles.barBeside}
      />
      {tabs.length > 1 && (
        <View style={[styles.tabs, page && styles.tabsBeside]}>
          <Segmented
            label="File"
            fill
            options={tabs.map((t) => ({ value: t, label: t[0].toUpperCase() + t.slice(1) }))}
            value={tab}
            onChange={make}
          />
        </View>
      )}
      <View style={[styles.flex, sideways && !lying && styles.row, beside && styles.parts]}>
        {hero}
        <ScrollView
          alwaysBounceVertical={false}
          style={beside ? styles.flex : sideways ? [styles.side, { maxWidth: room.width * 0.6 }] : stacked ? { flexGrow: 0, height: whole.height / 2 } : styles.under}
          contentContainerStyle={page ? styles.end : stacked && styles.whole}>
          {body}
        </ScrollView>
      </View>
    </View>
  );
}

/** Plays the finished video, or the sound alone behind its icon. Until it is played, the video shows a moment past a fade
 * in, as its project's card does. */
function Player({
  path,
  durationUs,
  size,
  sound,
}: {
  path: string;
  durationUs?: number;
  size: { width: number; height: number };
  sound: boolean;
}) {
  const player = useVideoPlayer(fileUri(path), (p) => {
    p.loop = !sound;
    p.timeUpdateEventInterval = 0.1;
  });
  const { currentTime } = useEvent(player, 'timeUpdate', {
    currentTime: 0,
    currentLiveTimestamp: null,
    currentOffsetFromLive: null,
    bufferedPosition: 0,
  });
  const { isPlaying } = useEvent(player, 'playingChange', { isPlaying: false });
  const { status } = useEvent(player, 'statusChange', { status: player.status });
  const waits = useRef<'load' | 'play' | null>(sound ? null : 'load');
  useEffect(() => {
    if (status !== 'readyToPlay' || waits.current !== 'load') return;
    waits.current = 'play';
    player.currentTime = posterTime(player.duration * US) / US;
  }, [status, player]);
  const play = () => {
    if (waits.current === 'play' || (sound && played >= 0.99)) player.currentTime = 0;
    waits.current = null;
    player.play();
  };
  const length = durationUs ?? player.duration * 1e6;
  const played = player.duration > 0 ? Math.min(1, currentTime / player.duration) : 0;
  return (
    <View style={[styles.card, size]}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={isPlaying ? 'Pause' : 'Play'}
        onPress={() => (isPlaying ? player.pause() : play())}
        style={styles.cardInside}>
        {sound ? (
          <View style={styles.soundIcon}>
            <AudioLines size={48} color={color.muted} strokeWidth={1.5} />
          </View>
        ) : (
          <VideoView player={player} nativeControls={false} contentFit="contain" style={StyleSheet.absoluteFill} />
        )}
        <View style={styles.pill}>
          <Text style={styles.pillLabel}>{time(length)}</Text>
        </View>
        {isPlaying && (
          <View style={styles.progress}>
            <View style={[styles.progressFill, { width: `${played * 100}%` }]} />
          </View>
        )}
      </Pressable>
      <View pointerEvents="none" style={styles.cardRim} />
      {(!isPlaying || sound) && (
        <View pointerEvents="box-none" style={styles.center}>
          <GlassButton
            Icon={isPlaying ? Pause : Play}
            label={isPlaying ? 'Pause' : 'Play'}
            size={56}
            iconSize={24}
            onPress={() => (isPlaying ? player.pause() : play())}
          />
        </View>
      )}
    </View>
  );
}

/** The width of what stands beside the picture on a screen lying down. */
const SIDE = 390;
/** What the export's settings have under their picture, its name and facts. */
const NAMED = 49;

const styles = StyleSheet.create({
  screen: { backgroundColor: color.bg },
  flex: { flex: 1 },
  // The video is placed on the left page from the screen's own corner.
  parts: { position: 'static' },
  heroBeside: { position: 'absolute', flex: 0, paddingTop: 0 },
  heroLying: { paddingTop: 20 },
  under: { flexGrow: 0, flexShrink: 0 },
  whole: { flexGrow: 1 },
  end: { flexGrow: 1, justifyContent: 'flex-end' },
  barBeside: { minHeight: 0 },
  tabsBeside: { paddingTop: 10, paddingHorizontal: 0 },
  bodyBeside: { paddingHorizontal: 0, paddingBottom: 53, gap: 32 },
  bodyUnder: { flexGrow: 1 },
  last: { marginTop: 'auto' },
  savedBeside: { alignItems: 'flex-start', gap: 8 },
  savedTitleLarge: { fontSize: 26, letterSpacing: -0.5 },
  project: { color: color.fg, fontFamily: font.regular, fontSize: 15 },
  factsBeside: { fontSize: 14, textAlign: 'left' },
  targetsBeside: { justifyContent: 'flex-start', gap: 10, paddingVertical: 12 },
  targetsUnder: { justifyContent: 'center', gap: 10 },
  targetBeside: { flexGrow: 1, flexShrink: 1, maxWidth: 84 },
  tileBeside: { width: '100%', height: 'auto', aspectRatio: 1, borderRadius: 22 },
  tabs: { paddingHorizontal: 16, paddingBottom: 8 },
  row: { flex: 1, flexDirection: 'row' },
  side: { width: SIDE, flexGrow: 0 },
  hero: { flex: 1, paddingTop: 4, gap: 16, alignItems: 'center', justifyContent: 'center' },
  card: { borderRadius: 26, backgroundColor: color.raised, boxShadow: '0px 16px 40px #00000099' },
  cardInside: { ...StyleSheet.absoluteFill, borderRadius: 26, overflow: 'hidden' },
  cardRim: { ...StyleSheet.absoluteFill, borderRadius: 26, borderWidth: 1, borderColor: '#ffffff1a' },
  soundIcon: { flex: 1, paddingTop: 20, alignItems: 'center' },
  center: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center' },
  pill: {
    position: 'absolute',
    left: 12,
    bottom: 12,
    borderRadius: 8,
    paddingVertical: 2,
    paddingHorizontal: 7,
    borderWidth: 1,
    borderColor: '#ffffff1f',
    backgroundColor: '#000000a0',
  },
  pillLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 12, fontVariant: ['tabular-nums'] },
  progress: { position: 'absolute', left: 0, right: 0, bottom: 0, height: 3, backgroundColor: '#ffffff40' },
  progressFill: { height: 3, backgroundColor: '#fff' },
  failed: { color: color.muted, fontFamily: font.regular, fontSize: 14, textAlign: 'center', paddingHorizontal: 24 },
  dim: { opacity: 0.4 },
  body: { paddingTop: 20, paddingHorizontal: 20, gap: 20 },
  sideBody: { paddingTop: 8 },
  saved: { alignItems: 'center', gap: 6 },
  savedLine: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  savedTitle: { color: color.fg, fontFamily: font.bold, fontSize: 20, letterSpacing: -0.3 },
  add: {
    height: 40,
    minWidth: 160,
    paddingHorizontal: 20,
    borderRadius: 20,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  addLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  facts: { color: color.muted, fontFamily: font.medium, fontSize: 13, textAlign: 'center', fontVariant: ['tabular-nums'] },
  factsError: { color: color.danger },
  credits: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  creditsText: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  beside: { flexDirection: 'row', gap: 10 },
  half: { flex: 1 },
  targets: { flexDirection: 'row', justifyContent: 'space-between' },
  target: { width: 78, alignItems: 'center', gap: 8 },
  tile: {
    width: 60,
    height: 60,
    borderRadius: 18,
    borderWidth: 1,
    borderColor: '#ffffff1f',
    alignItems: 'center',
    justifyContent: 'center',
  },
  targetLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12, textAlign: 'center' },
});
