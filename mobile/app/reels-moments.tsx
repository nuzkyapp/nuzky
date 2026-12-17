import { useFocusEffect, useRouter } from 'expo-router';
import { ArrowDownWideNarrow, Check, ChevronLeft, Clapperboard } from 'lucide-react-native';
import { useCallback, useEffect, useEffectEvent, useState } from 'react';
import { Alert, Image, PixelRatio, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { showActionSheet } from '../src/ActionSheet';
import { call, latestJob, message, useEngine } from '../src/engine';
import { makeReels, moments, openSource, setPicked, useReels } from '../src/reels';
import { color, font, time } from '../src/theme';
import type { ReelCandidate } from '../../src/lib/types';
import { Button, GlassButton } from '../src/ui';

const THUMB = { width: 56, height: 76 };
const MARK = 11;
const SORTS = ['time', 'score'] as const;

export default function ReelsMoments() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const source = useReels((s) => s.source);
  const finish = useReels((s) => s.finish);
  const project = useEngine((s) => (s.snapshot?.path === source?.path ? s.snapshot?.project : null));
  const job = useEngine(latestJob('reels'));
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  const [making, setMaking] = useState(false);
  const [sort, setSort] = useState<(typeof SORTS)[number]>('time');
  const [stripWidth, setStripWidth] = useState(0);
  const found = moments(project?.reelCandidates);
  const list = sort === 'score' ? [...found].sort((a, b) => b.score - a.score) : found;
  const picked = found.filter((c) => c.status === 'picked');
  const pickedUs = picked.reduce((sum, c) => sum + c.durationUs, 0);
  const durationUs = source?.durationUs || 1;
  const hasProject = project !== null;

  useFocusEffect(
    useCallback(() => {
      openSource().catch((e) => useEngine.setState({ error: message(e) }));
    }, []),
  );

  const ids = found.map((c) => c.id).join();
  const draw = useEffectEvent(async (live: () => boolean) => {
    if (!project || !source) return;
    const k = Math.max(THUMB.width / source.width, THUMB.height / source.height) * PixelRatio.get();
    for (const c of found) {
      if (!live() || thumbs[c.id]) continue;
      const tUs = Math.min(c.endUs - 1, c.startUs + 1_000_000);
      const path = await call<string>('frame', { tUs, width: Math.round(source.width * k), height: Math.round(source.height * k) }).catch(
        () => null,
      );
      if (live() && path) setThumbs((all) => ({ ...all, [c.id]: `file://${path}` }));
    }
  });
  useEffect(() => {
    let live = true;
    draw(() => live);
    return () => {
      live = false;
    };
  }, [ids, hasProject]);

  const make = async () => {
    setMaking(true);
    try {
      const why = await makeReels();
      if (why) Alert.alert("Couldn't make the reels", why);
      else if (useReels.getState().made.length) router.replace('/reels-review');
    } catch (e) {
      Alert.alert("Couldn't make the reels", message(e));
    } finally {
      setMaking(false);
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

  const label = making
    ? (job?.phase ?? 'Making reels') + (job?.progress ? ` · ${Math.round(job.progress * 100)}%` : '')
    : picked.length === 1
      ? 'Make 1 reel'
      : picked.length > 1
        ? `Make ${picked.length} reels`
        : 'Make reels';
  const looks = [finish.captions && 'captioned', finish.zooms && 'zoomed', '9:16'].filter(Boolean).join(' · ');

  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <View style={styles.nav}>
        <GlassButton Icon={ChevronLeft} label="Back" onPress={() => router.back()} />
        <GlassButton
          Icon={ArrowDownWideNarrow}
          label={sort === 'time' ? 'Sort moments, now by time' : 'Sort moments, now by score'}
          onPress={chooseSort}
        />
      </View>
      <View style={styles.header}>
        <Text accessibilityRole="header" style={styles.title}>
          Moments
        </Text>
        {source && (
          <Text numberOfLines={1} style={styles.meta}>
            {source.name} · {time(source.durationUs)} · {found.length} found
          </Text>
        )}
      </View>
      <View style={styles.overview}>
        <View style={styles.strip} onLayout={(e) => setStripWidth(e.nativeEvent.layout.width)}>
          {stripWidth > 0 &&
            found.map((c) => {
              const width = Math.max(MARK, ((c.endUs - c.startUs) / durationUs) * stripWidth);
              const left = Math.min(stripWidth - width, (c.startUs / durationUs) * stripWidth);
              return (
                <View
                  key={c.id}
                  style={[styles.mark, { left, width, backgroundColor: c.status === 'picked' ? color.accent : '#ffffff40' }]}
                />
              );
            })}
        </View>
        <View style={styles.scale}>
          <Text style={styles.scaleLabel}>{time(0)}</Text>
          <Text style={styles.scaleLabel}>{time(durationUs)}</Text>
        </View>
      </View>
      <ScrollView style={styles.flex} contentContainerStyle={styles.list}>
        {list.map((c) => (
          <Moment key={c.id} c={c} thumb={thumbs[c.id]} disabled={making} />
        ))}
      </ScrollView>
      <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, 20) }]}>
        <View style={styles.summary}>
          <Text style={styles.chosen}>
            {picked.length} chosen · {time(pickedUs)} in total
          </Text>
          <Text numberOfLines={1} style={styles.looks}>
            {looks.charAt(0).toUpperCase() + looks.slice(1)}
          </Text>
        </View>
        <Button Icon={Clapperboard} label={label} disabled={making || picked.length === 0} onPress={make} />
      </View>
    </SafeAreaView>
  );
}

function Moment({ c, thumb, disabled }: { c: ReelCandidate; thumb?: string; disabled: boolean }) {
  const on = c.status === 'picked';
  const toggle = () => setPicked(c, !on).catch((e) => Alert.alert("Couldn't change the moment", message(e)));
  return (
    <Pressable
      accessibilityRole="checkbox"
      accessibilityState={{ checked: on, disabled }}
      accessibilityLabel={c.title}
      disabled={disabled}
      onPress={toggle}
      style={[styles.moment, on && styles.momentOn]}>
      <View style={styles.thumb}>
        {thumb && <Image source={{ uri: thumb }} style={StyleSheet.absoluteFill} resizeMode="cover" />}
        <View style={styles.chip}>
          <Text style={styles.chipLabel}>{time(c.durationUs)}</Text>
        </View>
      </View>
      <View style={styles.text}>
        <Text numberOfLines={1} style={styles.momentTitle}>
          {c.title}
        </Text>
        {c.why ? (
          <Text numberOfLines={1} style={styles.why}>
            {c.why}
          </Text>
        ) : null}
        <Text style={styles.at}>
          {time(c.startUs)} · {time(c.durationUs)}
        </Text>
      </View>
      <View style={styles.scoreCol}>
        <Text style={[styles.score, !on && styles.scoreOff]}>{Math.round(c.score * 100)}</Text>
        <View style={[styles.check, on ? styles.checkOn : styles.checkOff]}>{on && <Check size={14} color="#fff" strokeWidth={3} />}</View>
      </View>
    </Pressable>
  );
}

const tabular = { fontVariant: ['tabular-nums' as const] };

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  flex: { flex: 1 },
  nav: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', paddingTop: 4, paddingHorizontal: 16 },
  header: { gap: 4, paddingTop: 12, paddingHorizontal: 20, paddingBottom: 16 },
  title: { color: color.fg, fontFamily: font.bold, fontSize: 28, letterSpacing: -0.4 },
  meta: { color: color.muted, fontFamily: font.regular, fontSize: 14, ...tabular },
  overview: { gap: 6, paddingHorizontal: 20, paddingBottom: 12 },
  strip: { height: 24, borderRadius: 6, backgroundColor: color.well, overflow: 'hidden' },
  mark: { position: 'absolute', top: 4, height: 16, borderRadius: 3 },
  scale: { flexDirection: 'row', justifyContent: 'space-between' },
  scaleLabel: { color: color.subtle, fontFamily: font.medium, fontSize: 11, ...tabular },
  list: { gap: 8, paddingHorizontal: 16, paddingBottom: 12 },
  moment: { flexDirection: 'row', alignItems: 'center', gap: 12, padding: 8, borderRadius: 18, backgroundColor: color.panel },
  momentOn: { backgroundColor: '#2997ff14', borderWidth: 1, borderColor: '#2997ff59', padding: 7 },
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
  why: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  at: { color: color.subtle, fontFamily: font.medium, fontSize: 12, ...tabular },
  scoreCol: { gap: 8, paddingRight: 4, alignItems: 'center' },
  score: { color: color.fg, fontFamily: font.bold, fontSize: 17, ...tabular },
  scoreOff: { color: color.muted },
  check: { width: 24, height: 24, borderRadius: 12, alignItems: 'center', justifyContent: 'center' },
  checkOn: { backgroundColor: color.accentStrong },
  checkOff: { borderWidth: 1.5, borderColor: '#ffffff40' },
  footer: { gap: 10, paddingTop: 12, paddingHorizontal: 16, borderTopWidth: 1, borderTopColor: color.hairline, backgroundColor: color.bg },
  summary: { flexDirection: 'row', justifyContent: 'space-between', gap: 12, paddingHorizontal: 4 },
  chosen: { color: color.fg, fontFamily: font.medium, fontSize: 13, ...tabular },
  looks: { flexShrink: 1, color: color.muted, fontFamily: font.regular, fontSize: 13 },
});
