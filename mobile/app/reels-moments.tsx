import { useFocusEffect, useRouter } from 'expo-router';
import { Check, ChevronLeft } from 'lucide-react-native';
import { useCallback, useEffect, useEffectEvent, useState } from 'react';
import { Alert, Image, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { call, latestJob, message, useEngine } from '../src/engine';
import { makeReels, moments, openSource, setPicked, useReels } from '../src/reels';
import { color, font, time } from '../src/theme';
import type { ReelCandidate } from '../../src/lib/types';
import { Button } from '../src/ui';

const BARS = 24;

/** The moments ChatGPT found in the long video: check the ones to make into reels. */
export default function ReelsMoments() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const source = useReels((s) => s.source);
  const project = useEngine((s) => (s.snapshot?.path === source?.path ? s.snapshot?.project : null));
  const job = useEngine(latestJob('reels'));
  const [speech, setSpeech] = useState<number[]>([]);
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  const [making, setMaking] = useState(false);
  const list = moments(project?.reelCandidates);
  const picked = list.filter((c) => c.status === 'picked');
  const durationUs = source?.durationUs ?? 1;
  const hasProject = project !== null;

  useFocusEffect(
    useCallback(() => {
      openSource().catch((e) => useEngine.setState({ error: message(e) }));
    }, []),
  );

  useEffect(() => {
    if (!hasProject) return;
    call<{ words: { startUs: number; endUs: number }[] }>('transcript', { pauseUs: 300_000 })
      .then(({ words }) => {
        const heard = new Array(BARS).fill(0);
        for (const w of words) heard[Math.min(BARS - 1, Math.floor((w.startUs / durationUs) * BARS))] += w.endUs - w.startUs;
        setSpeech(heard.map((us) => Math.min(1, us / (durationUs / BARS))));
      })
      .catch(() => {});
  }, [hasProject, durationUs]);

  const ids = list.map((c) => c.id).join();
  const draw = useEffectEvent(async (live: () => boolean) => {
    if (!project || !source) return;
    const k = 192 / Math.max(source.width, source.height);
    for (const c of list) {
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

  const label = making
    ? (job?.phase ?? 'Making reels') + (job?.progress ? ` · ${Math.round(job.progress * 100)}%` : '')
    : picked.length === 1
      ? 'Make 1 reel'
      : picked.length > 1
        ? `Make ${picked.length} reels`
        : 'Make reels';

  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <View style={styles.header}>
        <Pressable accessibilityRole="button" accessibilityLabel="Back" onPress={() => router.back()} style={styles.round}>
          <ChevronLeft size={20} color={color.fg} />
        </Pressable>
        <View style={styles.titles}>
          <Text style={styles.title}>{list.length === 1 ? '1 moment found' : `${list.length} moments found`}</Text>
          {source && (
            <Text numberOfLines={1} style={styles.meta}>
              {source.name} · {time(source.durationUs)}
            </Text>
          )}
        </View>
      </View>
      <View style={styles.content}>
        <View style={styles.overview}>
          <View style={styles.strip}>
            {speech.map((level, i) => {
              const height = Math.round(level * 12);
              return <View key={i} style={[styles.bar, { left: `${((i + 0.5) / BARS) * 100}%`, height, top: 14 - height / 2 }]} />;
            })}
            {list.map((c) => (
              <View
                key={c.id}
                style={[
                  styles.mark,
                  { left: `${(c.startUs / durationUs) * 97}%` },
                  { backgroundColor: c.status === 'picked' ? color.accent : '#ffffff40' },
                ]}
              />
            ))}
          </View>
          <View style={styles.scale}>
            {[0, 0.25, 0.5, 0.75, 1].map((f) => (
              <Text key={f} style={styles.scaleLabel}>
                {time(durationUs * f)}
              </Text>
            ))}
          </View>
        </View>
        <ScrollView contentContainerStyle={styles.list}>
          {list.map((c) => (
            <Moment key={c.id} c={c} thumb={thumbs[c.id]} disabled={making} />
          ))}
        </ScrollView>
      </View>
      <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, 16) + 14 }]}>
        <Button label={label} disabled={making || picked.length === 0} onPress={make} />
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
      style={[styles.moment, !on && styles.momentOff]}>
      <View style={[styles.momentThumb, !on && styles.half]}>
        {thumb && <Image source={{ uri: thumb }} style={StyleSheet.absoluteFill} resizeMode="cover" />}
      </View>
      <View style={styles.momentText}>
        <Text style={[styles.hook, !on && styles.hookOff]}>{c.title}</Text>
        <Text style={styles.time}>
          {time(c.startUs)}–{time(c.endUs)} · {Math.round(c.durationUs / 1e6)} s
        </Text>
        {c.hook ? <Text style={styles.quote}>"{c.hook}"</Text> : null}
      </View>
      <View style={[styles.check, on ? styles.checkOn : styles.checkOff]}>{on && <Check size={14} color="#fff" />}</View>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  header: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingTop: 4, paddingHorizontal: 16, paddingBottom: 8 },
  round: { width: 36, height: 36, borderRadius: 18, backgroundColor: color.panel, alignItems: 'center', justifyContent: 'center' },
  titles: { flex: 1, gap: 1 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  meta: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  content: { flex: 1, gap: 16, paddingTop: 8, paddingHorizontal: 16 },
  overview: { gap: 6 },
  strip: { height: 28, borderRadius: 6, backgroundColor: color.well, overflow: 'hidden' },
  bar: { position: 'absolute', width: 2, borderRadius: 1, backgroundColor: '#ffffff1a' },
  mark: { position: 'absolute', top: 0, bottom: 0, width: 10, borderRadius: 2 },
  scale: { flexDirection: 'row', justifyContent: 'space-between' },
  scaleLabel: { color: color.muted, fontFamily: font.regular, fontSize: 10 },
  list: { gap: 8, paddingBottom: 12 },
  moment: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    backgroundColor: color.panel,
    borderRadius: 12,
    paddingVertical: 8,
    paddingLeft: 8,
    paddingRight: 10,
  },
  momentOff: { backgroundColor: color.well },
  momentThumb: { width: 54, height: 96, borderRadius: 8, overflow: 'hidden', backgroundColor: color.raised },
  half: { opacity: 0.5 },
  momentText: { flex: 1, gap: 4 },
  hook: { color: color.fg, fontFamily: font.semibold, fontSize: 14, lineHeight: 17.5 },
  hookOff: { color: color.muted },
  time: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  quote: { color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 15.6, fontStyle: 'italic' },
  check: { width: 22, height: 22, borderRadius: 11, alignItems: 'center', justifyContent: 'center' },
  checkOn: { backgroundColor: color.accentStrong },
  checkOff: { borderWidth: 1.5, borderColor: '#ffffff40' },
  footer: { paddingTop: 10, paddingHorizontal: 16, borderTopWidth: 1, borderTopColor: '#ffffff12', backgroundColor: color.bg },
});
