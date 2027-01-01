import * as ImagePicker from 'expo-image-picker';
import { useFocusEffect, useIsFocused, useNavigation, useRouter } from 'expo-router';
import {
  AudioLines,
  Captions,
  ChevronLeft,
  ChevronRight,
  GalleryVerticalEnd,
  Film,
  Replace,
  Scissors,
  Sparkles,
  ZoomIn,
} from 'lucide-react-native';
import { useCallback, useEffect, useMemo, useRef, useState, type ComponentRef } from 'react';
import { ActivityIndicator, Alert, Image, Keyboard, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';

import { LONG_VIDEO_US } from '../../src/lib/reelRules';
import { count as counted } from '../../src/lib/transcript';
import { aiReady, loadModels, loadStatus, useAi } from './ai';
import { call, latestJob, message, result, sameProject, useEngine } from './engine';
import { pickedName } from './importMedia';
import { open, refresh, unreadable } from './library';
import { say } from './Messages';
import { isOnline } from '../../src/lib/onlineWords';
import { OnlineOffer, OnlinePrice } from './components/OnlineSpeech';
import { useOnlineLook } from './onlineSpeech';
import { cancelFinding, chooseOpen, chooseSource, findMoments, findMomentsHere, moments, transcribe, useFindsAlone, useReels, useReelsLock } from './reels';
import { useKeyboardHeight } from './phone';
import { setSettings, useOnline, useSettings } from './settings';
import { listedIn, useShownTeam } from './teams';
import { color, field, font, time } from './theme';
import type { HomeProject } from './types';
import { Button, GlassButton, Group, NavBar, Progress, Row, ScreenTitle, Segmented, megabytes } from './ui';

const aspect = ({ width, height }: { width: number; height: number }) => {
  const r = width / height;
  if (Math.abs(r - 9 / 16) < 0.02) return '9:16';
  if (Math.abs(r - 16 / 9) < 0.02) return '16:9';
  if (Math.abs(r - 1) < 0.02) return '1:1';
  if (Math.abs(r - 4 / 5) < 0.02) return '4:5';
  return `${width}×${height}`;
};

/** What a project holds of reels: moments not made yet, and reels made. */
type Held = { path: string; moments: number; made: number };

const heldText = ({ moments, made }: { moments: number; made: number }) =>
  [counted(moments, 'moment'), made > 0 && `${made} made`].filter(Boolean).join(' · ');

/** How many projects show before More projects. */
const PROJECTS = 3;

/** Finding reels in a long video: the video, what to look for and what each reel gets. `fixed` keeps the video, the one
 * open in the editor. */
export function ReelsPick({ bottom, onBack, fixed }: { bottom: number; onBack?: () => void; fixed?: boolean }) {
  const router = useRouter();
  const navigation = useNavigation();
  const { online } = useOnline();
  const keyboard = useKeyboardHeight();
  const source = useReels((s) => s.source);
  const { count, lengthS, topic, phase } = useReels();
  const { reelFinish: finish, reelFraming: framing } = useSettings();
  const lock = useReelsLock();
  const isOpen = useEngine((s) => sameProject(s.snapshot?.path, source?.path));
  const [last, setLast] = useState<string>();
  const transcribing = useEngine((s) => (phase === 'transcribing' ? latestJob('transcribe')(s) : null));
  const looking = useEngine((s) => (phase === 'looking' ? latestJob('reels-find')(s) : null));
  const status = useAi((s) => s.status);
  const models = useAi((s) => s.models);
  const model = useSettings((s) => s.aiModel);
  const [thumb, setThumb] = useState<string | null>(null);
  const [choosing, setChoosing] = useState(false);
  const keys = useAi((s) => s.keys);
  const ready = aiReady({ status, keys });
  const hasModels = models !== null;
  const alone = useFindsAlone();
  const scroll = useRef<ComponentRef<typeof ScrollView>>(null);
  const topicField = useRef<ComponentRef<typeof TextInput>>(null);

  useFocusEffect(
    useCallback(() => {
      loadStatus().catch(() => {});
      refresh();
    }, []),
  );
  useEffect(() => {
    if (ready && online && !hasModels) loadModels();
  }, [ready, online, hasModels]);
  const { path, durationUs = 0, width = 0, height = 0 } = source ?? {};
  useEffect(() => {
    setThumb(null);
    if (!path) return;
    let live = true;
    const k = 640 / Math.max(width, height);
    call<string>('projectFrame', {
      path,
      tUs: Math.round(durationUs / 3),
      width: Math.round(width * k),
      height: Math.round(height * k),
    })
      .then((file) => live && setThumb(`file://${file}`))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [path, durationUs, width, height]);

  const choose = async () => {
    const picked = await ImagePicker.launchImageLibraryAsync({
      mediaTypes: ['videos'],
      videoExportPreset: ImagePicker.VideoExportPreset.Passthrough,
      preferredAssetRepresentationMode: ImagePicker.UIImagePickerPreferredAssetRepresentationMode.Current,
    });
    const asset = picked.assets?.[0];
    if (picked.canceled || !asset) return;
    setChoosing(true);
    try {
      await chooseSource(asset.uri, (await pickedName(asset)) ?? asset.uri.split('/').pop() ?? 'Video.mov');
    } catch (e) {
      if (message(e)) Alert.alert("Couldn't open the video", message(e));
      return;
    } finally {
      setChoosing(false);
    }
    run(() => transcribe(), "Couldn't transcribe the video");
  };

  const run = async (work: () => Promise<string | null>, failed: string) => {
    try {
      const why = await work();
      if (why) Alert.alert(failed, why);
      return !why;
    } catch (e) {
      if (String(e).includes('MODEL_MISSING')) router.push({ pathname: '/captions-model', params: { from: 'Reels' } });
      else if (message(e)) Alert.alert(failed, message(e));
      return false;
    }
  };

  const change = () => {
    Keyboard.dismiss();
    setLast(source?.path);
    useReels.setState({ source: null });
  };

  const chooseProject = async (project: HomeProject, held?: Held) => {
    Keyboard.dismiss();
    setChoosing(true);
    try {
      if (!(await open(project))) return;
      if (useEngine.getState().snapshot?.recovery)
        return useEngine.setState({ error: "Open this project from Projects first: an AI edit in it didn't finish." });
      chooseOpen();
    } finally {
      setChoosing(false);
    }
    if (held) router.push('/reels-moments');
    else run(() => transcribe(), "Couldn't transcribe the video");
  };

  const find = (here: boolean) => {
    Keyboard.dismiss();
    return run(async () => {
      const { found, why } = await (here ? findMomentsHere() : findMoments());
      if (found > 0 && navigation.isFocused()) router.push('/reels-moments');
      else if (found > 0) say(`Found ${counted(found, 'moment')}.`, { label: 'Show', run: () => router.push('/reels-moments') });
      return why;
    }, 'No moments found');
  };

  const busy = phase !== 'idle';
  const look = useOnlineLook();
  const waiting = moments(source?.candidates).length;
  const percent = (transcribing ?? looking)?.progress ?? 0;
  const blocked = !source ? 'Choose a long video first.' : isOpen && !busy && !choosing ? lock : null;
  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      {onBack && <NavBar left={<GlassButton Icon={ChevronLeft} label="Back" onPress={onBack} />} title="Reels from a video" />}
      <ScrollView
        ref={scroll}
        contentInsetAdjustmentBehavior="never"
        contentContainerStyle={[styles.content, onBack && styles.underBar]}
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="on-drag"
        onLayout={() => topicField.current?.isFocused() && scroll.current?.scrollToEnd()}>
        {!onBack && (
          <View style={styles.titleRow}>
            <ScreenTitle>Reels</ScreenTitle>
          </View>
        )}
        <View style={styles.block}>
          <Pressable
            accessibilityRole={fixed ? 'image' : 'button'}
            accessibilityLabel={!source ? 'Choose a long video' : fixed ? source.name : 'Change the video'}
            disabled={busy || choosing || fixed}
            onPress={source ? change : choose}
            style={styles.thumb}>
            {thumb && <Image source={{ uri: thumb }} style={StyleSheet.absoluteFill} resizeMode="cover" />}
            {choosing ? (
              <ActivityIndicator color={color.fg} style={styles.center} />
            ) : source ? (
              <View style={styles.thumbRow}>
                <View style={styles.pill}>
                  <Text style={styles.pillLabel}>{time(source.durationUs)}</Text>
                </View>
                {!fixed && (
                  <View style={styles.pill}>
                    <Replace size={13} color="#fff" />
                    <Text style={styles.pillLabel}>Change</Text>
                  </View>
                )}
              </View>
            ) : (
              <View style={styles.center}>
                <GalleryVerticalEnd size={22} color={color.muted} />
                <Text style={styles.chooseLabel}>Choose a long video</Text>
              </View>
            )}
          </Pressable>
          {source && (
            <View style={styles.meta}>
              <Text numberOfLines={1} style={styles.sourceTitle}>
                {source.name}
              </Text>
              <Text style={styles.sourceInfo}>
                {source.picture.width} × {source.picture.height} · {aspect(source.picture)} · {megabytes(source.bytes)}
              </Text>
            </View>
          )}
          {busy && (
            <View style={styles.job}>
              <View style={styles.jobRow}>
                <AudioLines size={16} color={color.accent} />
                <Text style={styles.jobLabel}>{phase !== 'transcribing' ? 'Finding moments' : isOnline(transcribing?.phase) ? transcribing!.phase : 'Transcribing'}</Text>
                {phase !== 'finding' ? (
                  percent > 0 && <Text style={styles.percent}>{Math.round(percent * 100)}%</Text>
                ) : (
                  <ActivityIndicator size="small" color={color.accent} />
                )}
              </View>
              <View style={styles.jobRow}>
                {phase !== 'finding' ? <Progress value={percent} /> : <View style={styles.flex} />}
                <Pressable accessibilityRole="button" hitSlop={8} onPress={() => cancelFinding().catch(() => {})}>
                  <Text style={styles.cancel}>Cancel</Text>
                </Pressable>
              </View>
              {phase === 'transcribing' && <OnlinePrice look={look} job={transcribing} />}
            </View>
          )}
        </View>
        {source && isOpen && !busy && <OnlineOffer look={look} again={() => run(() => transcribe(false, true), "Couldn't transcribe the video")} />}
        {source && source.candidates.length > 0 && !busy && (
          <Group>
            <Row
              Icon={GalleryVerticalEnd}
              label={waiting > 0 ? 'Moments' : 'Reels made'}
              value={heldText({ moments: waiting, made: source.candidates.length - waiting })}
              onPress={() => router.push('/reels-moments')}
            />
          </Group>
        )}
        {!source && <Projects last={last} disabled={choosing} onChoose={chooseProject} />}
        <View style={styles.settings}>
          <Group>
            <Row
              label="Reels"
              style={styles.choiceRow}
              right={
                <Segmented
                  label="Reels"
                  value={count}
                  options={[3, 4, 5, 6].map((n) => ({ value: n, label: String(n) }))}
                  onChange={(n) => useReels.setState({ count: n })}
                />
              }
            />
            {!alone && (
              <Row
                label="Length"
                style={styles.choiceRow}
                right={
                  <Segmented
                    label="Length"
                    value={lengthS}
                    options={[15, 30, 60].map((s) => ({ value: s, label: `${s} s` }))}
                    onChange={(s) => useReels.setState({ lengthS: s })}
                  />
                }
              />
            )}
          </Group>
          <Group>
            {(
              [
                ['clean', 'Remove retakes and fillers', Scissors],
                ['captions', 'Captions in your style', Captions],
                ['zooms', 'Zooms on emphasis', ZoomIn],
              ] as const
            ).map(([key, label, Icon]) => (
              <Row
                key={key}
                Icon={Icon}
                label={label}
                toggle={{ value: finish[key], onChange: (on) => setSettings({ reelFinish: { ...finish, [key]: on } }) }}
              />
            ))}
            {source?.reframed && (
              <Row
                label="Fill 9:16"
                style={styles.choiceRow}
                right={
                  <Segmented
                    label="How the reels fill 9:16"
                    value={framing}
                    options={[
                      { value: 'crop', label: 'Center crop' },
                      { value: 'blur', label: 'Blurred background' },
                    ]}
                    onChange={(reelFraming) => setSettings({ reelFraming })}
                  />
                }
              />
            )}
          </Group>
          {!alone && (
            <View style={styles.topic}>
              <Sparkles size={16} color={color.muted} />
              <TextInput
                ref={topicField}
                value={topic}
                onChangeText={(text) => useReels.setState({ topic: text })}
                placeholder="What should the reels be about?"
                placeholderTextColor={color.muted}
                style={styles.topicInput}
              />
            </View>
          )}
        </View>
      </ScrollView>
      <View style={[styles.footer, { paddingBottom: keyboard ? keyboard + 12 : bottom }]}>
        {alone && (
          <Text style={styles.aloneText}>
            {ready
              ? 'You are offline, so Nuzky finds the moments itself, from the words and the sound. Your AI picks better.'
              : 'Nuzky finds the moments from the words and the sound. An AI understands what is said, picks better and names them.'}
          </Text>
        )}
        <View style={styles.ways}>
          <Button
            label={waiting > 0 ? 'Find again' : 'Find moments'}
            disabled={busy || choosing || (!alone && !!source && !model)}
            reason={blocked}
            onPress={() => find(alone)}
            style={[styles.flex, busy && styles.half]}
          />
          {status && !ready ? (
            <Button kind="raised" Icon={Sparkles} label="Set up AI" disabled={!online} onPress={() => router.push('/ai-picker')} style={styles.flex} />
          ) : (
            !alone && (
              <Button kind="raised" label="Find without AI" disabled={busy || choosing} reason={blocked} onPress={() => find(true)} style={styles.flex} />
            )
          )}
        </View>
      </View>
    </SafeAreaView>
  );
}

/** The projects reels can be found in: long videos and those that hold moments already, which come first, as does the one
 * chosen `last`. */
function Projects({
  last,
  disabled,
  onChoose,
}: {
  last?: string;
  disabled: boolean;
  onChoose: (project: HomeProject, held?: Held) => void;
}) {
  const every = useEngine((s) => s.projects);
  const shownTeam = useShownTeam()?.team.id ?? null;
  const projects = useMemo(() => every?.filter((p) => listedIn(p, shownTeam) || sameProject(p.path, last)), [every, shownTeam, last]);
  const [held, setHeld] = useState<Held[]>([]);
  const [all, setAll] = useState(false);
  const focused = useIsFocused();
  useEffect(() => {
    if (!focused) return;
    const paths = (projects ?? []).filter((p) => !unreadable(p)).map((p) => p.path);
    if (paths.length === 0) return;
    let live = true;
    result<Held[]>('reelSources', { paths }).then(
      (found) => live && setHeld(found),
      (e) => live && useEngine.setState({ error: message(e) }),
    );
    return () => {
      live = false;
    };
  }, [projects, focused]);
  const rows = (projects ?? [])
    .filter((p) => !unreadable(p))
    .map((project) => ({ project, held: held.find((h) => h.path === project.path), chosen: sameProject(project.path, last) }))
    .filter((r) => r.chosen || r.held || r.project.durationUs >= LONG_VIDEO_US)
    .sort((a, b) => Number(b.chosen) - Number(a.chosen) || Number(!!b.held) - Number(!!a.held));
  if (rows.length === 0) return null;
  const shown = all ? rows : rows.slice(0, PROJECTS);
  return (
    <Group title="Your projects">
      {shown.map(({ project, held }) => {
        const detail = [time(project.durationUs), held && heldText(held)].filter(Boolean).join(' · ');
        return (
          <Pressable
            key={project.path}
            accessibilityRole="button"
            accessibilityLabel={`${project.name}, ${detail}`}
            accessibilityState={{ disabled }}
            disabled={disabled}
            onPress={() => onChoose(project, held)}
            style={styles.project}>
            <View style={styles.poster}>
              {project.poster ? (
                <Image source={{ uri: `file://${project.poster}` }} style={StyleSheet.absoluteFill} resizeMode="cover" />
              ) : (
                <Film size={14} color={color.muted} />
              )}
            </View>
            <View style={styles.projectText}>
              <Text numberOfLines={1} style={styles.projectName}>
                {project.name}
              </Text>
              <Text numberOfLines={1} style={styles.projectDetail}>
                {detail}
              </Text>
            </View>
            <ChevronRight size={14} color={color.subtle} />
          </Pressable>
        );
      })}
      {rows.length > shown.length && <Row label={`${rows.length - shown.length} more`} onPress={() => setAll(true)} />}
    </Group>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  flex: { flex: 1 },
  titleRow: { minHeight: 44, justifyContent: 'center' },
  content: { gap: 16, paddingTop: 4, paddingHorizontal: 20, paddingBottom: 20 },
  underBar: { paddingTop: 16 },
  block: { gap: 12 },
  thumb: { height: 160, borderRadius: 20, overflow: 'hidden', backgroundColor: color.panel, justifyContent: 'flex-end', padding: 10 },
  center: { position: 'absolute', top: 0, left: 0, right: 0, bottom: 0, alignItems: 'center', justifyContent: 'center', gap: 8 },
  chooseLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  thumbRow: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  pill: {
    height: 28,
    borderRadius: 14,
    paddingHorizontal: 10,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: '#000000a0',
    borderWidth: 1,
    borderColor: color.rim,
  },
  pillLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 12, fontVariant: ['tabular-nums'] },
  meta: { gap: 2 },
  sourceTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  sourceInfo: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  job: { backgroundColor: color.panel, borderRadius: 20, paddingVertical: 14, paddingHorizontal: 16, gap: 10 },
  jobRow: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  jobLabel: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  percent: { color: color.accent, fontFamily: font.semibold, fontSize: 13, fontVariant: ['tabular-nums'] },
  cancel: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  settings: { gap: 16 },
  project: { minHeight: 64, flexDirection: 'row', alignItems: 'center', gap: 12, paddingVertical: 8, paddingHorizontal: 16 },
  poster: {
    width: 36,
    height: 48,
    borderRadius: 8,
    overflow: 'hidden',
    alignItems: 'center',
    justifyContent: 'center',
    backgroundColor: color.raised,
  },
  projectText: { flex: 1, gap: 2 },
  projectName: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  projectDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  choiceRow: { paddingRight: 8 },
  topic: {
    ...field.box,
    height: 52,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    paddingHorizontal: 16,
  },
  topicInput: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 15 },
  footer: { paddingTop: 12, paddingHorizontal: 20, gap: 10, backgroundColor: color.bg, borderTopWidth: 1, borderColor: color.hairline },
  half: { opacity: 0.5 },
  aloneText: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  ways: { flexDirection: 'row', gap: 10 },
});
