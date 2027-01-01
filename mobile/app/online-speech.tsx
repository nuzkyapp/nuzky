import { useRouter } from 'expo-router';
import { useEffect, useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { formatDuration } from '../../src/lib/time';
import { KEY, PAID, REMADE, SENT, STANDING, WITHOUT_REASON, about, offerText } from '../../src/lib/onlineWords';
import { loadElevenLabs, useElevenLabs } from '../src/elevenlabs';
import { message } from '../src/engine';
import { agree, useOnlineSpeech } from '../src/onlineSpeech';
import { useOnline } from '../src/settings';
import { color, font } from '../src/theme';
import { Button, FitSheet, SheetScroll } from '../src/ui';

/** Says why ElevenLabs would transcribe, what it gets and what that costs, before anything is sent there. */
export default function OnlineSpeech() {
  const router = useRouter();
  const asking = useOnlineSpeech((s) => s.asking);
  const account = useElevenLabs((s) => s.account);
  const { online } = useOnline();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => void loadElevenLabs(), []);
  const look = asking?.look;
  const cost = asking?.again ? look?.again : look?.missing;
  const button = asking?.again ? 'Transcribe again' : 'Use ElevenLabs';
  const use = async () => {
    setSaving(true);
    try {
      await agree();
    } catch (e) {
      setError(message(e));
      setSaving(false);
    }
  };
  return (
    <FitSheet title="Transcribe with ElevenLabs?">
      <SheetScroll upTo={0.6} style={styles.content}>
        <Text style={styles.why}>{look?.short ? offerText(look.short, 'phone') : WITHOUT_REASON}</Text>
        <View style={styles.fact}>
          <Text style={styles.label}>Sent</Text>
          <Text style={styles.value}>{SENT}</Text>
        </View>
        <View style={styles.fact}>
          <Text style={styles.label}>Paid by</Text>
          <Text style={styles.value}>{PAID}</Text>
        </View>
        {!!cost && cost.durationUs > 0 && (
          <View style={styles.cost}>
            <Text style={styles.length}>{formatDuration(cost.durationUs)} of sound in this video</Text>
            <Text style={styles.price}>{about(cost.price)}</Text>
          </View>
        )}
        {asking?.again && asking.remakes && <Text style={styles.why}>{REMADE}</Text>}
        <Text style={styles.note}>{account === null ? KEY : STANDING(button, 'Recognition')}</Text>
        {error && (
          <Text accessibilityRole="alert" style={styles.error}>
            {error}
          </Text>
        )}
      </SheetScroll>
      <View style={styles.button}>
        {account === null ? (
          <Button label="Connect ElevenLabs" onPress={() => router.push('/elevenlabs')} />
        ) : (
          <Button label={button} disabled={!account || saving} reason={online ? null : 'Connect to the internet first.'} onPress={use} />
        )}
      </View>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 20, gap: 12 },
  why: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  fact: { flexDirection: 'row', gap: 12 },
  label: { width: 64, color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  value: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  cost: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12, borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: '#ffffff1f', paddingTop: 12 },
  length: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21, fontVariant: ['tabular-nums'] },
  price: { color: color.fg, fontFamily: font.semibold, fontSize: 15, fontVariant: ['tabular-nums'] },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  button: { paddingHorizontal: 16, paddingTop: 16 },
});
