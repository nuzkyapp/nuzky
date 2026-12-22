import { useRouter } from 'expo-router';
import { useState } from 'react';
import { ActivityIndicator, Alert, Linking, Platform, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { forgetClaudeKey, setClaudeKey, useAi } from '../src/ai';
import { message } from '../src/engine';
import { useOnline } from '../src/settings';
import { color, font, liquidGlass } from '../src/theme';
import { Button, SheetHeader } from '../src/ui';

const KEPT = Platform.OS === 'ios' ? "The key stays in this phone's keychain." : 'The key stays on this phone, encrypted.';
const CONSOLE = 'https://platform.claude.com/settings/keys';

export default function ClaudeKey() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const { online } = useOnline();
  const claude = useAi((s) => s.claude);
  const [key, setKey] = useState('');
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const save = async () => {
    if (!key.trim() || checking) return;
    setChecking(true);
    setError(null);
    const why = await setClaudeKey(key);
    setChecking(false);
    if (why) setError(why);
    else router.back();
  };

  const remove = () =>
    Alert.alert('Remove the API key?', 'AI stops editing with Claude until you add a key again.', [
      { text: 'Cancel', style: 'cancel' },
      {
        text: 'Remove',
        style: 'destructive',
        onPress: () => forgetClaudeKey().catch((e) => Alert.alert("Couldn't remove the key", message(e))),
      },
    ]);

  return (
    <View style={{ paddingBottom: liquidGlass ? 0 : insets.bottom + 16 }}>
      <View style={[styles.backdrop, { bottom: -insets.bottom }]} />
      <SheetHeader title="Claude" grabber={false} onClose={() => router.back()} />
      <View style={styles.content}>
        <Text style={styles.body}>
          Claude edits with your Anthropic API key, and Anthropic bills your account for what it uses. What you ask, the pictures you
          attach, the transcript and the frames Claude checks go to Anthropic. {KEPT}
        </Text>
        {claude?.key ? (
          <View style={styles.kept}>
            <Text style={styles.keptLabel}>API key</Text>
            <Text style={styles.keptValue}>{claude.hint}</Text>
          </View>
        ) : null}
        <View style={[styles.field, error && styles.fieldError]}>
          <TextInput
            value={key}
            onChangeText={(text) => {
              setKey(text);
              setError(null);
            }}
            placeholder={claude?.key ? 'New key' : 'sk-ant-…'}
            placeholderTextColor={color.muted}
            secureTextEntry
            autoCapitalize="none"
            autoCorrect={false}
            textContentType="password"
            returnKeyType="done"
            onSubmitEditing={save}
            editable={!checking}
            style={styles.input}
            accessibilityLabel="Anthropic API key"
          />
          {checking && <ActivityIndicator color={color.accent} />}
        </View>
        {error && <Text style={styles.error}>{error}</Text>}
        <Button
          kind="prominent"
          label={online ? 'Save key' : 'Connect to the internet to check the key'}
          disabled={!key.trim() || checking || !online}
          onPress={save}
        />
        <Pressable accessibilityRole="link" onPress={() => Linking.openURL(CONSOLE)} style={styles.secondary}>
          <Text style={styles.link}>Get a key in the Claude Console</Text>
        </Pressable>
        {claude?.key && (
          <Pressable accessibilityRole="button" onPress={remove} style={[styles.secondary, styles.removeButton]}>
            <Text style={styles.remove}>Remove key</Text>
          </Pressable>
        )}
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, gap: 12 },
  backdrop: { position: 'absolute', top: 0, left: 0, right: 0, backgroundColor: color.panel },
  body: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 4, paddingBottom: 4 },
  kept: { flexDirection: 'row', justifyContent: 'space-between', paddingHorizontal: 4 },
  keptLabel: { color: color.fg, fontFamily: font.regular, fontSize: 13 },
  keptValue: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  field: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 10,
    paddingHorizontal: 14,
    height: 52,
    borderRadius: 16,
    backgroundColor: color.raised,
    borderWidth: 1,
    borderColor: 'transparent',
  },
  fieldError: { borderColor: color.danger },
  input: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 15 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  secondary: { height: 52, borderRadius: 26, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  removeButton: { marginTop: 14 },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 15 },
  remove: { color: color.danger, fontFamily: font.semibold, fontSize: 15 },
});
