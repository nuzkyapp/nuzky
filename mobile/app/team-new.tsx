import { useRouter } from 'expo-router';
import { Check, X } from 'lucide-react-native';
import { useState } from 'react';
import { KeyboardAvoidingView, Linking, Platform, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { fail, message } from '../src/engine';
import { useOnline } from '../src/settings';
import { teams, useTeams } from '../src/teams';
import { color, field, font } from '../src/theme';
import { Button, GlassButton, NavBar } from '../src/ui';

const TERMS = 'https://nuzky.app/terms';
const SHARED = ['Logos, music, templates, fonts and filters', 'Caption styles and the rules the AI follows', '1 GB for the team, free'];

/** Makes a team: its name, what a team is for, and that videos never go to it. What it starts with is chosen next. */
export default function TeamNew() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const { online } = useOnline();
  const signedIn = useTeams((s) => !!s.view?.account);
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const reason = !signedIn
    ? 'Sign in to your Nuzky account first.'
    : !online
      ? 'Connect to the internet to make a team.'
      : !name.trim()
        ? 'Name the team first.'
        : null;
  const make = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      const team = await teams.create(name.trim().replace(/\s+/g, ' '));
      router.replace({ pathname: '/team-add', params: { team: team.id, first: '1' } });
    } catch (e) {
      setError(message(e));
      setBusy(false);
    }
  };
  return (
    <KeyboardAvoidingView behavior={Platform.OS === 'ios' ? 'padding' : undefined} style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={X} label="Close" onPress={() => router.back()} />} title="New team" />
      <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={styles.content}>
        <TextInput
          value={name}
          onChangeText={setName}
          onSubmitEditing={() => !reason && void make()}
          placeholder="Team name"
          placeholderTextColor={color.muted}
          accessibilityLabel="Team name"
          autoFocus
          maxLength={60}
          returnKeyType="done"
          keyboardAppearance="dark"
          selectionColor={color.accent}
          style={styles.input}
        />
        {error && (
          <Text accessibilityRole="alert" style={styles.error}>
            {error}
          </Text>
        )}
        <Text style={styles.title}>Everyone in the team has</Text>
        {SHARED.map((line) => (
          <View key={line} style={styles.line}>
            <Check size={16} color={color.ok} strokeWidth={2.5} />
            <Text style={styles.text}>{line}</Text>
          </View>
        ))}
        <Text style={styles.text}>Videos are never shared. Your projects stay yours, and nobody in the team sees them.</Text>
      </ScrollView>
      <View style={[styles.foot, { paddingBottom: Math.max(insets.bottom, 16) }]}>
        <Text style={styles.terms}>
          By making a team you agree to the{' '}
          <Text accessibilityRole="link" onPress={() => Linking.openURL(TERMS).catch(fail)} style={styles.link}>
            terms for teams
          </Text>
          .
        </Text>
        <Button label={busy ? 'Making the team…' : 'Make team'} disabled={busy} reason={reason} onPress={make} />
      </View>
    </KeyboardAvoidingView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, paddingBottom: 20, gap: 12 },
  input: { ...field.box, height: 52, paddingHorizontal: 16, color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 15, paddingTop: 8 },
  line: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  text: { flexShrink: 1, color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  foot: { gap: 12, paddingTop: 12, paddingHorizontal: 20, borderTopWidth: 1, borderTopColor: color.hairline },
  terms: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  link: { color: color.accent, fontFamily: font.semibold },
});
