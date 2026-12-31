import { useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useState } from 'react';
import { KeyboardAvoidingView, Platform, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { useReported } from '../src/components/ReportAnswer';
import { message, result } from '../src/engine';
import { say } from '../src/Messages';
import { useKeyboardHeight } from '../src/phone';
import { useOnline } from '../src/settings';
import { color, font } from '../src/theme';
import { Button, GlassButton, NavBar } from '../src/ui';

const REASONS = ['Offensive', 'Harmful', 'Wrong or misleading', 'Something else'];
/** The most the engine takes, so nothing is cut that the user saw. */
const MAX_CHARS = 4000;

/** Report of an AI answer, or of a sound AI made, to Nuzky's author. What is sent stands in the field, and the user cuts from it what they want. */
export default function ReportAnswerScreen() {
  const insets = useSafeAreaInsets();
  const typing = useKeyboardHeight() > 0;
  const router = useRouter();
  const { online } = useOnline();
  const model = useReported((s) => s.model);
  const what = useReported((s) => s.what);
  const [text, setText] = useState(() => useReported.getState().text.slice(0, MAX_CHARS));
  const [reason, setReason] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const send = async () => {
    if (sending) return;
    if (!reason) return setError(`Choose what is wrong with the ${what} first.`);
    setSending(true);
    setError(null);
    try {
      await result('reportAnswer', { text, reason, model });
      say('Report sent. Thank you!');
      router.back();
    } catch (e) {
      setError(message(e));
      setSending(false);
    }
  };

  const choose = (label: string) => {
    setReason(label);
    setError(null);
  };

  const why = !online
    ? 'Connect to the internet to send the report.'
    : !text.trim()
      ? what === 'sound' ? 'Say which sound it is.' : 'Leave the part of the answer you want to report.'
      : null;
  return (
    <KeyboardAvoidingView behavior={Platform.OS === 'ios' ? 'padding' : undefined} style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back" onPress={() => router.back()} />} title={`Report this ${what}`} />
      <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={styles.content}>
        <View accessibilityRole="radiogroup" accessibilityLabel="What is wrong with it" style={styles.reasons}>
          {REASONS.map((label) => (
            <Pressable
              key={label}
              accessibilityRole="radio"
              accessibilityState={{ selected: reason === label }}
              hitSlop={4}
              onPress={() => choose(label)}
              style={[styles.reason, reason === label && styles.reasonOn]}>
              <Text style={[styles.reasonLabel, reason === label && styles.reasonLabelOn]}>{label}</Text>
            </Pressable>
          ))}
        </View>
        <TextInput
          value={text}
          onChangeText={setText}
          multiline
          scrollEnabled={false}
          maxLength={MAX_CHARS}
          accessibilityLabel={`The report of the ${what} as it is sent`}
          keyboardAppearance="dark"
          selectionColor={color.accent}
          style={styles.input}
        />
        <Text style={styles.note}>
          Nuzky's author gets the text above, what is wrong with it, the AI's model{model ? ` (${model})` : ''}, Nuzky's version, your
          phone's model and system and a random number of this installation.{' '}
          {what === 'sound'
            ? 'The sound itself is not sent, so say what is wrong with it.'
            : "The answer can quote your video, so cut what you don't want to send."}
        </Text>
      </ScrollView>
      <View style={[styles.footer, { paddingBottom: typing ? 16 : Math.max(insets.bottom, 16) }]}>
        {error && (
          <Text accessibilityRole="alert" style={styles.error}>
            {error}
          </Text>
        )}
        <Button label={sending ? 'Sending…' : 'Send report'} reason={why} disabled={sending} onPress={send} />
      </View>
    </KeyboardAvoidingView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, paddingBottom: 20, gap: 16 },
  reasons: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  reason: { minHeight: 36, borderRadius: 18, backgroundColor: color.panel, paddingHorizontal: 14, justifyContent: 'center' },
  reasonOn: { backgroundColor: color.fg },
  reasonLabel: { color: color.fg, fontFamily: font.medium, fontSize: 14 },
  reasonLabelOn: { color: '#000' },
  input: {
    minHeight: 140,
    borderRadius: 20,
    padding: 16,
    paddingTop: 16,
    backgroundColor: color.panel,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 15,
    lineHeight: 21,
    textAlignVertical: 'top',
  },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  footer: { gap: 10, paddingTop: 12, paddingHorizontal: 20, borderTopWidth: 1, borderColor: color.hairline },
});
