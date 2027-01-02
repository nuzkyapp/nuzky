import { useRouter } from 'expo-router';
import { useEffect, useState } from 'react';
import { ActivityIndicator, Alert, Linking, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';

import { KeyState } from '../src/components/KeyState';
import { connectElevenLabs, disconnectElevenLabs, loadElevenLabs, useElevenLabs } from '../src/elevenlabs';
import { fail } from '../src/engine';
import { useKeyCheck, useKeyChecks } from '../src/keyCheck';
import { color, field, font } from '../src/theme';
import { Button, FitSheet } from '../src/ui';

const KEYS = 'https://elevenlabs.io/app/settings/api-keys';
const POLICY = 'https://elevenlabs.io/privacy-policy';

/** Connects the user's ElevenLabs account with an API key, or shows it with the credits left. */
export default function ElevenLabs() {
  const router = useRouter();
  const account = useElevenLabs((s) => s.account);
  const check = useKeyChecks((s) => s.elevenlabs);
  const [key, setKey] = useState('');
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  /** A key is kept, but ElevenLabs no longer takes it. */
  const [refused, setRefused] = useState(false);
  useEffect(() => {
    if (useElevenLabs.getState().account) return;
    loadElevenLabs().then((why) => {
      setError(why);
      setRefused(!!why);
    });
  }, []);
  useKeyCheck('elevenlabs', !!account);

  const connect = async () => {
    if (!key.trim() || checking) return;
    setChecking(true);
    setError(null);
    const why = await connectElevenLabs(key);
    setChecking(false);
    if (why) return setError(why);
    setKey('');
    setRefused(false);
    setSaved(true);
  };
  const forgotten = () => {
    setRefused(false);
    setError(null);
  };
  const disconnect = () =>
    Alert.alert('Disconnect ElevenLabs?', 'Its key is removed from this phone. Sounds and speech you already have stay.', [
      { text: 'Cancel', style: 'cancel' },
      { text: 'Disconnect', style: 'destructive', onPress: () => disconnectElevenLabs().then(forgotten).catch(fail) },
    ]);
  const credits = (check !== 'checking' && check?.credits) || account?.credits;
  return (
    <FitSheet title="ElevenLabs">
      <View style={styles.content}>
        <Text style={styles.body}>
          ElevenLabs charges your account for the sounds, voices, dubs and transcripts you make. It gets what you describe, the text to read, the speech to dub and the sound to transcribe, never the picture.
        </Text>
        {account ? (
          <>
            <View style={styles.kept}>
              <Text style={styles.label}>API key</Text>
              <Text style={styles.value}>{account.hint}</Text>
            </View>
            {credits && (
              <View style={styles.kept}>
                <Text style={styles.label}>Credits left</Text>
                <Text style={styles.value}>
                  {Math.max(0, credits.limit - credits.used).toLocaleString('en-US')} of {credits.limit.toLocaleString('en-US')}
                </Text>
              </View>
            )}
            <KeyState whose="elevenlabs" />
            {saved && <Button label="Done" onPress={() => router.back()} />}
            <Button kind="raised" danger label="Disconnect" onPress={disconnect} style={styles.remove} />
          </>
        ) : (
          <>
            <View style={[styles.field, error && styles.fieldError]}>
              <TextInput
                value={key}
                onChangeText={(text) => {
                  setKey(text);
                  setError(null);
                }}
                placeholder="Paste your API key"
                placeholderTextColor={color.muted}
                secureTextEntry
                autoCapitalize="none"
                autoCorrect={false}
                textContentType="password"
                returnKeyType="done"
                onSubmitEditing={connect}
                editable={!checking}
                style={styles.input}
                accessibilityLabel="ElevenLabs API key"
              />
              {checking && <ActivityIndicator color={color.accent} />}
            </View>
            {error && (
              <Text accessibilityRole="alert" style={styles.error}>
                {error}
              </Text>
            )}
            <Button label={checking ? 'Checking the key…' : 'Connect'} disabled={!key.trim() || checking} onPress={connect} />
            <Pressable accessibilityRole="link" onPress={() => Linking.openURL(KEYS).catch(fail)} style={styles.get}>
              <Text style={styles.link}>Get a key at ElevenLabs</Text>
            </Pressable>
            <Pressable accessibilityRole="link" onPress={() => Linking.openURL(POLICY).catch(fail)} style={styles.get}>
              <Text style={styles.link}>ElevenLabs&apos;s privacy policy</Text>
            </Pressable>
            {refused && <Button kind="raised" danger label="Disconnect" onPress={disconnect} />}
          </>
        )}
      </View>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, gap: 12 },
  body: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 4, paddingBottom: 4 },
  kept: { flexDirection: 'row', justifyContent: 'space-between', paddingHorizontal: 4 },
  label: { color: color.fg, fontFamily: font.regular, fontSize: 15 },
  value: { color: color.muted, fontFamily: font.medium, fontSize: 15, fontVariant: ['tabular-nums'] },
  field: { ...field.box, flexDirection: 'row', alignItems: 'center', gap: 10, paddingHorizontal: 14, height: 52 },
  fieldError: { borderColor: color.danger },
  input: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 15 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  get: { height: 48, alignItems: 'center', justifyContent: 'center' },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 15 },
  remove: { marginTop: 8 },
});
