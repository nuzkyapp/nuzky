import { useFocusEffect, useRouter } from 'expo-router';
import { Captions, ChevronRight, Compass, Film, HardDrive, Images, Info, ScanFace, Sparkles, WifiOff } from 'lucide-react-native';
import { useCallback, useState } from 'react';
import { ActionSheetIOS, Alert, Platform, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { loadStatus, signIn, signOut, signedIn, useAi } from '../../src/ai';
import { VisionStopped, useVisionDownload } from '../../src/components/VisionDownload';
import { call, message, openProject, useEngine } from '../../src/engine';
import { cancelVisionDownload, choiceLabel, downloadVision, modelReady, refreshModels, refreshVision, useModels } from '../../src/models';
import { setSettings, useOnline, useSettings } from '../../src/settings';
import { color, font } from '../../src/theme';
import { Group, Row, ScreenTitle, megabytes } from '../../src/ui';

const QUALITIES = [720, 1080, 2160];
const quality = (side: number) => (side === 2160 ? '4K' : `${side}p`);

export default function Settings() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const settings = useSettings();
  const speech = useModels((s) => s.speech);
  const { online, cellular } = useOnline();
  const faces = useVisionDownload();
  const [cache, setCache] = useState<number | null>(null);
  const version = useEngine((s) => s.version);

  const tour = () =>
    call<string>('sampleProject')
      .then(openProject)
      .then(() => router.push('/editor'))
      .catch((e) => useEngine.setState({ error: message(e) }));
  const status = useAi((s) => s.status);
  const [signingIn, setSigningIn] = useState(false);

  useFocusEffect(
    useCallback(() => {
      loadStatus().catch(() => {});
      refreshModels().catch(() => {});
      refreshVision().catch(() => {});
      call<number>('cacheSize')
        .then(setCache)
        .catch(() => {});
    }, []),
  );

  const chooseQuality = () => {
    const labels = QUALITIES.map(quality);
    const pick = (i: number) => i < QUALITIES.length && setSettings({ exportResolution: QUALITIES[i] });
    if (Platform.OS === 'ios')
      ActionSheetIOS.showActionSheetWithOptions({ options: [...labels, 'Cancel'], cancelButtonIndex: labels.length }, pick);
    else
      Alert.alert('Default quality', undefined, [
        ...labels.map((text, i) => ({ text, onPress: () => pick(i) })),
        { text: 'Cancel', style: 'cancel' },
      ]);
  };

  const clearCache = () =>
    Alert.alert('Clear the cache?', 'Nuzky makes it again from your videos when it needs it. Your projects and videos stay.', [
      { text: 'Cancel', style: 'cancel' },
      {
        text: 'Clear',
        style: 'destructive',
        onPress: () =>
          call('clearCache')
            .then(() => call<number>('cacheSize').then(setCache))
            .catch((e) => Alert.alert('Could not clear the cache', String(e))),
      },
    ]);

  const startSignIn = async (anotherAccount = false) => {
    setSigningIn(true);
    const why = await signIn(anotherAccount).catch((e) => message(e));
    setSigningIn(false);
    if (why) Alert.alert("Signing in didn't work", why);
  };

  const account = () => {
    if (!signedIn(status)) return startSignIn();
    const out = () => signOut().catch((e) => Alert.alert("Couldn't sign out", message(e)));
    const options = online ? ['Use another account', 'Sign out', 'Cancel'] : ['Sign out', 'Cancel'];
    const pick = (i: number) => (options[i] === 'Sign out' ? out() : options[i] === 'Use another account' ? startSignIn(true) : null);
    if (Platform.OS === 'ios')
      ActionSheetIOS.showActionSheetWithOptions(
        {
          options,
          cancelButtonIndex: options.length - 1,
          destructiveButtonIndex: options.indexOf('Sign out'),
          title: status?.email ?? 'ChatGPT',
        },
        pick,
      );
    else
      Alert.alert(
        'ChatGPT',
        status?.email ?? undefined,
        options.map((text, i) => ({ text, onPress: () => pick(i) })),
      );
  };

  const accountTitle = status?.state === 'signedIn' ? (status.email ?? 'ChatGPT') : 'Sign in with ChatGPT';
  const accountDetail =
    status?.state === 'signedIn'
      ? status.plan
        ? 'AI uses your ChatGPT plan'
        : "ChatGPT hasn't allowed Nuzky to use your plan"
      : status?.notice === 'ended'
        ? 'Your sign-in ended. Sign in again.'
        : 'AI edits on your ChatGPT plan';
  const canSignIn = signedIn(status) || online;

  const installed = modelReady(speech, settings.speechModel, settings.exactTiming);
  const modelValue = installed
    ? `${choiceLabel(settings.speechModel)} · ${megabytes(
        (speech?.models.find((m) => m.id === settings.speechModel)?.bytes ?? 0) +
          (settings.exactTiming ? (speech?.wordTiming.bytes ?? 0) : 0),
      )}`
    : 'Download';

  const stopFaces = () =>
    Alert.alert('Stop downloading the face models?', 'The download continues where it stopped when you start it again.', [
      { text: 'Keep downloading', style: 'cancel' },
      { text: 'Stop', style: 'destructive', onPress: () => cancelVisionDownload() },
    ]);

  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <ScrollView
        contentInsetAdjustmentBehavior="never"
        contentContainerStyle={[styles.content, { paddingTop: 8, paddingBottom: insets.bottom + 96 }]}>
        <ScreenTitle>Settings</ScreenTitle>
        {!online && (
          <View style={styles.offline}>
            <WifiOff size={18} color={color.muted} />
            <Text style={styles.offlineText}>You're offline. AI and model downloads come back when you connect.</Text>
          </View>
        )}
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={accountTitle}
          disabled={!canSignIn || signingIn}
          onPress={account}
          style={[styles.account, !canSignIn && styles.dim]}>
          <View style={styles.avatar}>
            {status?.state === 'signedIn' && status.email ? (
              <Text style={styles.avatarLetter}>{status.email[0].toUpperCase()}</Text>
            ) : (
              <Sparkles size={18} color="#fff" />
            )}
          </View>
          <View style={styles.accountText}>
            <Text style={styles.accountTitle}>{accountTitle}</Text>
            <Text style={styles.accountDetail}>{accountDetail}</Text>
          </View>
          <ChevronRight size={14} color="#6e6e75" />
        </Pressable>
        <Group title="AI">
          <Row
            Icon={Sparkles}
            label="AI for editing"
            value={!online ? 'Offline' : signedIn(status) ? 'ChatGPT' : 'Sign in'}
            disabled={!online}
            onPress={() => router.push('/ai-picker')}
          />
        </Group>
        <Group title="On this phone">
          <Row
            Icon={Captions}
            label="Captions model"
            value={modelValue}
            disabled={!installed && !online}
            onPress={() => router.push({ pathname: '/captions-model', params: { from: 'Settings' } })}
          />
          <Row
            Icon={ScanFace}
            label="Face models"
            value={faces.ready ? megabytes(faces.total) : faces.running ? `${Math.round((100 * faces.done) / faces.total)} %` : 'Download'}
            disabled={!faces.ready && !faces.running && !online}
            onPress={faces.ready ? undefined : faces.running ? stopFaces : () => downloadVision(cellular)}
          />
          <Row Icon={HardDrive} label="Cache" value={cache === null ? '' : megabytes(cache)} onPress={clearCache} />
        </Group>
        <Group title="Export">
          <Row Icon={Film} label="Default quality" value={quality(settings.exportResolution)} onPress={chooseQuality} />
          <Row
            Icon={Images}
            label="Save to album"
            toggle={{ value: settings.saveToAlbum, onChange: (saveToAlbum) => setSettings({ saveToAlbum }) }}
          />
        </Group>
        <Group>
          <Row Icon={Compass} label="Take the tour" onPress={tour} />
          <Row Icon={Info} label="Version" value={version} />
        </Group>
      </ScrollView>
      <VisionStopped />
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingHorizontal: 16, gap: 20 },
  offline: { flexDirection: 'row', gap: 12, alignItems: 'center', backgroundColor: color.panel, borderRadius: 14, padding: 14 },
  account: { flexDirection: 'row', alignItems: 'center', gap: 12, padding: 14, borderRadius: 14, backgroundColor: color.panel },
  avatar: { width: 40, height: 40, borderRadius: 20, backgroundColor: '#10a37f', alignItems: 'center', justifyContent: 'center' },
  avatarLetter: { color: '#fff', fontFamily: font.bold, fontSize: 17 },
  accountText: { flex: 1, gap: 2 },
  accountTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
  accountDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  dim: { opacity: 0.35 },
  offlineText: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
