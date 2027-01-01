import { useLocalSearchParams, useRouter } from 'expo-router';
import { Check, ChevronLeft, Plus } from 'lucide-react-native';
import { useEffect } from 'react';
import { Alert, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { MAX_NAMES, RETIRED_MODEL, countedIn, experimentalNote, isExperimental, languageName } from '../../src/lib/transcript';
import { prompt } from '../src/ActionSheet';
import { DownloadProgress, DownloadStopped, useSpeechDownload } from '../src/components/SpeechDownload';
import { say, sayWhy } from '../src/Messages';
import { fail } from '../src/engine';
import {
  choiceBytes,
  choiceLabel,
  chooseLanguage,
  downloadSpeech,
  lacksMemory,
  missingBytes,
  noMemory,
  refreshModels,
  removeSpeech,
  useModels,
} from '../src/models';
import { chooseElevenLabs, pickModel, useOnlineLook } from '../src/onlineSpeech';
import { deleteName, loadNames, renameName, saveName, useNames } from '../src/names';
import { setSettings, useOnline, useSettings } from '../src/settings';
import { color, font } from '../src/theme';
import type { SpeechModels } from '../src/types';
import { Button, GlassButton, Group, NavBar, Row, megabytes } from '../src/ui';

type Model = SpeechModels['models'][number];

const askRemove = (label: string, model: Model) =>
  Alert.alert(`Remove the ${label} model?`, `It frees ${megabytes(model.kept)}. Nuzky downloads it again when you choose it.`, [
    { text: 'Cancel', style: 'cancel' },
    { text: 'Remove', style: 'destructive', onPress: () => removeSpeech(model.id) },
  ]);

/** Saves a name and says so when it was saved before: then only how it is spelled changes, as on the computer. */
async function addName(name: string) {
  const before = useNames.getState().names ?? [];
  const saved = await saveName(name);
  const had = before.find((n) => n.toLowerCase() === saved?.toLowerCase());
  if (had) say(had === saved ? `“${saved}” is already saved.` : `“${had}” is now spelled “${saved}”.`);
}

/** Asks for a name, the saved one `was` or a new one, which stays as it was when nothing is typed. */
function editName(was: string | null) {
  prompt(
    was === null ? 'Add a name' : 'Change the name',
    undefined,
    [
      { text: 'Cancel', style: 'cancel' },
      ...(was === null ? [] : [{ text: 'Delete', style: 'destructive' as const, onPress: () => deleteName(was) }]),
      {
        text: was === null ? 'Add' : 'Save',
        isPreferred: true,
        onPress: (typed?: string) => {
          const name = typed?.trim();
          if (name && name !== was) (was === null ? addName(name) : renameName(was, name)).catch(() => {});
        },
      },
    ],
    was ?? '',
  );
}

export default function CaptionsModel() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const { from } = useLocalSearchParams<{ from?: string }>();
  const speech = useModels((s) => s.speech);
  const names = useNames((s) => s.names);
  const { speechModel, speechLanguage, exactTiming } = useSettings();
  const { running } = useSpeechDownload();
  const { online, cellular } = useOnline();
  const missing = missingBytes(speech, speechModel, exactTiming);
  const timing = speech?.wordTiming;
  const look = useOnlineLook();
  const elsewhere = !!look?.on;
  const cannot = !elsewhere && noMemory(speech);
  const lacking = !elsewhere && lacksMemory(speech);

  useEffect(() => {
    refreshModels().catch(() => {});
    loadNames();
  }, []);

  /** How many words the model gets wrong in the spoken language, as Nuzky measured. */
  const accuracy = (model: Model) =>
    model.wordsWrong === null ? '' : `${Math.round(model.wordsWrong)}% of ${countedIn(speech?.language ?? speechLanguage)} wrong in ${languageName(speech?.language ?? speechLanguage)}`;
  const askName = () =>
    (names?.length ?? 0) >= MAX_NAMES
      ? sayWhy(`Nuzky keeps up to ${MAX_NAMES} names. Delete one you no longer say first.`)
      : editName(null);

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        left={<GlassButton Icon={ChevronLeft} label={`Back to ${from ?? 'Settings'}`} onPress={() => router.back()} />}
        title="Captions model"
      />
      <ScrollView contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 120 }]}>
        <Group>
          <Row label="Spoken language" value={languageName(speechLanguage)} disabled={running} onPress={() => chooseLanguage()} />
        </Group>
        {isExperimental(speechLanguage) && <Text style={styles.note}>{experimentalNote(speechLanguage)}</Text>}
        <Group title="Model">
          {(speech?.models ?? []).map((model) => {
            const choice = { id: model.id, label: choiceLabel(model.id) };
            const on = !elsewhere && choice.id === speechModel;
            const lacks = model.needsGb && !model.installed ? `Needs a phone with ${model.needsGb} GB of memory` : null;
            const detail = lacks ?? accuracy(model);
            const facts = [choice.id === speech?.recommended && !lacks && 'Recommended', model.installed && 'On this phone']
              .filter(Boolean)
              .join(' · ');
            const removable = model.kept > 0 && !on;
            return (
              <View key={choice.id} style={[styles.choice, !!lacks && styles.off]}>
                <Pressable
                  accessibilityRole="radio"
                  accessibilityState={{ selected: on, disabled: running || !!lacks }}
                  accessibilityLabel={[choice.label, detail, facts].filter(Boolean).join(', ')}
                  disabled={running}
                  onPress={() => (lacks ? sayWhy(`${lacks}.`) : pickModel(choice.id).catch(fail))}
                  style={styles.pick}>
                  <View style={[styles.radio, on && styles.radioOn]}>{on && <Check size={12} color={color.accent} strokeWidth={3} />}</View>
                  <View style={styles.choiceText}>
                    <Text style={styles.choiceLabel}>{choice.label}</Text>
                    {!!detail && <Text style={styles.choiceDetail}>{detail}</Text>}
                    {!!facts && <Text style={styles.choiceDetail}>{facts}</Text>}
                  </View>
                </Pressable>
                {removable ? (
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={`Remove the ${choice.label} model, ${megabytes(model.kept)}`}
                    accessibilityState={{ disabled: running }}
                    disabled={running}
                    hitSlop={14}
                    onPress={() => askRemove(choice.label, model)}>
                    <Text style={styles.remove}>Remove</Text>
                  </Pressable>
                ) : (
                  <Text style={styles.size}>{megabytes(model.bytes)}</Text>
                )}
              </View>
            );
          })}
          <View style={styles.choice}>
            <Pressable
              accessibilityRole="radio"
              accessibilityState={{ selected: elsewhere, disabled: running }}
              disabled={running}
              onPress={() => chooseElevenLabs()}
              style={styles.pick}>
              <View style={[styles.radio, elsewhere && styles.radioOn]}>{elsewhere && <Check size={12} color={color.accent} strokeWidth={3} />}</View>
              <View style={styles.choiceText}>
                <Text style={styles.choiceLabel}>ElevenLabs</Text>
                <Text style={styles.choiceDetail}>{look?.excellentIn ? '5% or fewer words wrong · Online' : 'Online'}</Text>
              </View>
            </Pressable>
            <Text style={styles.size}>$0.20 an hour</Text>
          </View>
        </Group>
        {!!lacking && <Text style={styles.cannot}>{lacking}</Text>}
        {!!speech?.retired && (
          <Group>
            <Row label="Delete old model files" detail="Nuzky no longer uses them" value={megabytes(speech.retired)} acts onPress={() => removeSpeech(RETIRED_MODEL)} />
          </Group>
        )}
        {!elsewhere && <Group title="Timing">
          <Row
            label="Exact word timing"
            detail={
              timing?.installed || (speechLanguage === 'auto' && speech?.timingInstalled)
                ? "Highlights each word as it's spoken · On this phone"
                : timing
                  ? `Highlights each word as it's spoken · +${megabytes(timing.bytes)}`
                  : speechLanguage === 'auto'
                    ? 'Downloads with the first video'
                    : `Not for ${languageName(speechLanguage)}`
            }
            disabled={running || (!timing && speechLanguage !== 'auto')}
            toggle={{
              value: exactTiming && (!!timing || speechLanguage === 'auto'),
              onChange: (value) => setSettings({ exactTiming: value }),
            }}
          />
        </Group>}
        {running && (
          <View style={styles.download}>
            <View style={styles.downloadHead}>
              <Text style={styles.downloadTitle}>Downloading</Text>
              <Text style={styles.size}>Total {megabytes(choiceBytes(speech, speechModel, exactTiming))}</Text>
            </View>
            <DownloadProgress />
          </View>
        )}
        {!running && !elsewhere && !cannot && missing > 0 && (
          <Button
            label={online ? `Download ${megabytes(missing)}` : 'Download when you are online'}
            disabled={!online}
            onPress={() => downloadSpeech(cellular)}
          />
        )}
        <Group title="Names">
          {[
            ...(names ?? []).map((name) => <Row key={name} label={name} onPress={() => editName(name)} />),
            <Row key="add" Icon={Plus} label="Add a name" onPress={askName} />,
          ]}
        </Group>
      </ScrollView>
      <DownloadStopped />
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, gap: 20 },
  choice: { minHeight: 60, flexDirection: 'row', alignItems: 'center', gap: 12, paddingRight: 16 },
  pick: { flex: 1, minHeight: 60, flexDirection: 'row', alignItems: 'center', gap: 12, paddingLeft: 16, paddingVertical: 8 },
  off: { opacity: 0.4 },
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
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 16, marginTop: -10 },
  cannot: { color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 20, paddingHorizontal: 16 },
  remove: { color: color.accent, fontFamily: font.medium, fontSize: 13 },
  download: { backgroundColor: color.panel, borderRadius: 20, padding: 16, gap: 12 },
  downloadHead: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  downloadTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
});
