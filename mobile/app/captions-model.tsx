import { useLocalSearchParams, useRouter } from 'expo-router';
import { Check, ChevronLeft, Trash2 } from 'lucide-react-native';
import { useEffect } from 'react';
import { Alert, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { DownloadProgress, DownloadStopped, useSpeechDownload } from '../src/components/SpeechDownload';
import { call, message, useEngine } from '../src/engine';
import { SPEECH_CHOICES, choiceBytes, chooseSpeech, downloadSpeech, missingBytes, refreshModels, useModels } from '../src/models';
import { useOnline, useSettings } from '../src/settings';
import { color, font } from '../src/theme';
import { Button, GlassButton, Group, NavBar, Row, megabytes } from '../src/ui';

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

  const askRemove = (id: string, label: string, bytes: number) =>
    Alert.alert(`Remove ${label}?`, `This frees ${megabytes(bytes)}. Nuzky downloads it again when you need it.`, [
      { text: 'Cancel', style: 'cancel' },
      {
        text: 'Remove',
        style: 'destructive',
        onPress: () =>
          call('removeSpeechModel', { id })
            .then(refreshModels)
            .catch((e) => useEngine.setState({ error: message(e) })),
      },
    ]);

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        left={<GlassButton Icon={ChevronLeft} label={`Back to ${from ?? 'Settings'}`} onPress={() => router.back()} />}
        title="Captions model"
      />
      <ScrollView contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 120 }]}>
        <Group title="Model">
          {SPEECH_CHOICES.map((choice) => {
            const model = speech?.models.find((m) => m.id === choice.id);
            const on = choice.id === speechModel;
            const lacks = model?.needsGb && !model.installed ? `Needs a phone with ${model.needsGb} GB of memory` : null;
            const detail = lacks ?? (model?.installed ? `${choice.detail} · On this phone` : choice.detail);
            return (
              <View key={choice.id} style={[styles.choice, !!lacks && styles.off]}>
                <Pressable
                  accessibilityRole="radio"
                  accessibilityState={{ selected: on, disabled: running || !!lacks }}
                  accessibilityLabel={`${choice.label}, ${detail}`}
                  disabled={running}
                  onPress={() => (lacks ? useEngine.setState({ error: `${lacks}.` }) : chooseSpeech({ speechModel: choice.id }))}
                  style={styles.pick}>
                  <View style={[styles.radio, on && styles.radioOn]}>{on && <Check size={12} color={color.accent} strokeWidth={3} />}</View>
                  <View style={styles.choiceText}>
                    <Text style={styles.choiceLabel}>{choice.label}</Text>
                    <Text style={styles.choiceDetail}>{detail}</Text>
                  </View>
                  {model && <Text style={styles.size}>{megabytes(model.bytes)}</Text>}
                </Pressable>
                {model?.installed && (
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={`Remove ${choice.label}`}
                    disabled={running}
                    onPress={() => askRemove(choice.id, choice.label, model.bytes)}
                    style={styles.remove}>
                    <Trash2 size={18} color={color.muted} />
                  </Pressable>
                )}
              </View>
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
  content: { paddingTop: 8, paddingHorizontal: 20, gap: 20 },
  choice: { flexDirection: 'row', alignItems: 'center' },
  off: { opacity: 0.4 },
  pick: { flex: 1, minHeight: 60, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 16, paddingVertical: 8 },
  remove: { width: 48, height: 44, marginLeft: -12, alignItems: 'center', justifyContent: 'center' },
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
  choiceLabel: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  choiceDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  size: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  download: { backgroundColor: color.panel, borderRadius: 20, padding: 16, gap: 12 },
  downloadHead: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  downloadTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
});
