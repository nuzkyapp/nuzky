import { useFocusEffect, useRouter } from 'expo-router';
import { Captions, Compass, Film, HardDrive, Images, Info, ScanFace, Sparkles, WifiOff } from 'lucide-react-native';
import { useCallback, useState } from 'react';
import { Alert, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { showActionSheet } from '../../src/ActionSheet';
import { aiReady, loadStatus, providerName, useAi } from '../../src/ai';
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
  const ready = useAi(aiReady);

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
    showActionSheet({ options: [...labels, 'Cancel'], cancelButtonIndex: labels.length }, pick);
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

  const installed = modelReady(speech, settings.speechModel, settings.exactTiming);
  const modelValue = installed
    ? `${choiceLabel(settings.speechModel)} · ${megabytes(
        (speech?.models.find((m) => m.id === settings.speechModel)?.bytes ?? 0) +
          (settings.exactTiming ? (speech?.wordTiming.bytes ?? 0) : 0),
      )}`
    : 'Not downloaded';

  const askFaces = () =>
    cellular
      ? downloadVision(true)
      : Alert.alert('Download the face models?', `${megabytes(faces.total)}. Reframing uses them to keep faces in frame.`, [
          { text: 'Cancel', style: 'cancel' },
          { text: 'Download', isPreferred: true, onPress: () => downloadVision(cellular) },
        ]);

  const stopFaces = () =>
    Alert.alert('Stop downloading the face models?', 'The download continues where it stopped when you start it again.', [
      { text: 'Keep downloading', style: 'cancel' },
      { text: 'Stop', style: 'destructive', onPress: () => cancelVisionDownload() },
    ]);

  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <ScrollView contentInsetAdjustmentBehavior="never" contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 96 }]}>
        <View style={styles.titleRow}>
          <ScreenTitle large>Settings</ScreenTitle>
        </View>
        {!online && (
          <View style={styles.offline}>
            <WifiOff size={18} color={color.muted} />
            <Text style={styles.offlineText}>You're offline. AI and model downloads come back when you connect.</Text>
          </View>
        )}
        <Group title="AI">
          <Row
            Icon={Sparkles}
            label="AI for editing"
            value={!online ? 'Offline' : ready ? providerName(settings.aiModel) : 'Set up'}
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
            value={
              faces.ready ? megabytes(faces.total) : faces.running ? `${Math.round((100 * faces.done) / faces.total)} %` : 'Not downloaded'
            }
            disabled={!faces.ready && !faces.running && !online}
            onPress={faces.ready ? undefined : faces.running ? stopFaces : askFaces}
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
          <Row Icon={Info} label="Version" value={version.split('-')[0]} />
        </Group>
      </ScrollView>
      <VisionStopped />
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 4, paddingHorizontal: 16, gap: 20 },
  titleRow: { minHeight: 44, justifyContent: 'center', paddingHorizontal: 4 },
  offline: { flexDirection: 'row', gap: 12, alignItems: 'center', backgroundColor: color.well, borderRadius: 20, padding: 16 },
  offlineText: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
