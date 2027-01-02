import { useLocalSearchParams, useRouter } from 'expo-router';
import { useState } from 'react';
import { ActivityIndicator, Alert, Linking, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';

import { NAMES, forgetKey, setKey as keepKey, useAi, type KeyProvider } from '../src/ai';
import { KeyState } from '../src/components/KeyState';
import { message } from '../src/engine';
import { useKeyCheck } from '../src/keyCheck';
import { useMaking } from '../src/makeSound';
import { color, field, font } from '../src/theme';
import { Button, FitSheet } from '../src/ui';

const KEYS: Record<KeyProvider, { company: string; starts: string; bills: string; get: string; url: string }> = {
  claude: {
    company: 'Anthropic',
    starts: 'sk-ant-…',
    bills: 'Anthropic bills your account for what Claude uses.',
    get: 'Get a key in the Claude Console',
    url: 'https://platform.claude.com/settings/keys',
  },
  openrouter: {
    company: 'OpenRouter',
    starts: 'sk-or-…',
    bills: 'AI edits and the sounds it makes use your OpenRouter credit.',
    get: 'Get a key on OpenRouter',
    url: 'https://openrouter.ai/settings/keys',
  },
};

/** Adds, replaces or removes the user's API key for one AI. */
export default function AiKey() {
  const { provider, use } = useLocalSearchParams<{ provider: KeyProvider; use?: 'sounds' }>();
  const { company, starts, bills, get, url } = KEYS[provider];
  const router = useRouter();
  const kept = useAi((s) => s.keys?.[provider]);
  const [key, setKey] = useState('');
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  useKeyCheck(provider, !!kept?.key);

  const save = async () => {
    if (!key.trim() || checking) return;
    setChecking(true);
    setError(null);
    const why = await keepKey(provider, key, use !== 'sounds');
    setChecking(false);
    if (why) return setError(why);
    if (provider === 'openrouter') useMaking.setState({ failed: null });
    setKey('');
    setSaved(true);
  };

  const remove = () =>
    Alert.alert('Remove the API key?', `AI stops editing ${provider === 'openrouter' ? 'and making sounds ' : ''}with ${NAMES[provider]} until you add a key again.`, [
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
        <Text style={styles.body}>{bills} The key stays on this phone.</Text>
        {kept?.key ? (
          <>
            <View style={styles.kept}>
              <Text style={styles.keptLabel}>API key</Text>
              <Text style={styles.keptValue}>{kept.hint}</Text>
            </View>
            {!checking && <KeyState whose={provider} />}
          </>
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
        {saved && kept?.key && !key.trim() ? (
          <Button label="Done" onPress={() => router.back()} />
        ) : (
          <Button label={checking ? 'Checking the key…' : 'Save key'} disabled={!key.trim() || checking} onPress={save} />
        )}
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
    ...field.box,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 10,
    paddingHorizontal: 14,
    height: 52,
  },
  fieldError: { borderColor: color.danger },
  input: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 15 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  secondary: { height: 52, borderRadius: 26, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  removeButton: { marginTop: 14 },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 15 },
  remove: { color: color.danger, fontFamily: font.semibold, fontSize: 15 },
});
