import { useFocusEffect, useRouter } from 'expo-router';
import {
  AtSign,
  AudioLines,
  Bug,
  Captions,
  Clapperboard,
  Film,
  Newspaper,
  HardDrive,
  Images,
  Info,
  Lightbulb,
  Mail,
  Scale,
  ScanFace,
  Scissors,
  Shield,
  Sparkles,
  SwatchBook,
  WifiOff,
} from 'lucide-react-native';
import { useCallback, useState } from 'react';
import { Alert, Linking, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { showActionSheet } from '../../src/ActionSheet';
import { aiReady, loadStatus, providerName, useAi } from '../../src/ai';
import { AccountRow } from '../../src/components/SignIn';
import { VisionStopped, useVisionDownload } from '../../src/components/VisionDownload';
import { loadElevenLabs, useElevenLabs } from '../../src/elevenlabs';
import { call, fail, result, useEngine } from '../../src/engine';
import { amount } from '../../src/errors';
import {
  cancelVisionDownload,
  choiceBytes,
  choiceLabel,
  downloadVision,
  modelReady,
  refreshModels,
  refreshVision,
  useModels,
} from '../../src/models';
import { startIntro } from '../../src/intro';
import { useOnlineLook } from '../../src/onlineSpeech';
import { setSettings, useOnline, useSettings } from '../../src/settings';
import type { StorageUsage } from '../../src/types';
import { color, font } from '../../src/theme';
import { Group, Row, ScreenTitle, megabytes } from '../../src/ui';
import { useUnread } from '../../src/whatsNew';
import { RESOLUTIONS } from '../../../src/lib/exportOptions';
import { ELEVENLABS } from '../../../src/lib/onlineWords';
import type { StyleSettings } from '../../../src/lib/types';

const QUALITIES = [{ id: null, label: 'As in project' }, ...RESOLUTIONS];
const quality = (side: number | null) => QUALITIES.find((q) => q.id === side)?.label;
/** The address on nuzky.app/privacy. */
const SUPPORT = 'mailto:tomades1@gmail.com?subject=Nuzky';

export default function Settings() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const settings = useSettings();
  const speech = useModels((s) => s.speech);
  const { online, cellular } = useOnline();
  const faces = useVisionDownload();
  const [usage, setUsage] = useState<StorageUsage | null>(null);
  const [learns, setLearns] = useState<boolean | null>(null);
  const version = useEngine((s) => s.version);
  const visit = (url: string) => Linking.openURL(url).catch(fail);
  const feedback = (kind: 'idea' | 'message') =>
    call<{ url: string }>('feedback', { kind })
      .then(({ url }) => visit(url))
      .catch(fail);
  const learn = (learnFromEdits: boolean) =>
    call<StyleSettings>('setStyleSettings', { settings: { learnFromEdits } })
      .then((saved) => setLearns(saved.learnFromEdits))
      .catch(fail);
  const ready = useAi(aiReady);
  const labs = useElevenLabs((s) => s.account);
  const unread = useUnread();

  useFocusEffect(
    useCallback(() => {
      loadStatus().catch(() => {});
      loadElevenLabs();
      refreshModels().catch(() => {});
      refreshVision().catch(() => {});
      result<StorageUsage>('storageUsage')
        .then(setUsage)
        .catch(() => {});
      call<StyleSettings>('styleSettings')
        .then((settings) => setLearns(settings.learnFromEdits))
        .catch(() => {});
    }, []),
  );

  const chooseQuality = () => {
    const labels = QUALITIES.map((q) => q.label);
    // A remembered preset has a resolution of its own, which would win over the one chosen here.
    const pick = (i: number) => {
      const exportOptions = { ...useSettings.getState().exportOptions, preset: null };
      if (i < QUALITIES.length) setSettings({ exportResolution: QUALITIES[i].id, exportOptions });
    };
    showActionSheet({ options: [...labels, 'Cancel'], cancelButtonIndex: labels.length }, pick);
  };

  const elsewhere = useOnlineLook()?.on;
  const installed = modelReady(speech, settings.speechModel, settings.exactTiming);
  const modelValue = elsewhere ? choiceLabel(ELEVENLABS) : installed
    ? `${choiceLabel(settings.speechModel)} · ${megabytes(choiceBytes(speech, settings.speechModel, settings.exactTiming))}`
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
          <ScreenTitle>Settings</ScreenTitle>
        </View>
        {!online && (
          <View style={styles.offline}>
            <WifiOff size={18} color={color.muted} />
            <Text style={styles.offlineText}>You're offline. AI and model downloads come back when you connect.</Text>
          </View>
        )}
        <Group>
          <AccountRow />
        </Group>
        <Group title="AI">
          <Row
            Icon={Sparkles}
            label="AI for editing"
            value={!online ? 'Offline' : ready ? providerName(settings.aiModel) : 'Set up'}
            disabled={!online}
            onPress={() => router.push('/ai-picker')}
          />
          <Row
            Icon={AudioLines}
            label="ElevenLabs"
            value={!online ? 'Offline' : labs ? 'Connected' : labs === null ? 'Set up' : ''}
            disabled={!online}
            onPress={() => router.push('/elevenlabs')}
          />
          <Row
            Icon={SwatchBook}
            label="Learn from my edits"
            disabled={learns === null}
            toggle={{ value: learns ?? true, onChange: learn }}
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
              faces.ready ? megabytes(faces.total) : faces.running ? `${Math.round((100 * faces.done) / faces.total)}%` : 'Not downloaded'
            }
            disabled={!faces.ready && !faces.running && !online}
            onPress={faces.ready ? undefined : faces.running ? stopFaces : askFaces}
          />
          <Row
            Icon={HardDrive}
            label="Storage"
            value={usage ? amount(usage.projects + usage.trash + usage.models + usage.cache) : ''}
            onPress={() => router.push('/storage')}
          />
        </Group>
        <Group title="Export">
          <Row Icon={Film} label="Default quality" value={quality(settings.exportResolution)} onPress={chooseQuality} />
          <Row
            Icon={Images}
            label="Save to album"
            toggle={{ value: settings.saveToAlbum, onChange: (saveToAlbum) => setSettings({ saveToAlbum }) }}
          />
        </Group>
        <Group title="Help">
          <Row Icon={Clapperboard} label="Play the intro again" onPress={() => startIntro(router)} />
          <Row Icon={Scissors} label="Run setup again" onPress={() => router.push({ pathname: '/welcome', params: { again: '1' } })} />
          <Row Icon={Bug} label="Report a bug" onPress={() => router.push('/report')} />
          <Row Icon={Lightbulb} label="Share an idea" onPress={() => feedback('idea')} />
          <Row Icon={Mail} label="Write an email" onPress={() => visit(SUPPORT)} />
          <Row Icon={AtSign} label="Message me on X" onPress={() => feedback('message')} />
        </Group>
        <Group title="About">
          <Row Icon={Shield} label="Privacy" onPress={() => router.push('/privacy')} />
          <Row Icon={Scale} label="Licences" onPress={() => router.push('/licences')} />
          <Row Icon={Newspaper} label="What's new" value={unread ? 'New' : undefined} onPress={() => router.push('/whats-new')} />
          <Row Icon={Info} label="Version" value={version} />
        </Group>
      </ScrollView>
      <VisionStopped bottom={Math.max(insets.bottom, 16) + 62 + 12} />
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 4, paddingHorizontal: 20, gap: 20 },
  titleRow: { minHeight: 44, justifyContent: 'center' },
  offline: { flexDirection: 'row', gap: 12, alignItems: 'center', backgroundColor: color.well, borderRadius: 20, padding: 16 },
  offlineText: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
