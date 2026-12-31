import { useRouter } from 'expo-router';
import { Check, ChevronDown } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { SIMILAR_VOICE, VOICE_REPLACED } from '../../src/lib/dubWords';
import { formatDuration } from '../../src/lib/time';
import { languageName } from '../../src/lib/transcript';
import type { DubPlan } from '../../src/lib/types';
import { LanguageMenu } from '../src/LanguageMenu';
import { say } from '../src/Messages';
import { useLock } from '../src/editor/state';
import { about, loadElevenLabs, useElevenLabs } from '../src/elevenlabs';
import { call, fail, isOpen, message, openTimeline, sessionEpoch, startJob, useEngine, waitJob } from '../src/engine';
import { color, font } from '../src/theme';
import { Button, FitSheet, Segmented } from '../src/ui';

/** Dubs in the background and says how it ended. The version in the other language is a timeline of its own. */
async function dub(to: string, sameVoice: boolean, also: string[]) {
  const id = await startJob('dub', { to, sameVoice, also, epoch: sessionEpoch() });
  const { snapshot } = useEngine.getState();
  waitJob(id).then(({ error, cancelled, result }) => {
    if (cancelled) return say('Stopped. If the speech was already sent, ElevenLabs charges for it. Dub into the same language again to get that dub without paying twice.');
    if (error) return useEngine.setState({ error: message(error) });
    if (snapshot && isOpen(snapshot)) say(`${result.name} version ready${result.voiceReplaced ? `. ${VOICE_REPLACED}` : ''}`, { label: 'Open', run: () => openTimeline(result.timelineId).catch(fail) });
  });
}

/** Asks into which language the video is dubbed, and says what is sent and what it costs before anything is. */
export default function Dub() {
  const router = useRouter();
  const lock = useLock();
  const account = useElevenLabs((s) => s.account);
  const [plan, setPlan] = useState<DubPlan | null>(null);
  const [to, setTo] = useState('en');
  const [sameVoice, setSameVoice] = useState(true);
  const [also, setAlso] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  useEffect(() => {
    loadElevenLabs();
    call<DubPlan>('dubPlan', { epoch: sessionEpoch() })
      .then((plan) => {
        setPlan(plan);
        if (!plan.speaks) setAlso(plan.unknown.map(([id]) => id));
        if (plan.from === 'en') setTo(plan.languages.find(([code]) => code !== 'en')?.[0] ?? 'es');
      })
      .catch((e) => setError(message(e)));
  }, []);
  const silent = !!plan && !plan.speaks && also.length === 0;
  const musicStays = !!plan && (plan.musicStays || plan.unknown.some(([id]) => !also.includes(id)));
  const languages = plan?.languages.filter(([code]) => code !== plan.from) ?? [];
  const name = languages.find(([code]) => code === to)?.[1] ?? '';
  const start = async () => {
    setStarting(true);
    try {
      await dub(to, sameVoice, also);
      router.dismissTo('/editor');
    } catch (e) {
      setError(message(e));
      setStarting(false);
    }
  };
  return (
    <FitSheet title="Dub this video">
      <View style={styles.content}>
        <Text style={styles.body}>
          A copy of this video speaks another language{musicStays ? ' over the same music.' : '.'}
        </Text>
        {plan && account && (
          <>
            <View style={styles.row}>
              <Text style={styles.label}>From</Text>
              <Text style={styles.value}>{plan.from ? languageName(plan.from) : 'Found by ElevenLabs'}</Text>
            </View>
            <LanguageMenu label="Into" languages={languages} value={to} onChange={setTo} style={styles.row}>
              <Text style={styles.label}>Into</Text>
              <View style={styles.pick}>
                <Text style={styles.value}>{name}</Text>
                <ChevronDown size={16} color={color.muted} />
              </View>
            </LanguageMenu>
            <Segmented
              fill
              label="Voice"
              value={sameVoice ? 'same' : 'other'}
              onChange={(v) => setSameVoice(v === 'same')}
              options={[
                { value: 'same', label: 'A similar voice' },
                { value: 'other', label: 'Another voice' },
              ]}
            />
            {sameVoice && <Text style={styles.body}>{SIMILAR_VOICE}</Text>}
            {plan.unknown.map(([id, file]) => {
              const speaks = also.includes(id);
              return (
                <Pressable
                  key={id}
                  accessibilityRole="checkbox"
                  accessibilityState={{ checked: speaks }}
                  onPress={() => setAlso(speaks ? also.filter((other) => other !== id) : [...also, id])}
                  style={styles.also}>
                  <View style={[styles.box, speaks && styles.boxOn]}>{speaks && <Check size={14} color="#fff" strokeWidth={3} />}</View>
                  <Text style={styles.file}>Somebody speaks in {file}, so dub it too</Text>
                </Pressable>
              );
            })}
            <View style={styles.row}>
              <Text style={styles.length}>{formatDuration(plan.durationUs)} of video</Text>
              <Text style={styles.price}>{about(plan.price)}</Text>
            </View>
            <Text style={styles.body}>
              ElevenLabs gets the speech and charges your account. Dub only voices you may use, and don&apos;t cut the speech until the dub is done.
            </Text>
          </>
        )}
        {error && (
          <Text accessibilityRole="alert" style={styles.error}>
            {error}
          </Text>
        )}
        {account === null ? (
          <Button label="Connect ElevenLabs" onPress={() => router.push('/elevenlabs')} />
        ) : (
          <Button label={name ? `Dub into ${name}` : 'Dub'} disabled={!plan || !account || starting} reason={lock ?? (silent ? 'Check the file somebody speaks in first' : null)} onPress={start} />
        )}
      </View>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, gap: 12 },
  body: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 4 },
  row: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', minHeight: 44, paddingHorizontal: 4 },
  label: { color: color.muted, fontFamily: font.regular, fontSize: 15 },
  value: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  also: { flexDirection: 'row', alignItems: 'center', gap: 10, minHeight: 44, paddingHorizontal: 4 },
  box: { width: 22, height: 22, borderRadius: 6, borderWidth: 1.5, borderColor: color.muted, alignItems: 'center', justifyContent: 'center' },
  boxOn: { backgroundColor: color.accentStrong, borderColor: color.accentStrong },
  file: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 20 },
  length: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  pick: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  price: { color: color.fg, fontFamily: font.semibold, fontSize: 15, fontVariant: ['tabular-nums'] },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 4 },
});
