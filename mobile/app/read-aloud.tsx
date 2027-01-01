import { useLocalSearchParams, useRouter } from 'expo-router';
import { Check, ChevronDown, Ellipsis, Play, Square } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { ActivityIndicator, Keyboard, Platform, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { inLanguage, languagesOf, voicesIn } from '../../src/lib/languages';
import { soundStart } from '../../src/lib/soundPlace';
import type { VoiceInfo } from '../../src/lib/types';
import { LanguageMenu, yours } from '../src/LanguageMenu';
import { say } from '../src/Messages';
import { stopSound } from '../src/editor/panels/Sound';
import { KeyboardRoom } from '../src/editor/parts';
import { useLock } from '../src/editor/state';
import { about, loadElevenLabs, loadVoices, useElevenLabs } from '../src/elevenlabs';
import { call, fail, message, sessionEpoch, startJob, useEngine, waitJob } from '../src/engine';
import { confirmCellular } from '../src/models';
import { useKeyboardHeight } from '../src/phone';
import { onCellular, useSettings } from '../src/settings';
import { spokenClip } from '../src/speechClip';
import { color, field, font, timecode } from '../src/theme';
import { Button, Progress, SheetHeader, megabytes } from '../src/ui';
import { bytesOf, downloadVoice, loadPhoneVoices, pickVoice, useVoice, useVoiceDownload, useVoices, voiceMenu } from '../src/voices';

const SAMPLE = 'voice:';
const SPEECH = 'speech';
/** No voice of the language shown is picked yet. */
const NO_VOICE = 'none';

/** An accent such as US, where one is known. */
const accent = (v: VoiceInfo) => v.speaks.match(/\((.+)\)/)?.[1];

/** A voice reads a text onto the timeline, or the speech of `clip` again with other words or another voice. */
export default function ReadAloud() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const { clip: clipId } = useLocalSearchParams<{ clip?: string }>();
  const lock = useLock();
  // The sheet itself moves as the keyboard comes, so what is left under it cannot be measured on iOS.
  const keyboard = useKeyboardHeight();
  const project = useEngine((s) => s.snapshot?.project);
  const tUs = useEngine((s) => s.transport.tUs);
  const account = useElevenLabs((s) => s.account);
  const { voices, voice: last } = useVoice();
  const here = useVoices((s) => s.here);
  const failed = useVoices((s) => s.failed);
  const spoken = project && clipId ? spokenClip(project, clipId) : null;
  const gone = !!clipId && !spoken;
  const [text, setText] = useState(spoken?.speech.text ?? project?.script ?? '');
  const [picked, setPicked] = useState(spoken?.speech.voice ?? null);
  const used = useSettings((s) => s.languages);
  const [chosen, setChosen] = useState<string | null>(null);
  const [captions, setCaptions] = useState(true);
  const [loading, setLoading] = useState(true);
  const [playing, setPlaying] = useState<{ id: string; what: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const shows = useRef(true);
  const asked = picked ? voices.find((v) => v.id === picked) : undefined;
  // The voice of speech made elsewhere may not be here; another one is the person's to pick.
  const voice = asked ?? (picked ? null : last);
  const getting = useVoiceDownload(voice?.id);
  /** What reads now, also when this sheet was closed meanwhile and opened again. */
  const reading = useEngine((s) => Object.values(s.jobs).findLast((j) => !j.done && (j.kind === 'speech' || j.kind === 'reading')));
  useEffect(() => {
    if (gone && router.canGoBack()) router.back();
  }, [gone, router]);
  const listening = useRef<string | null>(null);
  useEffect(() => {
    shows.current = true;
    void loadPhoneVoices();
    loadElevenLabs();
    return () => {
      shows.current = false;
      stopSound();
      // Nobody would hear it any more.
      if (listening.current) call('cancel', { id: listening.current }).catch(() => {});
    };
  }, []);
  // Also once it is connected on the sheet over this one.
  const connected = !!account;
  useEffect(() => {
    if (!connected) return;
    loadVoices()
      .catch((e) => setError(message(e)))
      .finally(() => setLoading(false));
  }, [connected]);
  if (!project) return null;

  const languages = languagesOf(voices);
  const shown = chosen ?? voice?.language ?? yours(languages, used).yours[0]?.[0] ?? 'en';
  const shownName = languages.find(([code]) => code === shown)?.[1];
  const listed = voicesIn(voices, shown);
  const light = listed.filter((v) => !v.elevenlabs);
  const online = listed.filter((v) => v.elevenlabs);
  const pick = (id: string) => {
    Keyboard.dismiss();
    setError(null);
    setPicked(null);
    pickVoice(id);
  };
  const speakIn = (code: string) => {
    setChosen(code);
    setError(null);
    if (voice?.elevenlabs) pick(inLanguage(voice.id, code));
    else if (voice && voice.language !== code) {
      const other = voicesIn(voices, code).find((v) => !v.elevenlabs && v.downloadMb === 0);
      if (other) pick(other.id);
      else setPicked(NO_VOICE);
    }
  };
  const said = text.trim();
  const price = account && voice?.elevenlabs && said ? about(([...said].length / 1000) * account.prices.speechThousandCharacters) : null;
  const same = !!spoken && said === spoken.speech.text.trim() && voice?.id === spoken.speech.voice;
  const lost = !!spoken && picked === spoken.speech.voice && !asked && here !== null && (account === null || (connected && !loading));
  const why = !said ? 'Write what the voice should say first.' : !voice ? 'Pick a voice first.' : (voice.notHere ?? null);
  const mustDownload = !!voice?.optional && voice.downloadMb > 0;
  const size = voice && voice.downloadMb > 0 ? megabytes(bytesOf(voice)) : null;

  const cost = price ? `${price}, charged once.` : size && !mustDownload ? `The first time downloads ${size}.` : null;

  const play = async (what: string, method: string, args: object) => {
    const id = await startJob(method, args);
    setPlaying({ id, what });
    const { error, cancelled } = await waitJob(id);
    setPlaying((now) => (now?.id === id ? null : now));
    if (error && !cancelled) throw new Error(error);
  };
  const stop = () => {
    stopSound();
    setPlaying(null);
  };
  const sample = (v: VoiceInfo) => {
    if (playing?.what === SAMPLE + v.id) return stop();
    setError(null);
    play(SAMPLE + v.id, 'voiceSample', { voice: v.id }).catch((e) => shows.current && setError(message(e)));
  };

  const read = async (adds: boolean) => {
    if (!voice) return;
    Keyboard.dismiss();
    setError(null);
    stop();
    try {
      if (!voice.elevenlabs && voice.downloadMb > 0 && (await onCellular()) && !(await confirmCellular(bytesOf(voice)))) return;
      const place = spoken ? { instead: spoken.clip.id } : { startUs: soundStart(project, Math.round(tUs)) };
      // Speech read again keeps the captions it has, and gets none it did not have.
      const wanted = { text: said, voice: voice.id, captions: captions && !spoken };
      const id = await startJob(adds ? 'readAloud' : 'hearSpeech', { ...wanted, epoch: sessionEpoch(), ...place });
      // What ElevenLabs reads is paid for, so it is read to its end and kept.
      if (!adds && !voice.elevenlabs) listening.current = id;
      const { error, cancelled, result } = await waitJob(id);
      listening.current = null;
      if (voice.downloadMb > 0) void loadPhoneVoices();
      if (cancelled) return;
      if (error) throw new Error(error);
      if (adds) {
        say(spoken ? 'The speech is changed.' : `Speech added at ${timecode(result.startUs, false)}`);
        if (shows.current) router.dismissTo('/editor');
      } else if (shows.current) await play(SPEECH, 'playSound', { path: result });
    } catch (e) {
      // With the sheet closed the app says it, as nothing else would.
      if (shows.current) setError(message(e));
      else fail(e);
    }
  };

  const row = (v: VoiceInfo) => {
    const on = v.id === voice?.id;
    const plays = playing?.what === SAMPLE + v.id;
    const state = v.notHere ?? (v.elevenlabs || v.downloadMb === 0 ? null : `${megabytes(bytesOf(v))} ${v.started ? 'left' : 'download'}`);
    return (
      <View key={v.id} style={[styles.voice, on && styles.voiceOn]}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={plays ? `Stop the sample of ${v.name}` : `Hear ${v.name}`}
          disabled={!!reading}
          onPress={() => sample(v)}
          style={styles.hear}>
          {plays ? <Square size={14} color={color.accent} fill={color.accent} /> : <Play size={16} color={color.fg} fill={color.fg} />}
        </Pressable>
        <Pressable
          accessibilityRole="radio"
          accessibilityLabel={[v.name, v.sounds, accent(v), state].filter(Boolean).join(', ')}
          accessibilityState={{ checked: on, disabled: !!v.notHere }}
          disabled={!!reading}
          onPress={() => (v.notHere ? setError(v.notHere) : pick(v.id))}
          style={[styles.pick, !!v.notHere && styles.dimmed]}>
          <View style={styles.who}>
            <Text numberOfLines={1} style={styles.name}>
              {v.name}
            </Text>
            <Text style={styles.body}>{[v.sounds, accent(v), state].filter(Boolean).join(' · ')}</Text>
          </View>
          {on && <Check size={16} color={color.accent} />}
        </Pressable>
        {!v.elevenlabs && v.downloadMb < v.sizeMb && (
          <Pressable accessibilityRole="button" accessibilityLabel={`More for ${v.name}`} disabled={!!reading} onPress={() => voiceMenu(v)} style={styles.hear}>
            <Ellipsis size={18} color={color.muted} />
          </Pressable>
        )}
      </View>
    );
  };

  return (
    <View collapsable={false} style={styles.sheet}>
      <SheetHeader title={spoken ? 'Change the speech' : 'Read aloud'} grabber={false} onClose={() => router.back()} />
      <ScrollView keyboardShouldPersistTaps="handled" keyboardDismissMode="on-drag" contentContainerStyle={styles.content}>
        <TextInput
          multiline
          value={text}
          onChangeText={(next) => {
            setText(next);
            setError(null);
          }}
          editable={!reading}
          placeholder="Paste or write what the voice should say"
          placeholderTextColor={color.muted}
          accessibilityLabel="Text to read aloud"
          selectionColor={color.accent}
          style={styles.words}
        />
        {shownName && languages.length > 1 && (
          <LanguageMenu label="Language" languages={languages} value={shown} onChange={speakIn} style={styles.language}>
            <Text style={styles.label}>Language</Text>
            <Text style={styles.value}>{shownName}</Text>
            <ChevronDown size={16} color={color.muted} />
          </LanguageMenu>
        )}
        {here === null && <ActivityIndicator color={color.accent} />}
        {lost && <Text style={styles.body}>The voice it was read with is not on this phone. Pick another one to change it.</Text>}
        <View accessibilityRole="radiogroup" style={styles.kinds}>
          {light.length > 0 && (
            <View style={styles.voices}>
              <Text accessibilityRole="header" style={styles.kind}>
                On this phone
              </Text>
              <Text style={styles.body}>
                Free, and your text stays on the phone. They sound more like a computer{light.some((v) => v.caution) ? ' and get some words wrong' : ''}.
              </Text>
              {light.map(row)}
              {voice && light.includes(voice) && voice.caution && (
                <Text style={styles.body}>
                  {voice.caution}
                  {voice.terms ? ` ${voice.terms.duty}` : ''}
                </Text>
              )}
            </View>
          )}
          {failed && <Text style={styles.body}>{failed}</Text>}
          {account ? (
            <View style={styles.voices}>
              <Text accessibilityRole="header" style={styles.kind}>
                ElevenLabs
              </Text>
              <Text style={styles.body}>Your text is sent to ElevenLabs, which charges your account.</Text>
              {loading && online.length === 0 && <ActivityIndicator color={color.accent} />}
              {online.map(row)}
            </View>
          ) : (
            account === null && (
              <View style={styles.voices}>
                <Text accessibilityRole="header" style={styles.kind}>
                  ElevenLabs
                </Text>
                <Text style={styles.body}>Voices that sound like a person, in many languages. ElevenLabs charges your account for them.</Text>
                <Button kind="raised" height={44} label="Connect ElevenLabs" onPress={() => router.push('/elevenlabs')} style={styles.connect} />
              </View>
            )
          )}
        </View>
      </ScrollView>
      <View style={[styles.footer, { paddingBottom: keyboard > 0 && Platform.OS === 'ios' ? keyboard + 12 : Math.max(insets.bottom, 16) }]}>
        {error && (
          <Text accessibilityRole="alert" style={styles.error}>
            {error}
          </Text>
        )}
        {!reading && (getting || mustDownload) ? (
          getting ? (
            <>
              <Progress value={getting.progress ?? 0} />
              <Button
                Icon={Square}
                kind="raised"
                label={`Downloading ${voice?.name} · ${Math.round((getting.progress ?? 0) * 100)}%. Stop`}
                onPress={() => call('cancel', { id: getting.id }).catch(() => {})}
              />
            </>
          ) : (
            voice && (
              <Button
                label={voice.started ? `Continue download · ${size}` : `Download ${voice.name} · ${size}`}
                reason={voice.notHere}
                onPress={() => void downloadVoice(voice)}
              />
            )
          )
        ) : (
          <>
            {!spoken && (
              <View style={styles.place}>
                <Pressable accessibilityRole="checkbox" accessibilityState={{ checked: captions }} hitSlop={8} onPress={() => setCaptions(!captions)} style={styles.captions}>
                  <View style={[styles.box, captions && styles.boxOn]}>{captions && <Check size={14} color="#fff" strokeWidth={3} />}</View>
                  <Text style={styles.name}>Add captions</Text>
                </Pressable>
                <Text style={styles.body}>Starts at {timecode(tUs, false)}</Text>
              </View>
            )}
            {cost && <Text style={styles.body}>{cost}</Text>}
            {reading ? (
              <Button
                Icon={Square}
                kind="raised"
                label={`${reading.phase || 'Reading aloud'} · ${Math.round((reading.progress ?? 0) * 100)}%. Stop`}
                onPress={() => call('cancel', { id: reading.id }).catch(() => {})}
              />
            ) : (
              <View style={styles.buttons}>
                <Button
                  Icon={playing?.what === SPEECH ? Square : Play}
                  kind="raised"
                  label={playing?.what === SPEECH ? 'Stop' : 'Listen'}
                  reason={why}
                  onPress={() => (playing?.what === SPEECH ? stop() : void read(false))}
                />
                <Button
                  label={spoken ? 'Change' : 'Add to timeline'}
                  reason={lock ?? why ?? (same ? 'Change the text or the voice first.' : null)}
                  onPress={() => void read(true)}
                  style={styles.add}
                />
              </View>
            )}
          </>
        )}
        {Platform.OS === 'android' && <KeyboardRoom />}
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  sheet: { flex: 1, backgroundColor: color.panel },
  content: { paddingHorizontal: 16, paddingBottom: 16, gap: 12 },
  words: {
    ...field.box,
    minHeight: 120,
    maxHeight: 220,
    padding: 14,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 16,
    lineHeight: 23,
    textAlignVertical: 'top',
  },
  body: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, fontVariant: ['tabular-nums'] },
  language: { ...field.box, flexDirection: 'row', alignItems: 'center', gap: 6, minHeight: 48, paddingHorizontal: 14 },
  label: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 15 },
  value: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  kinds: { gap: 20, paddingTop: 4 },
  kind: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  voices: { gap: 6 },
  voice: { flexDirection: 'row', alignItems: 'center', minHeight: 56, borderRadius: 12, backgroundColor: color.raised },
  voiceOn: { backgroundColor: color.accentTint },
  hear: { width: 48, minHeight: 56, alignItems: 'center', justifyContent: 'center' },
  pick: { flex: 1, minHeight: 56, flexDirection: 'row', alignItems: 'center', gap: 10, paddingRight: 14 },
  who: { flex: 1, gap: 1 },
  dimmed: { opacity: 0.4 },
  name: { flexShrink: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  connect: { marginTop: 4 },
  footer: { paddingHorizontal: 16, paddingTop: 12, gap: 10, borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: color.hairline },
  place: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  captions: { flexShrink: 1, flexDirection: 'row', alignItems: 'center', gap: 10, minHeight: 32 },
  box: { width: 22, height: 22, borderRadius: 6, borderWidth: 1.5, borderColor: color.muted, alignItems: 'center', justifyContent: 'center' },
  boxOn: { backgroundColor: color.accentStrong, borderColor: color.accentStrong },
  buttons: { flexDirection: 'row', gap: 10 },
  add: { flex: 1 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
