import { useRouter } from 'expo-router';
import { Check, Play, Square } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { ActivityIndicator, Keyboard, Platform, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { soundStart } from '../../src/lib/soundPlace';
import type { VoiceInfo } from '../../src/lib/types';
import { say } from '../src/Messages';
import { stopSound } from '../src/editor/panels/Sound';
import { KeyboardRoom } from '../src/editor/parts';
import { useLock } from '../src/editor/state';
import { about, loadElevenLabs, loadVoices, useElevenLabs } from '../src/elevenlabs';
import { call, message, sessionEpoch, startJob, useEngine, waitJob } from '../src/engine';
import { useKeyboardHeight } from '../src/phone';
import { color, font, timecode } from '../src/theme';
import { Button, Segmented, SheetHeader } from '../src/ui';

const language = (voice: VoiceInfo) => voice.speaks.split(' (')[0];

/** A voice of the user's ElevenLabs account reads their text onto the timeline. */
export default function ReadAloud() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const lock = useLock();
  // The sheet itself moves as the keyboard comes, so what is left under it cannot be measured on iOS.
  const keyboard = useKeyboardHeight();
  const project = useEngine((s) => s.snapshot?.project);
  const tUs = useEngine((s) => s.transport.tUs);
  const { account, voices, voice } = useElevenLabs();
  const [text, setText] = useState(project?.script ?? '');
  const [shown, setShown] = useState('English');
  const [captions, setCaptions] = useState(true);
  const [loading, setLoading] = useState(true);
  const [work, setWork] = useState<{ id: string; adds: boolean } | null>(null);
  const [playing, setPlaying] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    loadElevenLabs();
    loadVoices()
      .catch((e) => setError(message(e)))
      .finally(() => setLoading(false));
    return () => {
      here.current = false;
      stopSound();
    };
  }, []);
  // Connected on the sheet over this one.
  const connected = !!account;
  useEffect(() => {
    if (connected) loadVoices().catch((e) => setError(message(e)));
  }, [connected]);
  if (!project) return null;

  const listed = voices.filter((v) => language(v) === shown);
  const said = text.trim();
  const price = account && said ? about(([...said].length / 1000) * account.prices.speechThousandCharacters) : null;
  const why = !said ? 'Write what the voice should say first' : !voice ? 'Pick a voice first' : null;

  const read = async (adds: boolean) => {
    Keyboard.dismiss();
    setError(null);
    try {
      const args = { text: said, voice, captions, epoch: sessionEpoch(), startUs: soundStart(project, Math.round(tUs)) };
      const id = await startJob(adds ? 'readAloud' : 'hearSpeech', args);
      setWork({ id, adds });
      const { error, cancelled, result } = await waitJob(id);
      setWork(null);
      if (cancelled) return;
      if (error) throw new Error(error);
      if (adds) {
        say(`Speech added at ${timecode(result.startUs, false)}`);
        if (here.current) router.dismissTo('/editor');
      } else if (here.current) {
        const job = await startJob('playSound', { path: result });
        setPlaying(job);
        await waitJob(job);
        setPlaying((now) => (now === job ? null : now));
      }
    } catch (e) {
      setWork(null);
      setError(message(e));
    }
  };

  return (
    <View collapsable={false} style={styles.sheet}>
      <SheetHeader title="Read aloud" grabber={false} onClose={() => router.back()} />
      <ScrollView keyboardShouldPersistTaps="handled" keyboardDismissMode="on-drag" contentContainerStyle={styles.content}>
        <TextInput
          multiline
          value={text}
          onChangeText={(next) => {
            setText(next);
            setError(null);
          }}
          editable={!work}
          placeholder="Paste or write what the voice should say"
          placeholderTextColor={color.muted}
          accessibilityLabel="Text to read aloud"
          selectionColor={color.accent}
          style={styles.words}
        />
        {account === null ? (
          <>
            <Text style={styles.body}>Voices that sound like a person, on your ElevenLabs account, which it charges for them.</Text>
            <Button label="Connect ElevenLabs" onPress={() => router.push('/elevenlabs')} />
          </>
        ) : (
          <>
            <Segmented
              fill
              label="Language"
              value={shown}
              onChange={setShown}
              options={[
                { value: 'English', label: 'English' },
                { value: 'Czech', label: 'Czech' },
              ]}
            />
            <Text style={styles.body}>Your text is sent to ElevenLabs.</Text>
            {loading && voices.length === 0 && <ActivityIndicator color={color.accent} />}
            <View accessibilityRole="radiogroup" style={styles.voices}>
              {listed.map((v) => (
                <Pressable
                  key={v.id}
                  accessibilityRole="radio"
                  accessibilityState={{ checked: v.id === voice }}
                  onPress={() => {
                    Keyboard.dismiss();
                    useElevenLabs.setState({ voice: v.id });
                  }}
                  style={[styles.voice, v.id === voice && styles.voiceOn]}>
                  <Text numberOfLines={1} style={styles.name}>
                    {v.name}
                  </Text>
                  <Text style={styles.body}>{v.sounds}</Text>
                  {v.id === voice && <Check size={16} color={color.accent} />}
                </Pressable>
              ))}
            </View>
          </>
        )}
      </ScrollView>
      {account && (
        <View style={[styles.footer, { paddingBottom: keyboard > 0 && Platform.OS === 'ios' ? keyboard + 12 : Math.max(insets.bottom, 16) }]}>
          {error && (
            <Text accessibilityRole="alert" style={styles.error}>
              {error}
            </Text>
          )}
          <Pressable accessibilityRole="checkbox" accessibilityState={{ checked: captions }} hitSlop={8} onPress={() => setCaptions(!captions)} style={styles.captions}>
            <View style={[styles.box, captions && styles.boxOn]}>{captions && <Check size={14} color="#fff" strokeWidth={3} />}</View>
            <Text style={styles.name}>Add captions</Text>
          </Pressable>
          <Text style={styles.body}>
            Starts at {timecode(tUs, false)}.{price ? ` ${price}, charged once.` : ''}
          </Text>
          {work ? (
            <Button Icon={Square} kind="raised" label={work.adds ? 'Reading aloud. Stop' : 'Reading. Stop'} onPress={() => call('cancel', { id: work.id }).catch(() => {})} />
          ) : (
            <View style={styles.buttons}>
              <Button
                Icon={playing ? Square : Play}
                kind="raised"
                label={playing ? 'Stop' : 'Listen'}
                reason={why}
                onPress={() => (playing ? (stopSound(), setPlaying(null)) : read(false))}
              />
              <Button label="Add to timeline" reason={lock ?? why} onPress={() => read(true)} style={styles.add} />
            </View>
          )}
          {Platform.OS === 'android' && <KeyboardRoom />}
        </View>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  sheet: { flex: 1 },
  content: { paddingHorizontal: 16, paddingBottom: 16, gap: 12 },
  words: {
    minHeight: 120,
    maxHeight: 220,
    padding: 14,
    borderRadius: 16,
    backgroundColor: color.raised,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 16,
    lineHeight: 23,
    textAlignVertical: 'top',
  },
  body: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, fontVariant: ['tabular-nums'] },
  voices: { gap: 4 },
  voice: { flexDirection: 'row', alignItems: 'center', gap: 10, minHeight: 48, paddingHorizontal: 14, borderRadius: 12, backgroundColor: color.raised },
  voiceOn: { backgroundColor: '#2997ff33' },
  name: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  footer: { paddingHorizontal: 16, paddingTop: 12, gap: 10, borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: color.hairline },
  captions: { flexDirection: 'row', alignItems: 'center', gap: 10, minHeight: 32 },
  box: { width: 22, height: 22, borderRadius: 6, borderWidth: 1.5, borderColor: color.muted, alignItems: 'center', justifyContent: 'center' },
  boxOn: { backgroundColor: color.accentStrong, borderColor: color.accentStrong },
  buttons: { flexDirection: 'row', gap: 10 },
  add: { flex: 1 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
