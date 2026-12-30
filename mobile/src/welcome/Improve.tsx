import { useRouter } from 'expo-router';
import { ChevronRight } from 'lucide-react-native';
import { useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { notNow, setTelemetry, useTelemetry } from '../telemetry';
import { LARGE_TEXT, color, font } from '../theme';
import { Button, Toggle } from '../ui';
import { Heading, Quiet, Rise, Room } from './parts';

/** What the answer is called on the button and on the clip of the finished take. */
export const shared = (problems: boolean, conversations: boolean) =>
  problems && conversations ? 'both' : problems ? 'problems' : conversations ? 'conversations' : null;

const CHOICES = [
  { key: 'problems', label: 'Problems and usage', detail: 'Crashes, errors and the features you use.\nNever your videos, sound or captions.' },
  { key: 'conversations', label: 'AI conversations', detail: 'What you write to the AI\nand what it answers.' },
] as const;

/** What Nuzky may send its author: as answered before, else both off. An answer that is the same writes nothing. */
export function ImproveQuestion({ onNext }: { onNext: () => void }) {
  const router = useRouter();
  const status = useTelemetry((s) => s.status);
  const [changed, setChanged] = useState<{ problems?: boolean; conversations?: boolean }>({});
  const [saving, setSaving] = useState(false);
  const chosen = { problems: status?.problems ?? false, conversations: status?.conversations ?? false, ...changed };
  const what = shared(chosen.problems, chosen.conversations);

  const answer = async (problems: boolean, conversations: boolean) => {
    if (saving) return;
    const same = status?.asked && status.problems === problems && status.conversations === conversations;
    if (!same) {
      setSaving(true);
      const kept = !problems && !conversations && !status?.problems && !status?.conversations ? await notNow().then(() => true) : await setTelemetry(problems, conversations);
      setSaving(false);
      if (!kept) return;
    }
    onNext();
  };

  return (
    <>
      <Rise order={0}>
        <Heading>Can you help me make Nuzky better?</Heading>
      </Rise>
      <Rise order={1}>
        <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.reason}>
          I build Nuzky alone and can only test it on my own phone.
        </Text>
      </Rise>
      <Rise order={2}>
        <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.signed}>
          Tomáš Mach, author of Nuzky
        </Text>
      </Rise>
      <Room style={styles.middle}>
        <Rise order={3} style={styles.card}>
          {CHOICES.map(({ key, label, detail }) => (
            <View key={key} style={styles.choice}>
              <View style={styles.words}>
                <Text style={styles.label}>{label}</Text>
                <Text style={styles.detail}>{detail}</Text>
              </View>
              <Toggle label={label} value={chosen[key]} onChange={(on) => setChanged({ ...changed, [key]: on })} />
            </View>
          ))}
          <Pressable accessibilityRole="button" onPress={() => router.push('/report-example')} style={({ pressed }) => [styles.see, pressed && styles.pressed]}>
            <Text style={styles.seeLabel}>See exactly what is sent</Text>
            <ChevronRight size={18} color={color.muted} />
          </Pressable>
        </Rise>
        <Rise order={4}>
          <Text style={styles.note}>{'Never tied to your name or account.\nChange it any time in Settings.'}</Text>
        </Rise>
      </Room>
      <Rise order={5} style={styles.actions}>
        <Quiet filled label="Don't share" onPress={() => answer(false, false)} style={styles.action} />
        <Button
          label={what ? `Share ${what}` : 'Share'}
          reason={what ? null : 'Turn on what Nuzky may send first.'}
          onPress={() => answer(chosen.problems, chosen.conversations)}
          style={[styles.action, styles.flat]}
        />
      </Rise>
    </>
  );
}

const styles = StyleSheet.create({
  reason: { color: color.fg, fontFamily: font.regular, fontSize: 16, lineHeight: 23, marginTop: 10 },
  signed: { color: color.muted, fontFamily: font.regular, fontSize: 14, lineHeight: 17, marginTop: 10 },
  middle: { gap: 14, paddingVertical: 14 },
  card: { borderRadius: 16, backgroundColor: '#ffffff0d', paddingHorizontal: 14 },
  choice: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingVertical: 14, borderBottomWidth: 1, borderColor: color.hairline },
  words: { flex: 1, gap: 3 },
  label: { color: color.fg, fontFamily: font.semibold, fontSize: 16, lineHeight: 19 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  see: { minHeight: 50, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  pressed: { opacity: 0.6 },
  seeLabel: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  actions: { flexDirection: 'row', gap: 10 },
  action: { flex: 1, paddingHorizontal: 8 },
  flat: { boxShadow: [] },
});
