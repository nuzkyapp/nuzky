import { Stack, useRouter } from 'expo-router';
import { X } from 'lucide-react-native';
import { useState } from 'react';
import { ActivityIndicator, Alert, Platform, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { message, result } from '../src/engine';
import { useKeyboardHeight } from '../src/phone';
import { showChanged, useStyle, type StyleView } from '../src/style';
import { color, font } from '../src/theme';
import { Button, GlassButton, NavBar } from '../src/ui';
import { useBack } from '../src/useBack';

/** iOS turns typed quotes into curly ones, which break the values in EDIT.md's Settings, and no text field turns that
 * off: the one or two characters typed last get theirs back, and pasted text stays as it is. */
function straight(before: string, now: string) {
  if (Platform.OS !== 'ios') return now;
  let from = 0;
  while (from < before.length && before[from] === now[from]) from++;
  let kept = 0;
  while (kept < before.length - from && kept < now.length - from && before.at(-1 - kept) === now.at(-1 - kept)) kept++;
  const typed = now.slice(from, now.length - kept);
  if (typed.length > 2) return now;
  return now.slice(0, from) + typed.replace(/[“”„]/g, '"').replace(/[‘’‚]/g, "'") + now.slice(now.length - kept);
}

/** The whole EDIT.md, the file the AI follows, to read and change. A style that changed meanwhile is never overwritten:
 * saving then says so and the text stays. */
export default function StyleText() {
  const view = useStyle((s) => s.view);
  const insets = useSafeAreaInsets();
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      {view ? <Editor view={view} /> : <ActivityIndicator accessibilityLabel="Reading your style" color={color.muted} />}
    </View>
  );
}

function Editor({ view }: { view: StyleView }) {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const keyboard = useKeyboardHeight();
  // The text and the version it came from, as opened.
  const [opened] = useState(() => ({ text: view.text ?? '', version: view.version }));
  const [text, setText] = useState(opened.text);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const changed = text !== opened.text;

  const close = () => {
    if (!changed) return router.back();
    Alert.alert('Discard your changes?', undefined, [
      { text: 'Keep editing', style: 'cancel' },
      { text: 'Discard', style: 'destructive', onPress: () => router.back() },
    ]);
  };
  useBack(() => {
    if (changed) close();
    return changed;
  });

  const save = async () => {
    if (saving) return;
    setSaving(true);
    setError(null);
    try {
      const saved = await result<StyleView>('styleAct', { action: { type: 'setText', text, baseVersion: opened.version } });
      showChanged(saved, 'Saved your style', opened.version);
      router.back();
    } catch (e) {
      setError(
        String(e).includes('STYLE_CHANGED')
          ? 'Your style changed meanwhile, so nothing was saved. Copy your text, open it again and redo your change.'
          : message(e),
      );
      setSaving(false);
    }
  };

  return (
    <>
      <Stack.Screen options={{ gestureEnabled: !changed }} />
      <NavBar
        left={<GlassButton Icon={X} label="Close" onPress={close} />}
        title="Edit as text"
        right={
          <Button
            label="Save"
            height={44}
            disabled={saving}
            reason={changed || saving ? null : 'Nothing has changed yet.'}
            onPress={save}
            style={styles.save}
          />
        }
      />
      {error && (
        <Text accessibilityRole="alert" style={styles.error}>
          {error}
        </Text>
      )}
      <TextInput
        value={text}
        onChangeText={(now) => setText(straight(text, now))}
        multiline
        autoCorrect={false}
        autoCapitalize="none"
        spellCheck={false}
        smartInsertDelete={false}
        editable={!saving}
        accessibilityLabel="EDIT.md, the style the AI follows"
        placeholder="Write the rules the AI should follow, as Markdown."
        placeholderTextColor={color.muted}
        keyboardAppearance="dark"
        selectionColor={color.accent}
        style={[styles.text, { marginBottom: keyboard ? keyboard + 8 : Math.max(insets.bottom, 16) }]}
      />
    </>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  save: { paddingHorizontal: 18 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 20, paddingBottom: 8 },
  text: {
    flex: 1,
    marginHorizontal: 12,
    marginTop: 4,
    padding: 14,
    paddingTop: 14,
    borderRadius: 20,
    backgroundColor: color.well,
    color: color.fg,
    fontFamily: font.mono,
    fontSize: 13,
    lineHeight: 20,
    textAlignVertical: 'top',
  },
});
