import { useFocusEffect, useNavigation, useRouter } from 'expo-router';
import { ArrowDownWideNarrow, Check, ChevronLeft, ChevronRight, GalleryVerticalEnd, Sparkles, TriangleAlert } from 'lucide-react-native';
import { useCallback, useEffect, useEffectEvent, useMemo, useState } from 'react';
import { Alert, Image, PixelRatio, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { REEL_LIMIT_US, moved } from '../../src/lib/reelRules';
import type { ReelCandidate } from '../../src/lib/types';
import { showActionSheet } from '../src/ActionSheet';
import { ProgressRow } from '../src/components/ProgressRow';
import { findLost, lostAssets, lostKind } from '../src/editor/missing';
import { Note } from '../src/editor/parts';
import { call, latestJob, loadProjects, message, sameProject, stopWork, useEngine } from '../src/engine';
import { hasRail, useLayout } from '../src/layout';
import { say } from '../src/Messages';
import {
  findMoments,
  findMomentsHere,
  isRunning,
  makeReels,
  moments,
  openMoment,
  openSource,
  setStatus,
  useFindsAlone,
  useMadeReels,
  useReels,
  useReelsLock,
  type Reel,
} from '../src/reels';
import { EdgeButtons } from '../src/Screen';
import { useSettings } from '../src/settings';
import { choice, color, font, time } from '../src/theme';
import { useTranscript } from '../src/transcript';
import { Button, GlassButton } from '../src/ui';

const THUMB = { width: 56, height: 76 };
const MARK = 11;
const SORTS = ['time', 'score'] as const;
const MOVED = 'Its words moved since it was found. Use Find again.';
const GONE = "This reel's project is not on this phone. It may be in the Trash.";

const tell = (error: string) => useEngine.setState({ error });

export default function ReelsMoments() {
  const router = useRouter();
  const navigation = useNavigation();
  const rail = hasRail(useLayout());
  const insets = useSafeAreaInsets();
  const source = useReels((s) => s.source);
  const { reelFinish: finish, reelFraming: framing } = useSettings();
  const open = useEngine((s) => sameProject(s.snapshot?.path, source?.path));
  const snapshot = useEngine((s) => s.snapshot);
  const job = useEngine(latestJob('reels'));
  const lock = useReelsLock();
  const alone = useFindsAlone();
  const made = useMadeReels();
  const { view } = useTranscript();
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  const [starting, setStarting] = useState(false);
  const [focused, setFocused] = useState(false);
  const [sort, setSort] = useState<(typeof SORTS)[number]>('time');
  const [stripWidth, setStripWidth] = useState(0);
  const lost = useMemo(() => (open && snapshot ? lostAssets(snapshot, true)[0] : undefined), [open, snapshot]);
  const found = moments(source?.candidates);
  const list = sort === 'score' ? [...found].sort((a, b) => b.score - a.score) : found;
  const words = (open && view?.words) || null;
  const stale = (c: ReelCandidate) => moved(c, words);
  const picked = found.filter((c) => c.status === 'picked' && !stale(c));
  const unchecked = found.filter((c) => c.status === 'proposed' && !stale(c));
  const pickedUs = picked.reduce((sum, c) => sum + c.durationUs, 0);
  const durationUs = source?.durationUs || 1;
  const making = isRunning(job) ? job : null;
  const finding = useReels((s) => s.phase !== 'idle');
  /** No moment is left to make: all were made, or their words moved. */
  const spent = found.length === 0 || (found.every((c) => stale(c) || c.status === 'rejected') && found.some(stale));

  useFocusEffect(
    useCallback(() => {
      openSource().catch((e) => message(e) && tell(message(e)));
      loadProjects().catch(() => {});
      setFocused(true);
      return () => setFocused(false);
    }, []),
  );

  // A still is of the moment as it starts now, so one that was trimmed gets another.
  const stillOf = (c: ReelCandidate) => `${c.id}:${c.startUs}`;
  const wanted = found.map(stillOf).join();
  const draw = useEffectEvent(async (live: () => boolean) => {
    if (!source) return;
    const k = Math.max(THUMB.width / source.width, THUMB.height / source.height) * PixelRatio.get();
    for (const c of found) {
      const key = stillOf(c);
      if (!live()) return;
      if (thumbs[key]) continue;
      const tUs = Math.min(c.endUs - 1, c.startUs + 1_000_000);
      const path = await call<string>('frame', { tUs, width: Math.round(source.width * k), height: Math.round(source.height * k) }).catch(
        () => null,
      );
      if (live() && path) setThumbs((all) => ({ ...all, [key]: `file://${path}` }));
    }
  });
  useEffect(() => {
    if (!open || !focused) return;
    let live = true;
    draw(() => live);
    return () => {
      live = false;
    };
  }, [wanted, open, focused]);

  const review = (ids: string[], at: string) => {
    useReels.setState({ review: { ids, at } });
    router.push('/reels-review');
  };
  const make = async () => {
    setStarting(true);
    try {
      const { made: ids, why } = await makeReels(picked.map((c) => c.id));
      if (why) Alert.alert("Couldn't make the reels", why);
      if (ids.length === 0) return;
      if (navigation.isFocused()) review(ids, ids[0]);
      else say(ids.length === 1 ? 'Made 1 reel.' : `Made ${ids.length} reels.`, { label: 'Show', run: () => review(ids, ids[0]) });
    } catch (e) {
      Alert.alert("Couldn't make the reels", message(e));
    } finally {
      setStarting(false);
    }
  };

  const findAgain = async () => {
    const failed = (why: string) => Alert.alert('No moments found', why);
    await (alone ? findMomentsHere() : findMoments()).then(
      ({ why }) => why && failed(why),
      (e) => message(e) && failed(message(e)),
    );
  };

  const listen = async (c: ReelCandidate) => {
    try {
      await openMoment(c);
      router.push({ pathname: '/reel-trim', params: { id: c.id } });
    } catch (e) {
      if (message(e)) tell(message(e));
    }
  };

  const chooseSort = () =>
    showActionSheet(
      {
        title: 'Sort moments',
        options: ['By time in the video', 'By score, best first', 'Cancel'],
        cancelButtonIndex: 2,
        userInterfaceStyle: 'dark',
      },
      (i) => i < SORTS.length && setSort(SORTS[i]),
    );

  const checkAll = () => {
    if (lock) return tell(lock);
    if (unchecked.length > 0)
      setStatus(
        unchecked.map((c) => c.id),
        'picked',
      );
    else
      setStatus(
        picked.map((c) => c.id),
        'proposed',
      );
  };

  const label = picked.length === 0 ? 'Make reels' : picked.length === 1 ? 'Make 1 reel' : `Make ${picked.length} reels`;
  const shape = !source?.reframed ? '9:16' : framing === 'blur' ? '9:16 over a blur' : 'cropped to 9:16';
  const looks = [finish.captions && 'captioned', finish.zooms && 'zoomed', shape].filter(Boolean).join(' · ');
  const counts = [found.length > 0 && `${found.length} found`, made.length > 0 && `${made.length} made`].filter(Boolean);

  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <View style={[styles.nav, rail && styles.navAlone]}>
        <EdgeButtons>
          <GlassButton Icon={ChevronLeft} label="Back" onPress={() => router.back()} />
        </EdgeButtons>
        <EdgeButtons order={1}>
          <GlassButton
            Icon={ArrowDownWideNarrow}
            label={sort === 'time' ? 'Sort moments, now by time' : 'Sort moments, now by score'}
            onPress={chooseSort}
          />
        </EdgeButtons>
      </View>
      <View style={styles.header}>
        <View style={styles.titleRow}>
          <Text accessibilityRole="header" style={styles.title}>
            Moments
          </Text>
          {unchecked.length + picked.length > 0 && (
            <Pressable
              accessibilityRole="button"
              accessibilityHint={lock ?? undefined}
              accessibilityState={{ disabled: !!lock || !open }}
              disabled={!open}
              onPress={checkAll}
              style={[styles.all, (!!lock || !open) && styles.off]}>
              <Text style={styles.allLabel}>{unchecked.length > 0 ? 'Check all' : 'Uncheck all'}</Text>
            </Pressable>
          )}
        </View>
        {source && (
          <Text numberOfLines={1} style={styles.meta}>
            {[source.name, time(source.durationUs), ...counts].join(' · ')}
          </Text>
        )}
      </View>
      {found.length > 0 && (
        <View style={styles.overview}>
          <View style={styles.strip} onLayout={(e) => setStripWidth(e.nativeEvent.layout.width)}>
            {stripWidth > 0 &&
              found.map((c) => {
                const width = Math.max(MARK, ((c.endUs - c.startUs) / durationUs) * stripWidth);
                const left = Math.min(stripWidth - width, (c.startUs / durationUs) * stripWidth);
                return (
                  <View
                    key={c.id}
                    style={[styles.mark, { left, width, backgroundColor: picked.includes(c) ? color.accent : '#ffffff40' }]}
                  />
                );
              })}
          </View>
          <View style={styles.scale}>
            <Text style={styles.scaleLabel}>{time(0)}</Text>
            <Text style={styles.scaleLabel}>{time(durationUs)}</Text>
          </View>
        </View>
      )}
      {lost && (
        <View style={styles.note}>
          <Note text={`${lost.name} is missing.`} action={`Find ${lostKind(lost)}`} onAction={() => findLost(lost)} />
        </View>
      )}
      <ScrollView style={styles.flex} contentContainerStyle={styles.list}>
        {list.map((c) => (
          <Moment key={c.id} c={c} thumb={thumbs[stillOf(c)]} stale={stale(c)} off={!open} lock={lock} onOpen={() => listen(c)} />
        ))}
        {made.length > 0 && (
          <Text accessibilityRole="header" style={styles.section}>
            Made
          </Text>
        )}
        {made.map((reel) => (
          <Made
            key={reel.id}
            reel={reel}
            onOpen={() =>
              review(
                made.filter((r) => r.path).map((r) => r.id),
                reel.id,
              )
            }
          />
        ))}
      </ScrollView>
      {found.length + made.length > 0 && (
        <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, 20) }]}>
          {found.length > 0 && (
            <View style={styles.summary}>
              <Text style={styles.chosen}>
                {picked.length} chosen · {time(pickedUs)} in total
              </Text>
              <Text style={styles.looks}>{looks.charAt(0).toUpperCase() + looks.slice(1)}</Text>
            </View>
          )}
          {making ? (
            <ProgressRow label={making.phase || 'Making reels'} part={making.progress ?? 0} onCancel={() => stopWork(making)} />
          ) : spent || finding ? (
            <Button
              Icon={Sparkles}
              label={finding ? 'Finding moments…' : 'Find again'}
              disabled={finding || !open}
              reason={finding ? null : lock}
              onPress={findAgain}
            />
          ) : (
            <Button
              Icon={GalleryVerticalEnd}
              label={label}
              disabled={starting || !open}
              reason={
                starting
                  ? null
                  : (lock ??
                    (lost ? `Find the missing ${lostKind(lost)} first.` : picked.length === 0 ? 'Check the moments to make.' : null))
              }
              onPress={make}
            />
          )}
        </View>
      )}
    </SafeAreaView>
  );
}

/** A moment: pressing it opens it to listen to and trim, its circle checks it, and touching and holding it rejects it. */
function Moment({
  c,
  thumb,
  stale,
  off,
  lock,
  onOpen,
}: {
  c: ReelCandidate;
  thumb?: string;
  stale: boolean;
  off: boolean;
  lock: string | null;
  onOpen: () => void;
}) {
  const on = c.status === 'picked' && !stale;
  const rejected = c.status === 'rejected';
  const long = c.durationUs > REEL_LIMIT_US;
  const why = stale ? MOVED : lock;
  const verb = rejected ? 'Restore' : 'Reject';
  const reject = () => (lock ? tell(lock) : setStatus([c.id], rejected ? 'proposed' : 'rejected'));
  const menu = () =>
    showActionSheet(
      {
        title: c.title,
        options: [verb, 'Cancel'],
        cancelButtonIndex: 1,
        destructiveButtonIndex: rejected ? undefined : 0,
        userInterfaceStyle: 'dark',
      },
      (i) => i === 0 && reject(),
    );
  /** One found without an AI has only its opening words for a title. */
  const named = !c.hook.startsWith(c.title.replace(/…$/, ''));
  const state = [stale ? MOVED : null, rejected ? 'rejected' : null, long ? 'longer than a minute' : null].filter(Boolean).join(', ');
  return (
    <View style={[styles.moment, on && styles.momentOn]}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`${c.title}, ${time(c.durationUs)}, score ${Math.round(c.score * 100)}. ${c.hook}`}
        accessibilityValue={state ? { text: state } : undefined}
        accessibilityHint="Plays and trims it"
        accessibilityActions={[{ name: 'activate' }, { name: 'reject', label: verb }]}
        onAccessibilityAction={(e) => (e.nativeEvent.actionName === 'reject' ? reject() : onOpen())}
        onPress={onOpen}
        onLongPress={off ? undefined : menu}
        style={[styles.body, rejected && styles.rejected]}>
        <View style={styles.thumb}>
          {thumb && <Image source={{ uri: thumb }} style={StyleSheet.absoluteFill} resizeMode="cover" />}
          <View style={styles.chip}>
            <Text style={styles.chipLabel}>{time(c.durationUs)}</Text>
          </View>
        </View>
        <View style={styles.text}>
          <Text numberOfLines={named ? 1 : 2} style={styles.momentTitle}>
            {named ? c.title : `“${c.hook}”`}
          </Text>
          {named && (
            <Text numberOfLines={1} style={styles.hook}>
              “{c.hook}”
            </Text>
          )}
          {stale ? (
            <Warning text="Its words moved. Find again." />
          ) : long ? (
            <Warning text={`${time(c.startUs)} · ${time(c.durationUs)}, over a minute`} />
          ) : (
            <Text numberOfLines={1} style={styles.at}>
              {[time(c.startUs), time(c.durationUs), rejected && 'Rejected'].filter(Boolean).join(' · ')}
            </Text>
          )}
        </View>
      </Pressable>
      <Pressable
        accessibilityRole="checkbox"
        accessibilityState={{ checked: on, disabled: !!why || off }}
        accessibilityLabel={`Make “${c.title}”`}
        accessibilityHint={why ?? undefined}
        disabled={off}
        onPress={() => (why ? tell(why) : setStatus([c.id], on ? 'proposed' : 'picked'))}
        style={styles.scoreCol}>
        <Text style={[styles.score, !on && styles.scoreOff]}>{Math.round(c.score * 100)}</Text>
        <View style={[styles.check, on ? styles.checkOn : styles.checkOff, !!why && styles.off]}>
          {on && <Check size={14} color="#fff" strokeWidth={3} />}
        </View>
      </Pressable>
    </View>
  );
}

function Warning({ text }: { text: string }) {
  return (
    <View style={styles.warning}>
      <TriangleAlert size={12} color={color.warn} />
      <Text numberOfLines={1} style={[styles.at, styles.warn]}>
        {text}
      </Text>
    </View>
  );
}

/** A reel made earlier; pressing it opens it to play, edit and export. */
function Made({ reel, onOpen }: { reel: Reel; onOpen: () => void }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${reel.title}, made, ${time(reel.durationUs)}`}
      accessibilityHint={reel.path ? 'Plays, edits and exports it' : GONE}
      accessibilityState={{ disabled: !reel.path }}
      onPress={() => (reel.path ? onOpen() : tell(GONE))}
      style={[styles.moment, !reel.path && styles.rejected]}>
      <View style={styles.thumb}>
        {reel.poster && <Image source={{ uri: `file://${reel.poster}` }} style={StyleSheet.absoluteFill} resizeMode="cover" />}
      </View>
      <View style={styles.text}>
        <Text numberOfLines={1} style={styles.momentTitle}>
          {reel.title}
        </Text>
        <Text style={styles.at}>{time(reel.durationUs)}</Text>
      </View>
      <ChevronRight size={18} color={color.subtle} style={styles.chevron} />
    </Pressable>
  );
}

const tabular = { fontVariant: ['tabular-nums' as const] };

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  flex: { flex: 1 },
  navAlone: { height: 16 },
  nav: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', paddingTop: 4, paddingHorizontal: 16 },
  header: { gap: 2, paddingTop: 4, paddingHorizontal: 20, paddingBottom: 16 },
  titleRow: { minHeight: 44, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  title: { color: color.fg, fontFamily: font.bold, fontSize: 28, letterSpacing: -0.4 },
  all: { minHeight: 44, justifyContent: 'center', paddingLeft: 12 },
  allLabel: { color: color.accent, fontFamily: font.semibold, fontSize: 15 },
  off: { opacity: 0.4 },
  meta: { color: color.muted, fontFamily: font.regular, fontSize: 14, ...tabular },
  overview: { gap: 6, paddingHorizontal: 20, paddingBottom: 12 },
  strip: { height: 24, borderRadius: 6, backgroundColor: color.well, overflow: 'hidden' },
  mark: { position: 'absolute', top: 4, height: 16, borderRadius: 3 },
  scale: { flexDirection: 'row', justifyContent: 'space-between' },
  scaleLabel: { color: color.subtle, fontFamily: font.medium, fontSize: 11, ...tabular },
  note: { paddingHorizontal: 20, paddingBottom: 12 },
  section: { color: color.fg, fontFamily: font.semibold, fontSize: 15, paddingTop: 12, paddingBottom: 4, paddingHorizontal: 4 },
  list: { gap: 8, paddingHorizontal: 16, paddingBottom: 12 },
  moment: {
    minHeight: 92,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    paddingLeft: 7,
    borderRadius: 18,
    borderWidth: 1,
    borderColor: 'transparent',
    backgroundColor: color.panel,
  },
  momentOn: choice.on,
  body: { flex: 1, minHeight: 90, flexDirection: 'row', alignItems: 'center', gap: 12 },
  rejected: { opacity: 0.45 },
  thumb: {
    ...THUMB,
    borderRadius: 10,
    overflow: 'hidden',
    backgroundColor: color.raised,
    padding: 4,
    justifyContent: 'flex-end',
    alignItems: 'flex-end',
  },
  chip: { borderRadius: 5, paddingVertical: 1, paddingHorizontal: 5, backgroundColor: '#000000a6' },
  chipLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 10, ...tabular },
  text: { flex: 1, gap: 3 },
  momentTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  hook: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  at: { color: color.subtle, fontFamily: font.medium, fontSize: 12, ...tabular },
  warning: { flexDirection: 'row', alignItems: 'center', gap: 5 },
  warn: { flexShrink: 1, color: color.warn },
  chevron: { marginRight: 14 },
  scoreCol: {
    minWidth: 50,
    alignSelf: 'stretch',
    gap: 8,
    paddingRight: 12,
    paddingLeft: 6,
    alignItems: 'center',
    justifyContent: 'center',
  },
  score: { color: color.fg, fontFamily: font.bold, fontSize: 17, ...tabular },
  scoreOff: { color: color.muted },
  check: { width: 24, height: 24, borderRadius: 12, alignItems: 'center', justifyContent: 'center' },
  checkOn: { backgroundColor: color.accentStrong },
  checkOff: { borderWidth: 1.5, borderColor: '#ffffff40' },
  footer: { gap: 10, paddingTop: 12, paddingHorizontal: 16, borderTopWidth: 1, borderTopColor: color.hairline, backgroundColor: color.bg },
  summary: { flexDirection: 'row', flexWrap: 'wrap', justifyContent: 'space-between', columnGap: 12, rowGap: 2, paddingHorizontal: 4 },
  chosen: { color: color.fg, fontFamily: font.medium, fontSize: 13, ...tabular },
  looks: { flexShrink: 1, color: color.muted, fontFamily: font.regular, fontSize: 13 },
});
