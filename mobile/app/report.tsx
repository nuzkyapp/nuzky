import { File } from 'expo-file-system';
import { useRouter } from 'expo-router';
import { ChevronDown, ChevronLeft, ChevronUp, Share as ShareIcon } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { KeyboardAvoidingView, Linking, Platform, Pressable, ScrollView, Share, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { share } from '../modules/nuzky-engine';
import { message, result, useEngine } from '../src/engine';
import { useKeyboardHeight } from '../src/phone';
import { color, font } from '../src/theme';
import { Button, GlassButton, NavBar } from '../src/ui';

/** Report a problem: what happened in the user's words, with a report they can read first. Nuzky sends nothing itself;
 * the share sheet or the form on GitHub does, once the user says so. */
export default function Report() {
  const insets = useSafeAreaInsets();
  const typing = useKeyboardHeight() > 0;
  const router = useRouter();
  const [text, setText] = useState('');
  const [report, setReport] = useState<string | null>(null);
  const [shown, setShown] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    result<string>('diagnostics').then(setReport, (e) => setReport(`Couldn't read the report: ${message(e)}`));
  }, []);

  const send = async (how: (saved: { path: string; url: string }) => Promise<unknown>) => {
    setBusy(true);
    try {
      await how(await result<{ path: string; url: string }>('reportProblem', { description: text }));
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setBusy(false);
    }
  };
  const byShare = ({ path }: { path: string }) =>
    Platform.OS === 'android'
      ? share(new File(encodeURI(`file://${path}`)).contentUri, 'text/plain')
      : Share.share({ url: encodeURI(`file://${path}`) });

  const Fold = shown ? ChevronUp : ChevronDown;
  return (
    <KeyboardAvoidingView behavior={Platform.OS === 'ios' ? 'padding' : undefined} style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back" onPress={() => router.back()} />} title="Report a problem" />
      <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={styles.content}>
        <TextInput
          value={text}
          onChangeText={setText}
          multiline
          placeholder="What did you do, and what went wrong?"
          placeholderTextColor={color.muted}
          accessibilityLabel="What happened"
          keyboardAppearance="dark"
          selectionColor={color.accent}
          style={styles.input}
        />
        <View style={styles.card}>
          <Pressable
            accessibilityRole="button"
            accessibilityState={{ expanded: shown }}
            onPress={() => setShown(!shown)}
            style={styles.fold}>
            <Text style={styles.foldLabel}>What the report includes</Text>
            <Fold size={16} color={color.muted} />
          </Pressable>
          {shown && (
            <Text selectable style={styles.report}>
              {report ?? 'Reading the report…'}
            </Text>
          )}
        </View>
        <Text style={styles.note}>
          It names no folders, captions or other text of your projects. The form on GitHub is public. Nothing is sent until you share the
          report or submit the form.
        </Text>
      </ScrollView>
      <View style={[styles.footer, { paddingBottom: typing ? 16 : Math.max(insets.bottom, 16) }]}>
        <Button Icon={ShareIcon} label="Share the report" disabled={busy} onPress={() => send(byShare)} />
        <Button
          kind="raised"
          label="Report on GitHub (needs an account)"
          disabled={busy}
          onPress={() => send(({ url }) => Linking.openURL(url))}
        />
      </View>
    </KeyboardAvoidingView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, paddingBottom: 20, gap: 16 },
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
  card: { borderRadius: 20, backgroundColor: color.panel, paddingHorizontal: 16 },
  fold: { minHeight: 52, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  foldLabel: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  report: { color: color.muted, fontFamily: font.mono, fontSize: 11, lineHeight: 16, paddingBottom: 16 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  footer: { paddingTop: 12, paddingHorizontal: 20, gap: 10, borderTopWidth: 1, borderColor: color.hairline },
});
