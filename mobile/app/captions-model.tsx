import { useLocalSearchParams, useRouter } from 'expo-router';
import { Check } from 'lucide-react-native';
import { useEffect } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { DownloadProgress, DownloadStopped, useSpeechDownload } from '../src/components/SpeechDownload';
import { SPEECH_CHOICES, choiceBytes, chooseSpeech, downloadSpeech, missingBytes, refreshModels, useModels } from '../src/models';
import { useOnline, useSettings } from '../src/settings';
import { color, font } from '../src/theme';
import { BackLink, Button, Group, Row, ScreenTitle, megabytes } from '../src/ui';

export default function CaptionsModel() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const { from } = useLocalSearchParams<{ from?: string }>();
  const speech = useModels((s) => s.speech);
  const { speechModel, exactTiming } = useSettings();
  const { running } = useSpeechDownload();
  const { online, cellular } = useOnline();
  const missing = missingBytes(speech, speechModel, exactTiming);

  useEffect(() => {
    refreshModels().catch(() => {});
  }, []);

  return (
    <View style={styles.screen}>
      <ScrollView contentContainerStyle={[styles.content, { paddingTop: insets.top + 8, paddingBottom: insets.bottom + 120 }]}>
        <BackLink label={from ?? 'Settings'} onPress={() => router.back()} />
        <ScreenTitle>Captions model</ScreenTitle>
        <Group title="Model" dividers={false}>
          {SPEECH_CHOICES.map((choice) => {
            const model = speech?.models.find((m) => m.id === choice.id);
            const on = choice.id === speechModel;
            return (
              <Pressable
                key={choice.id}
                accessibilityRole="radio"
                accessibilityState={{ selected: on, disabled: running }}
                accessibilityLabel={`${choice.label}, ${choice.detail}`}
                disabled={running}
                onPress={() => chooseSpeech({ speechModel: choice.id })}>
                <View style={styles.choice}>
                  <View style={[styles.radio, on && styles.radioOn]}>{on && <Check size={12} color={color.accent} strokeWidth={3} />}</View>
                  <View style={styles.choiceText}>
                    <Text style={styles.choiceLabel}>{choice.label}</Text>
                    <Text style={styles.choiceDetail}>{model?.installed ? `${choice.detail} · On this phone` : choice.detail}</Text>
                  </View>
                  {model && <Text style={styles.size}>{megabytes(model.bytes)}</Text>}
                </View>
              </Pressable>
            );
          })}
        </Group>
        <Group title="Timing">
          <Row
            label="Exact word timing"
            detail={`Highlights each word as it's spoken · +${megabytes(speech?.wordTiming.bytes ?? 0)}`}
            disabled={running}
            toggle={{ value: exactTiming, onChange: (value) => chooseSpeech({ exactTiming: value }) }}
          />
        </Group>
        {running && (
          <View style={styles.download}>
            <View style={styles.downloadHead}>
              <Text style={styles.downloadTitle}>Downloading</Text>
              <Text style={styles.size}>Total {megabytes(choiceBytes(speech, speechModel, exactTiming))}</Text>
            </View>
            <DownloadProgress />
          </View>
        )}
        {!running && missing > 0 && (
          <Button
            label={online ? `Download ${megabytes(missing)}` : 'Download when you are online'}
            disabled={!online}
            onPress={() => downloadSpeech(cellular)}
          />
        )}
      </ScrollView>
      <DownloadStopped />
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingHorizontal: 16, gap: 20 },
  choice: { minHeight: 56, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 14, paddingVertical: 8 },
  radio: {
    width: 22,
    height: 22,
    borderRadius: 11,
    borderWidth: 1.5,
    borderColor: color.muted,
    alignItems: 'center',
    justifyContent: 'center',
  },
  radioOn: { borderColor: color.accent },
  choiceText: { flex: 1, gap: 2 },
  choiceLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  choiceDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  size: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  download: { backgroundColor: color.panel, borderRadius: 14, padding: 14, gap: 12 },
  downloadHead: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  downloadTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
});
