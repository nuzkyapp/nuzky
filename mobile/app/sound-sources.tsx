import { useEffect, useState } from 'react';
import { Linking, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';

import type { SoundSettings } from '../../src/lib/types';
import { KeyState } from '../src/components/KeyState';
import { call, message, useEngine } from '../src/engine';
import { useKeyCheck } from '../src/keyCheck';
import { color, field, font } from '../src/theme';
import { Button, FitSheet, Group, Row } from '../src/ui';

const KEYS = 'https://freesound.org/apiv2/apply/';

/** Where the sound library searches: Openverse, or for effects Freesound with the user's own key. */
export default function SoundSources() {
  const [settings, setSettings] = useState<SoundSettings | null>(null);
  const [key, setKey] = useState('');
  const [error, setError] = useState<string | null>(null);

  useKeyCheck('freesound', !!settings?.hasKey);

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
    <FitSheet title="Where to search">
      <View style={styles.content}>
        <Text style={styles.body}>
          Openverse finds free music and sounds (CC0 and CC BY). Only what you type is sent.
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
          Freesound needs your own API key, free for non-commercial use.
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
            <KeyState whose="freesound" />
            {error && <Text style={styles.error}>{error}</Text>}
            <Pressable accessibilityRole="button" onPress={() => save(false, '')} style={styles.secondary}>
              <Text style={styles.remove}>Remove key</Text>
            </Pressable>
          </>
        )}
      </View>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, gap: 12 },
  body: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 4 },
  card: { marginVertical: 4 },
  row: { backgroundColor: color.raised },
  field: {
    ...field.box,
    height: 52,
    justifyContent: 'center',
    paddingHorizontal: 14,
  },
  fieldError: { borderColor: color.danger },
  input: { color: color.fg, fontFamily: font.regular, fontSize: 15 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  secondary: { height: 52, borderRadius: 26, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 15 },
  remove: { color: color.danger, fontFamily: font.semibold, fontSize: 15 },
});
