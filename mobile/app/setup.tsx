import { useRouter } from 'expo-router';
import { Check, Play, Sparkles } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Alert, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { loadStatus, planReady, signIn, useAi } from '../src/ai';
import { DownloadProgress, DownloadStopped, describe, useSpeechDownload } from '../src/components/SpeechDownload';
import { call, message, openProject, useEngine } from '../src/engine';
import { choiceBytes, downloadSpeech, modelReady, refreshModels, useModels } from '../src/models';
import { setSettings, useOnline, useSettings } from '../src/settings';
import { color, font } from '../src/theme';
import { Button, megabytes } from '../src/ui';

export default function Setup() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const speech = useModels((s) => s.speech);
  const { speechModel, exactTiming } = useSettings();
  const { running } = useSpeechDownload();
  const { online, cellular } = useOnline();
  const [opening, setOpening] = useState(false);
  const [signingIn, setSigningIn] = useState(false);
  const ready = modelReady(speech, speechModel, exactTiming);
  const status = useAi((s) => s.status);
  const aiReady = planReady(status);

  useEffect(() => {
    refreshModels().catch(() => {});
    loadStatus().catch(() => {});
  }, []);

  const startSignIn = async () => {
    setSigningIn(true);
    const why = await signIn(status?.state === 'signedIn').catch((e) => message(e));
    setSigningIn(false);
    if (why) Alert.alert("Signing in didn't work", why);
  };

  const finish = () => {
    setSettings({ setUp: true });
    router.replace('/');
  };

  const sample = async () => {
    setOpening(true);
    try {
      const path = await call<string>('sampleProject');
      setSettings({ setUp: true });
      await openProject(path);
      router.replace('/');
      router.push('/editor');
    } catch (e) {
      useEngine.setState({ error: message(e) });
      setOpening(false);
    }
  };

  return (
    <View style={styles.screen}>
      <ScrollView contentContainerStyle={[styles.content, { paddingTop: insets.top + 24, paddingBottom: insets.bottom + 16 }]}>
        <View style={styles.header}>
          <Text style={styles.count}>{Number(ready) + Number(aiReady)} of 2 done</Text>
          <Text style={styles.title}>Get Nuzky ready</Text>
          <Text style={styles.intro}>Everything runs on your phone. Your videos never leave it.</Text>
        </View>
        <View style={styles.step}>
          <View style={styles.stepTop}>
            <View style={[styles.badge, ready && styles.badgeDone]}>
              {ready ? <Check size={15} color="#000" strokeWidth={3} /> : <Text style={styles.number}>1</Text>}
            </View>
            <View style={styles.stepText}>
              <Text style={styles.stepTitle}>Captions model</Text>
              <Text style={styles.stepDetail}>
                {describe(speechModel, exactTiming)} · {megabytes(choiceBytes(speech, speechModel, exactTiming))}
              </Text>
            </View>
            {!running && !ready && (
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Change the captions model"
                hitSlop={8}
                onPress={() => router.push({ pathname: '/captions-model', params: { from: 'Back' } })}>
                <Text style={styles.link}>Change</Text>
              </Pressable>
            )}
          </View>
          {running && <DownloadProgress />}
          {!running && !ready && (
            <Button
              kind="white"
              label={online ? 'Download' : 'Download when you are online'}
              disabled={!online}
              onPress={() => downloadSpeech(cellular)}
              style={styles.stepButton}
            />
          )}
        </View>
        <View style={styles.step}>
          <View style={styles.stepTop}>
            <View style={[styles.badge, aiReady && styles.badgeDone]}>
              {aiReady ? <Check size={15} color="#000" strokeWidth={3} /> : <Text style={styles.number}>2</Text>}
            </View>
            <View style={styles.stepText}>
              <Text style={styles.stepTitle}>AI for editing</Text>
              <Text style={styles.stepDetail}>
                {aiReady && status?.state === 'signedIn' && status.email ? status.email : 'Tell it what to cut in your own words'}
              </Text>
            </View>
          </View>
          {!aiReady && (
            <Button
              kind="white"
              Icon={Sparkles}
              label={online ? 'Continue with ChatGPT' : 'Sign in when you are online'}
              disabled={!online || signingIn}
              onPress={startSignIn}
              style={styles.stepButton}
            />
          )}
        </View>
        <View style={styles.spacer} />
        <View style={styles.footer}>
          <Button Icon={Play} label="Try the sample video" disabled={opening} onPress={sample} style={styles.footerButton} />
          <Pressable accessibilityRole="button" onPress={finish} style={styles.skip}>
            <Text style={styles.skipLabel}>{ready && aiReady ? 'Done' : 'Skip for now'}</Text>
          </Pressable>
        </View>
      </ScrollView>
      <DownloadStopped />
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { flexGrow: 1, paddingHorizontal: 20, gap: 22 },
  header: { gap: 8 },
  count: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  title: { color: color.fg, fontFamily: font.bold, fontSize: 28 },
  intro: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  step: { backgroundColor: color.panel, borderRadius: 14, padding: 14, gap: 12 },
  stepTop: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  badge: { width: 28, height: 28, borderRadius: 14, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  badgeDone: { backgroundColor: color.ok },
  number: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  stepText: { flex: 1, gap: 2 },
  stepTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  stepDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  stepButton: { height: 42, borderRadius: 12 },
  spacer: { flex: 1 },
  footer: { gap: 10, paddingBottom: 14 },
  footerButton: { borderRadius: 14 },
  skip: { height: 50, alignItems: 'center', justifyContent: 'center' },
  skipLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
});
