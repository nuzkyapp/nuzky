import * as ImagePicker from 'expo-image-picker';
import { useFocusEffect, useRouter } from 'expo-router';
import { AudioLines, Captions, ChevronLeft, Clapperboard, Replace, ScanFace, Scissors, Sparkles, WifiOff } from 'lucide-react-native';
import { useCallback, useEffect, useState } from 'react';
import { ActivityIndicator, Alert, Image, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';

import { aiReady, loadModels, loadStatus, useAi } from './ai';
import { call, latestJob, message, useEngine } from './engine';
import { aspect } from '../app/(tabs)/index';
import { cancelFinding, chooseSource, findMoments, transcribe, useReels } from './reels';
import { useKeyboardHeight } from './phone';
import { useOnline, useSettings } from './settings';
import { color, font, time } from './theme';
import { Button, GlassButton, Group, NavBar, Progress, Row, ScreenTitle, Segmented, megabytes } from './ui';

export function ReelsPick({ bottom, onBack }: { bottom: number; onBack?: () => void }) {
  const router = useRouter();
  const { online } = useOnline();
  const keyboard = useKeyboardHeight();
  const source = useReels((s) => s.source);
  const { count, lengthS, finish, topic, phase } = useReels();
  const transcribing = useEngine((s) => (phase === 'transcribing' ? latestJob('transcribe')(s) : null));
  const status = useAi((s) => s.status);
  const models = useAi((s) => s.models);
  const model = useSettings((s) => s.aiModel);
  const [thumb, setThumb] = useState<string | null>(null);
  const [choosing, setChoosing] = useState(false);
  const claude = useAi((s) => s.claude);
  const ready = aiReady({ status, claude });
  const hasModels = models !== null;

  useFocusEffect(
    useCallback(() => {
      loadStatus().catch(() => {});
    }, []),
  );
  useEffect(() => {
    if (ready && online && !hasModels) loadModels();
  }, [ready, online, hasModels]);
  useEffect(() => {
    setThumb(null);
    if (!source) return;
    const k = 640 / Math.max(source.width, source.height);
    call<string>('projectFrame', {
      path: source.path,
      tUs: Math.round(source.durationUs / 3),
      width: Math.round(source.width * k),
      height: Math.round(source.height * k),
    })
      .then((path) => setThumb(`file://${path}`))
      .catch(() => {});
  }, [source]);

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
      await chooseSource(asset.uri, asset.fileName ?? asset.uri.split('/').pop() ?? 'Video.mov');
    } catch (e) {
      if (message(e)) Alert.alert("Couldn't open the video", message(e));
      return;
    } finally {
      setChoosing(false);
    }
    run(transcribe, "Couldn't transcribe the video");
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

  const find = async () => {
    const found = await run(findMoments, 'No moments found');
    if (found && useEngine.getState().snapshot?.project.reelCandidates?.length) router.push('/reels-moments');
  };

  const busy = phase !== 'idle';
  const percent = transcribing?.progress ?? 0;
  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      {onBack && <NavBar left={<GlassButton Icon={ChevronLeft} label="Back" onPress={onBack} />} title="Reels from a video" />}
      <ScrollView
        contentInsetAdjustmentBehavior="never"
        contentContainerStyle={[styles.content, onBack && styles.underBar]}
        keyboardShouldPersistTaps="handled">
        {!onBack && (
          <View style={styles.titleRow}>
            <ScreenTitle large>Reels</ScreenTitle>
          </View>
        )}
        <View style={styles.block}>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={source ? 'Change the video' : 'Choose a long video'}
            disabled={busy || choosing}
            onPress={choose}
            style={styles.thumb}>
            {thumb && <Image source={{ uri: thumb }} style={StyleSheet.absoluteFill} resizeMode="cover" />}
            {choosing ? (
              <ActivityIndicator color={color.fg} style={styles.center} />
            ) : source ? (
              <View style={styles.thumbRow}>
                <View style={styles.pill}>
                  <Text style={styles.pillLabel}>{time(source.durationUs)}</Text>
                </View>
                <View style={styles.pill}>
                  <Replace size={13} color="#fff" />
                  <Text style={styles.pillLabel}>Change</Text>
                </View>
              </View>
            ) : (
              <View style={styles.center}>
                <Clapperboard size={22} color={color.muted} />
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
                {source.width} × {source.height} · {aspect(source)} · {megabytes(source.bytes)}
              </Text>
            </View>
          )}
          {busy && (
            <View style={styles.job}>
              <View style={styles.jobRow}>
                <AudioLines size={16} color={color.accent} />
                <Text style={styles.jobLabel}>Transcribing and finding moments</Text>
                {phase === 'transcribing' ? (
                  <Text style={styles.percent}>{Math.round(percent * 100)}%</Text>
                ) : (
                  <ActivityIndicator size="small" color={color.accent} />
                )}
              </View>
              <View style={styles.jobRow}>
                {phase === 'transcribing' ? <Progress value={percent} /> : <View style={styles.flex} />}
                <Pressable accessibilityRole="button" hitSlop={8} onPress={() => cancelFinding().catch(() => {})}>
                  <Text style={styles.cancel}>Cancel</Text>
                </Pressable>
              </View>
            </View>
          )}
        </View>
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
          </Group>
          <Group>
            {(
              [
                ['clean', 'Remove pauses', Scissors],
                ['captions', 'Captions', Captions],
                ['zooms', 'Auto zoom on face', ScanFace],
              ] as const
            ).map(([key, label, Icon]) => (
              <Row
                key={key}
                Icon={Icon}
                label={label}
                toggle={{ value: finish[key], onChange: (on) => useReels.setState({ finish: { ...finish, [key]: on } }) }}
              />
            ))}
          </Group>
          <View style={styles.topic}>
            <Sparkles size={16} color={color.muted} />
            <TextInput
              value={topic}
              onChangeText={(text) => useReels.setState({ topic: text })}
              placeholder="What should the reels be about?"
              placeholderTextColor={color.muted}
              style={styles.topicInput}
            />
          </View>
        </View>
      </ScrollView>
      <View style={[styles.footer, { paddingBottom: keyboard ? keyboard + 12 : bottom }]}>
        {!online && (
          <View style={styles.offline}>
            <WifiOff size={18} color={color.muted} />
            <Text style={styles.offlineText}>Finding moments needs the internet.</Text>
          </View>
        )}
        {status && !ready ? (
          <>
            <Text style={styles.signInText}>AI finds the moments, with Claude or ChatGPT.</Text>
            <Button Icon={Sparkles} label="Set up AI" disabled={!online} onPress={() => router.push('/ai-picker')} />
          </>
        ) : (
          <Button
            label={source ? 'Find moments' : 'Choose a video'}
            disabled={busy || choosing || (!!source && (!online || !model))}
            onPress={source ? find : choose}
            style={busy ? styles.half : null}
          />
        )}
      </View>
    </SafeAreaView>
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
  choiceRow: { paddingRight: 8 },
  topic: {
    height: 52,
    borderRadius: 20,
    backgroundColor: color.panel,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    paddingHorizontal: 16,
  },
  topicInput: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 15 },
  footer: { paddingTop: 12, paddingHorizontal: 20, gap: 10, backgroundColor: color.bg, borderTopWidth: 1, borderColor: color.hairline },
  half: { opacity: 0.5 },
  offline: { flexDirection: 'row', gap: 12, alignItems: 'center', backgroundColor: color.well, borderRadius: 14, padding: 12 },
  offlineText: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  signInText: { color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
});
