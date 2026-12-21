import { useRouter } from 'expo-router';
import { Pause, Play, SlidersHorizontal, X } from 'lucide-react-native';
import { useEffect, useEffectEvent, useState } from 'react';
import { Alert, FlatList, Image, PixelRatio, Pressable, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { Preview, call, latestJob, message, openProject, useEngine } from '../src/engine';
import { exportReels, useReels, type Reel } from '../src/reels';
import { color, font, time } from '../src/theme';
import { Glass } from '../src/Glass';
import { Button, GlassButton, NavBar } from '../src/ui';
import { stopWork } from '../src/work';

const STRIP = 7;

/** Draws a picture of a reel's project, which does not have to be open. */
const still = (reel: Reel, tUs: number, width: number, height: number) =>
  call<string>('projectFrame', { path: reel.path, tUs: Math.round(tUs), width: width & ~1, height: height & ~1 }).then(
    (p) => `file://${p}`,
  );

export default function ReelsReview() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const window = useWindowDimensions();
  const reels = useReels((s) => s.made);
  const playing = useEngine((s) => s.transport.playing);
  const openPath = useEngine((s) => s.snapshot?.path);
  const [index, setIndex] = useState(0);
  const [area, setArea] = useState(0);
  const [stills, setStills] = useState<Record<string, string>>({});
  const [strip, setStrip] = useState<Record<string, string[]>>({});
  const [live, setLive] = useState<string | null>(null);
  const [exporting, setExporting] = useState(false);
  const batch = useEngine(latestJob('exportReels'));
  const reel = reels[index];
  const cardH = Math.max(0, Math.min(area - 56, ((window.width * 262) / 390) * (16 / 9)));
  const cardW = Math.round((cardH * 9) / 16);

  const drawStills = useEffectEvent(async (alive: () => boolean) => {
    for (const r of reels) {
      if (stills[r.path]) continue;
      const path = await still(r, Math.min(1_500_000, r.durationUs / 2), 540, 960).catch(() => null);
      if (alive() && path) setStills((all) => ({ ...all, [r.path]: path }));
    }
  });
  useEffect(() => {
    let alive = true;
    drawStills(() => alive);
    return () => {
      alive = false;
    };
  }, [reels]);

  const drawStrip = useEffectEvent(() => {
    if (!reel || strip[reel.path]) return;
    const times = Array.from({ length: STRIP }, (_, i) => ((i + 0.5) / STRIP) * reel.durationUs);
    Promise.all(times.map((t) => still(reel, t, 104, 88)))
      .then((paths) => setStrip((all) => ({ ...all, [reel.path]: paths })))
      .catch(() => {});
  });
  useEffect(() => drawStrip(), [reel?.path]);

  const show = (i: number) => {
    if (i === index) return;
    if (live) call('pause').catch(() => {});
    setLive(null);
    setIndex(i);
  };

  const togglePlay = async () => {
    if (!reel) return;
    try {
      if (live === reel.path) return void (await call(playing ? 'pause' : 'play'));
      if (openPath !== reel.path) await openProject(reel.path);
      setLive(reel.path);
      await call('seek', { tUs: 0 });
      await call('play');
    } catch (e) {
      if (message(e)) Alert.alert("Couldn't play the reel", message(e));
    }
  };

  const exportSome = async (some: Reel[]) => {
    if (live) await call('pause').catch(() => {});
    setLive(null);
    setExporting(true);
    const why = await exportReels(some).catch((e) => message(e));
    setExporting(false);
    if (why) Alert.alert("Couldn't export", why);
  };

  const editInEditor = async () => {
    if (!reel) return;
    try {
      if (live) await call('pause').catch(() => {});
      setLive(null);
      if (openPath !== reel.path) await openProject(reel.path);
      router.push('/editor');
    } catch (e) {
      if (message(e)) Alert.alert("Couldn't open the reel", message(e));
    }
  };

  if (!reel) return <View style={styles.screen} />;
  const running = batch && !batch.done ? batch : null;
  const busy = exporting || !!running;
  const progress = running && [running.phase, `${Math.round((running.progress ?? 0) * 100)}%`].filter(Boolean).join(' · ');
  const exportLabel = progress ?? (exporting ? 'Saving' : 'Export');

  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <NavBar
        left={<GlassButton Icon={X} label="Close" onPress={() => router.back()} />}
        title={`Reel ${index + 1} of ${reels.length}`}
        subtitle={`${reel.title} · ${time(reel.durationUs)}`}
        right={
          <Glass radius={22} style={busy && !running && styles.dim}>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={running ? 'Stop the export' : 'Export all'}
              accessibilityState={{ disabled: busy && !running }}
              disabled={busy && !running}
              onPress={() => (running ? stopWork(running) : exportSome(reels))}
              style={styles.exportAll}>
              <Text style={styles.exportAllLabel}>{running ? 'Stop' : 'Export all'}</Text>
            </Pressable>
          </Glass>
        }
      />
      <View style={styles.carousel} onLayout={(e) => setArea(e.nativeEvent.layout.height)}>
        {cardW > 0 && (
          <FlatList
            horizontal
            data={reels}
            keyExtractor={(r) => r.path}
            extraData={[index, live, playing, stills, busy]}
            showsHorizontalScrollIndicator={false}
            snapToInterval={cardW}
            decelerationRate="fast"
            disableIntervalMomentum
            contentContainerStyle={{ paddingHorizontal: (window.width - cardW) / 2, alignItems: 'center' }}
            onMomentumScrollEnd={(e) => show(Math.round(e.nativeEvent.contentOffset.x / cardW))}
            renderItem={({ item, index: i }) => {
              const current = i === index;
              return (
                <View style={{ width: cardW, height: cardH, transform: [{ scale: current ? 1 : 0.9 }], opacity: current ? 1 : 0.35 }}>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={`Play ${item.title}`}
                    disabled={!current || busy}
                    onPress={togglePlay}
                    style={styles.card}>
                    {stills[item.path] && <Image source={{ uri: stills[item.path] }} style={StyleSheet.absoluteFill} />}
                    {current && live === item.path && (
                      <Preview
                        style={StyleSheet.absoluteFill}
                        onLayout={(e) => {
                          const pixels = PixelRatio.get();
                          const { width, height } = e.nativeEvent.layout;
                          call('view', { width: Math.round(width * pixels), height: Math.round(height * pixels) }).catch(() => {});
                        }}
                      />
                    )}
                    {current && (
                      <View style={styles.playPill}>
                        {live === item.path && playing ? <Pause size={18} color="#fff" fill="#fff" /> : <Play size={18} color="#fff" />}
                      </View>
                    )}
                  </Pressable>
                </View>
              );
            }}
          />
        )}
      </View>
      <View style={styles.dots}>
        {reels.map((r, i) => (
          <View key={r.path} style={[styles.dot, i === index && styles.dotOn]} />
        ))}
      </View>
      <View style={styles.trim}>
        <View style={styles.strip}>
          {(strip[reel.path] ?? []).map((uri, i) => (
            <Image key={i} source={{ uri }} style={styles.stripFrame} />
          ))}
          <View style={styles.window} />
        </View>
        <View style={styles.trimLabels}>
          <Text style={styles.trimLabel}>Start {time(reel.startUs, true)}</Text>
          <Text style={styles.trimLabel}>End {time(reel.endUs, true)}</Text>
        </View>
      </View>
      <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, 16) + 14 }]}>
        <Button kind="raised" Icon={SlidersHorizontal} label="Edit in editor" disabled={busy} onPress={editInEditor} style={styles.flex} />
        <Button label={exportLabel} disabled={busy} onPress={() => exportSome([reel])} style={styles.flex} />
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  flex: { flex: 1 },
  dim: { opacity: 0.4 },
  exportAll: { height: 44, paddingHorizontal: 16, justifyContent: 'center' },
  exportAllLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  carousel: { flex: 1, justifyContent: 'center' },
  card: { flex: 1, borderRadius: 24, overflow: 'hidden', backgroundColor: color.panel },
  playPill: {
    position: 'absolute',
    top: 12,
    right: 12,
    width: 44,
    height: 44,
    borderRadius: 22,
    backgroundColor: '#000000a0',
    borderWidth: 1,
    borderColor: color.rim,
    alignItems: 'center',
    justifyContent: 'center',
  },
  dots: { flexDirection: 'row', gap: 6, justifyContent: 'center', paddingTop: 4, paddingBottom: 12 },
  dot: { width: 6, height: 6, borderRadius: 3, backgroundColor: '#ffffff40' },
  dotOn: { width: 18, backgroundColor: color.fg },
  trim: { gap: 6, paddingHorizontal: 16 },
  strip: { height: 44, borderRadius: 8, overflow: 'hidden', backgroundColor: color.video, flexDirection: 'row' },
  stripFrame: { flex: 1, height: 44, opacity: 0.7 },
  window: {
    position: 'absolute',
    top: 0,
    left: 0,
    right: 0,
    bottom: 0,
    borderRadius: 6,
    borderColor: '#ffd60a',
    borderTopWidth: 2,
    borderBottomWidth: 2,
    borderLeftWidth: 10,
    borderRightWidth: 10,
  },
  trimLabels: { flexDirection: 'row', justifyContent: 'space-between' },
  trimLabel: { color: color.muted, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
  footer: { flexDirection: 'row', gap: 10, paddingTop: 16, paddingHorizontal: 16 },
});
