import { useRouter } from 'expo-router';
import { useEffect, useState } from 'react';
import { Linking, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import type { SoundSettings } from '../../src/lib/types';
import { call, message, useEngine } from '../src/engine';
import { color, font, liquidGlass } from '../src/theme';
import { Button, Group, Row, SheetHeader } from '../src/ui';

const KEYS = 'https://freesound.org/apiv2/apply/';

/** Where the sound library searches: Openverse, or for effects Freesound with the user's own key. */
export default function SoundSources() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const [settings, setSettings] = useState<SoundSettings | null>(null);
  const [key, setKey] = useState('');
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    call<SoundSettings>('soundSettings')
      .then(setSettings)
      .catch((e) => useEngine.setState({ error: message(e) }));
  }, []);

  const save = async (freesound: boolean, next?: string) => {
    try {
      setSettings(await call<SoundSettings>('setSoundSettings', { freesound, key: next }));
      setError(null);
      if (next !== undefined) setKey('');
    } catch (e) {
      setError(message(e));
    }
  };

  return (
    <View style={{ paddingBottom: liquidGlass ? 0 : insets.bottom + 16 }}>
      <View style={[styles.backdrop, { bottom: -insets.bottom }]} />
      <SheetHeader title="Where to search" grabber={false} onClose={() => router.back()} />
      <View style={styles.content}>
        <Text style={styles.body}>
          Openverse finds music and sounds from Freesound and Wikimedia Commons, only under CC0 and CC BY. Searching sends only what you
          type, never your project.
        </Text>
        {settings?.hasKey && (
          <Group style={styles.card}>
            <Row
              label="Search effects on Freesound"
              toggle={{ value: settings.freesound, onChange: (on) => save(on) }}
              style={styles.row}
            />
          </Group>
        )}
        <Text style={styles.body}>
          Freesound needs your own free API key. It offers the key only for non-commercial use; the sounds stay CC0 or CC BY.
        </Text>
        {settings && !settings.hasKey && (
          <>
            <View style={[styles.field, error && styles.fieldError]}>
              <TextInput
                value={key}
                onChangeText={(text) => {
                  setKey(text);
                  setError(null);
                }}
                placeholder="Freesound API key"
                placeholderTextColor={color.muted}
                accessibilityLabel="Freesound API key"
                secureTextEntry
                autoCapitalize="none"
                autoCorrect={false}
                textContentType="password"
                returnKeyType="done"
                onSubmitEditing={() => key.trim() && save(true, key.trim())}
                style={styles.input}
              />
            </View>
            {error && <Text style={styles.error}>{error}</Text>}
            <Button label="Save key" disabled={!key.trim()} onPress={() => save(true, key.trim())} />
            <Pressable accessibilityRole="link" onPress={() => Linking.openURL(KEYS)} style={styles.secondary}>
              <Text style={styles.link}>Get a key at Freesound</Text>
            </Pressable>
          </>
        )}
        {settings?.hasKey && (
          <>
            {error && <Text style={styles.error}>{error}</Text>}
            <Pressable accessibilityRole="button" onPress={() => save(false, '')} style={styles.secondary}>
              <Text style={styles.remove}>Remove key</Text>
            </Pressable>
          </>
        )}
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, gap: 12 },
  backdrop: { position: 'absolute', top: 0, left: 0, right: 0, backgroundColor: color.panel },
  body: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 4 },
  card: { marginVertical: 4 },
  row: { backgroundColor: color.raised },
  field: {
    height: 52,
    justifyContent: 'center',
    paddingHorizontal: 14,
    borderRadius: 16,
    borderWidth: 1,
    borderColor: 'transparent',
    backgroundColor: color.raised,
  },
  fieldError: { borderColor: color.danger },
  input: { color: color.fg, fontFamily: font.regular, fontSize: 15 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  secondary: { height: 52, borderRadius: 26, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 15 },
  remove: { color: color.danger, fontFamily: font.semibold, fontSize: 15 },
});
