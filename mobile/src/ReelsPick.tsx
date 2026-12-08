import * as ImagePicker from 'expo-image-picker';
import { useFocusEffect, useRouter } from 'expo-router';
import { AudioLines, Captions, ChevronLeft, Clapperboard, Replace, ScanFace, Scissors, Sparkles, WifiOff } from 'lucide-react-native';
import { useCallback, useEffect, useState } from 'react';
import { ActivityIndicator, Alert, Image, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';

import { loadModels, loadStatus, planReady, signIn, useAi } from './ai';
import { call, latestJob, message, useEngine } from './engine';
import { aspect } from '../app/(tabs)/index';
import { cancelFinding, chooseSource, findMoments, openSource, transcribe, useReels } from './reels';
import { useOnline, useSettings } from './settings';
import { color, font, time } from './theme';
import { Button, Progress, Segmented, Toggle, megabytes } from './ui';

/** Reels from a video: the long video, its analysis and the reel settings, from the Reels tab or from Home. */
export function ReelsPick({ bottom, onBack }: { bottom: number; onBack?: () => void }) {
  const router = useRouter();
  const { online } = useOnline();
  const source = useReels((s) => s.source);
  const { count, lengthS, finish, topic, phase } = useReels();
  const transcribing = useEngine((s) => (phase === 'transcribing' ? latestJob('transcribe')(s) : null));
  const status = useAi((s) => s.status);
  const models = useAi((s) => s.models);
  const model = useSettings((s) => s.aiModel);
  const [thumb, setThumb] = useState<string | null>(null);
  const [choosing, setChoosing] = useState(false);
  const [signingIn, setSigningIn] = useState(false);
  const ready = planReady(status);
  const hasModels = models !== null;

  useFocusEffect(
    useCallback(() => {
      loadStatus().catch(() => {});
      openSource().catch((e) => useEngine.setState({ error: message(e) }));
    }, []),
  );
  useEffect(() => {
    if (ready && online && !hasModels) loadModels();
  }, [ready, online, hasModels]);
  useEffect(() => {
    setThumb(null);
    if (!source) return;
    const k = 640 / Math.max(source.width, source.height);
    openSource()
      .then(() =>
        call<string>('frame', {
          tUs: Math.round(source.durationUs / 3),
          width: Math.round(source.width * k),
          height: Math.round(source.height * k),
        }),
      )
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
      return Alert.alert("Couldn't open the video", message(e));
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
      else Alert.alert(failed, message(e));
      return false;
    }
  };

  const find = async () => {
    const found = await run(findMoments, 'No moments found');
    if (found && useEngine.getState().snapshot?.project.reelCandidates?.length) router.push('/reels-moments');
  };

  const startSignIn = async () => {
    setSigningIn(true);
    const why = await signIn(status?.state === 'signedIn').catch((e) => String(e));
    setSigningIn(false);
    if (why) Alert.alert("Signing in didn't work", why);
  };

  const busy = phase !== 'idle';
  const percent = transcribing?.progress ?? 0;
  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <View style={styles.header}>
        {onBack && (
          <Pressable accessibilityRole="button" accessibilityLabel="Back" onPress={onBack} style={styles.round}>
            <ChevronLeft size={20} color={color.fg} />
          </Pressable>
        )}
        <Text style={styles.title}>Reels from a video</Text>
      </View>
      <ScrollView contentContainerStyle={styles.content} keyboardShouldPersistTaps="handled">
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
                  <Replace size={13} color={color.fg} />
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
          <View style={styles.settingRow}>
            <Text style={styles.settingLabel}>Reels</Text>
            <Segmented
              label="Reels"
              value={count}
              options={[3, 4, 5, 6].map((n) => ({ value: n, label: String(n) }))}
              onChange={(n) => useReels.setState({ count: n })}
            />
          </View>
          <View style={styles.settingRow}>
            <Text style={styles.settingLabel}>Length</Text>
            <Segmented
              label="Length"
              value={lengthS}
              options={[15, 30, 60].map((s) => ({ value: s, label: `${s} s` }))}
              onChange={(s) => useReels.setState({ lengthS: s })}
            />
          </View>
          <View style={styles.toggles}>
            {(
              [
                ['clean', 'Remove pauses', Scissors],
                ['captions', 'Captions', Captions],
                ['zooms', 'Auto zoom on face', ScanFace],
              ] as const
            ).map(([key, label, Icon], i) => (
              <View key={key} style={[styles.toggleRow, i < 2 && styles.line]}>
                <Icon size={18} color={color.muted} />
                <Text style={styles.toggleLabel}>{label}</Text>
                <Toggle
                  label={label}
                  value={finish[key]}
                  onColor={color.accentStrong}
                  onChange={(on) => useReels.setState({ finish: { ...finish, [key]: on } })}
                />
              </View>
            ))}
          </View>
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
      <View style={[styles.footer, { paddingBottom: bottom }]}>
        {!online && (
          <View style={styles.offline}>
            <WifiOff size={18} color={color.muted} />
            <Text style={styles.offlineText}>Finding moments needs the internet.</Text>
          </View>
        )}
        {status && !ready ? (
          <>
            <Text style={styles.signInText}>
              {status.state === 'signedIn'
                ? "ChatGPT hasn't allowed Nuzky to use your plan yet. Sign in again and allow it."
                : 'Finding moments runs on your ChatGPT plan. Sign in to use it.'}
            </Text>
            <Button kind="white" Icon={Sparkles} label="Continue with ChatGPT" disabled={signingIn || !online} onPress={startSignIn} />
          </>
        ) : (
          <Button
            label="Find moments"
            disabled={!source || busy || !online || !model}
            onPress={find}
            style={!source || busy ? styles.half : null}
          />
        )}
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  flex: { flex: 1 },
  header: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingTop: 4, paddingHorizontal: 16, paddingBottom: 8, minHeight: 48 },
  round: { width: 36, height: 36, borderRadius: 18, backgroundColor: color.panel, alignItems: 'center', justifyContent: 'center' },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  content: { gap: 20, paddingTop: 8, paddingHorizontal: 16, paddingBottom: 12 },
  block: { gap: 12 },
  thumb: { height: 160, borderRadius: 16, overflow: 'hidden', backgroundColor: color.panel, justifyContent: 'flex-end', padding: 10 },
  center: { position: 'absolute', top: 0, left: 0, right: 0, bottom: 0, alignItems: 'center', justifyContent: 'center', gap: 8 },
  chooseLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  thumbRow: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  pill: {
    height: 26,
    borderRadius: 13,
    paddingHorizontal: 10,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: '#1c1c20b8',
    borderWidth: 1,
    borderColor: '#ffffff1f',
  },
  pillLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  meta: { gap: 2 },
  sourceTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  sourceInfo: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  job: { backgroundColor: color.panel, borderRadius: 12, paddingVertical: 12, paddingHorizontal: 14, gap: 10 },
  jobRow: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  jobLabel: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 13 },
  percent: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  cancel: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  settings: { gap: 12 },
  settingRow: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  settingLabel: { color: color.fg, fontFamily: font.regular, fontSize: 14 },
  toggles: { backgroundColor: color.panel, borderRadius: 12, paddingHorizontal: 14 },
  toggleRow: { height: 46, flexDirection: 'row', alignItems: 'center', gap: 12 },
  line: { borderBottomWidth: 1, borderBottomColor: '#ffffff12' },
  toggleLabel: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  topic: {
    height: 48,
    borderRadius: 12,
    backgroundColor: color.well,
    borderWidth: 1,
    borderColor: '#ffffff14',
    flexDirection: 'row',
    alignItems: 'center',
    gap: 10,
    paddingHorizontal: 14,
  },
  topicInput: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  footer: { paddingTop: 8, paddingHorizontal: 16, gap: 12 },
  half: { opacity: 0.5 },
  offline: { flexDirection: 'row', gap: 12, alignItems: 'center', backgroundColor: color.well, borderRadius: 12, padding: 12 },
  offlineText: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  signInText: { color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
});
