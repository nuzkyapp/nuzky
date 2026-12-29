import { useLocalSearchParams, useRouter } from 'expo-router';
import { useState } from 'react';
import { ActivityIndicator, Alert, Linking, Platform, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';

import { NAMES, forgetKey, setKey as keepKey, useAi, type KeyProvider } from '../src/ai';
import { message } from '../src/engine';
import { useOnline } from '../src/settings';
import { color, font } from '../src/theme';
import { Button, FitSheet } from '../src/ui';

const KEPT = Platform.OS === 'ios' ? "The key stays in this phone's keychain." : 'The key stays on this phone, encrypted.';

const KEYS: Record<KeyProvider, { company: string; starts: string; bills: string; goes: string; get: string; url: string }> = {
  claude: {
    company: 'Anthropic',
    starts: 'sk-ant-…',
    bills: 'Claude edits with your Anthropic API key, and Anthropic bills your account for what it uses.',
    goes: 'What you ask, the pictures you attach, the transcript and the frames Claude checks go to Anthropic.',
    get: 'Get a key in the Claude Console',
    url: 'https://platform.claude.com/settings/keys',
  },
  openrouter: {
    company: 'OpenRouter',
    starts: 'sk-or-…',
    bills: 'The model you choose edits with your OpenRouter API key, and OpenRouter takes what it uses from your credit.',
    goes: 'What you ask, the pictures you attach, the transcript and the frames the AI checks go to OpenRouter, which passes them to a company that runs the model.',
    get: 'Get a key on OpenRouter',
    url: 'https://openrouter.ai/settings/keys',
  },
};

/** Adds, replaces or removes the user's API key for one AI. */
export default function AiKey() {
  const { provider } = useLocalSearchParams<{ provider: KeyProvider }>();
  const { company, starts, bills, goes, get, url } = KEYS[provider];
  const router = useRouter();
  const { online } = useOnline();
  const kept = useAi((s) => s.keys?.[provider]);
  const [key, setKey] = useState('');
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const save = async () => {
    if (!key.trim() || checking) return;
    setChecking(true);
    setError(null);
    const why = await keepKey(provider, key);
    setChecking(false);
    if (why) setError(why);
    else router.back();
  };

  const remove = () =>
    Alert.alert('Remove the API key?', `AI stops editing with ${NAMES[provider]} until you add a key again.`, [
      { text: 'Cancel', style: 'cancel' },
      {
        text: 'Remove',
        style: 'destructive',
        onPress: () => forgetKey(provider).catch((e) => Alert.alert("Couldn't remove the key", message(e))),
      },
    ]);

  return (
    <FitSheet title={NAMES[provider]}>
      <View style={styles.content}>
        <Text style={styles.body}>
          {bills} {goes} {KEPT}
        </Text>
        {kept?.key ? (
          <View style={styles.kept}>
            <Text style={styles.keptLabel}>API key</Text>
            <Text style={styles.keptValue}>{kept.hint}</Text>
          </View>
        ) : null}
        <View style={[styles.field, error && styles.fieldError]}>
          <TextInput
            value={key}
            onChangeText={(text) => {
              setKey(text);
              setError(null);
            }}
            placeholder={kept?.key ? 'New key' : starts}
            placeholderTextColor={color.muted}
            secureTextEntry
            autoCapitalize="none"
            autoCorrect={false}
            textContentType="password"
            returnKeyType="done"
            onSubmitEditing={save}
            editable={!checking}
            style={styles.input}
            accessibilityLabel={`${company} API key`}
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
        <Pressable accessibilityRole="link" onPress={() => Linking.openURL(url)} style={styles.secondary}>
          <Text style={styles.link}>{get}</Text>
        </Pressable>
        {kept?.key && (
          <Pressable accessibilityRole="button" onPress={remove} style={[styles.secondary, styles.removeButton]}>
            <Text style={styles.remove}>Remove key</Text>
          </Pressable>
        )}
      </View>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, gap: 12 },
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
