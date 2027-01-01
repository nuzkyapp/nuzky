import { useLocalSearchParams, useNavigation, useRouter } from 'expo-router';
import { useState } from 'react';
import { Pressable, StyleSheet, Text, TextInput, View } from 'react-native';

import { message } from '../src/engine';
import { say } from '../src/Messages';
import { useOnline } from '../src/settings';
import { teams } from '../src/teams';
import { TeamScreen, useTeam, useTeamItems } from '../src/team/parts';
import { choice, color, field, font } from '../src/theme';
import { Button } from '../src/ui';

const REASONS = ['Offensive', 'Harmful', 'Shared without the rights', 'Something else'];
const MAX_CHARS = 1000;

/** Report of something a team shares, or of the team itself, to Nuzky's author, who can take it away or block the team. */
export default function TeamReport() {
  const router = useRouter();
  const navigation = useNavigation();
  const { online } = useOnline();
  const { team: id, item: itemId } = useLocalSearchParams<{ team: string; item?: string }>();
  const team = useTeam(id);
  const items = useTeamItems(id);
  const item = items?.find((entry) => entry.item.id === itemId)?.item;
  const [reason, setReason] = useState<string | null>(null);
  const [text, setText] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const name = item?.name ?? team?.team.name ?? '';
  const send = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await teams.report(id, itemId ?? null, [reason, text.trim()].filter(Boolean).join(': '));
      if (navigation.isFocused()) router.back();
      say('Report sent. Thank you!');
    } catch (e) {
      setError(message(e));
      setBusy(false);
    }
  };
  return (
    <TeamScreen team={team} title={itemId ? 'Report it' : 'Report the team'} loading={!items} note={false}>
      <Text style={styles.title}>What is wrong with {name}?</Text>
      <View accessibilityRole="radiogroup" style={styles.reasons}>
        {REASONS.map((label) => (
          <Pressable
            key={label}
            accessibilityRole="radio"
            accessibilityState={{ checked: reason === label }}
            onPress={() => setReason(label)}
            style={[styles.reason, choice.chip, reason === label && choice.on]}>
            <Text style={[styles.reasonLabel, choice.label, reason === label && choice.labelOn]}>{label}</Text>
          </Pressable>
        ))}
      </View>
      <TextInput
        value={text}
        onChangeText={setText}
        multiline
        maxLength={MAX_CHARS}
        placeholder="Say more, if it helps"
        placeholderTextColor={color.muted}
        accessibilityLabel="More about it"
        keyboardAppearance="dark"
        selectionColor={color.accent}
        style={styles.input}
      />
      {error && (
        <Text accessibilityRole="alert" style={styles.error}>
          {error}
        </Text>
      )}
      <Text style={styles.text}>
        It goes to Nuzky&apos;s author with your account and the name of what you report, not to the team. To stop seeing what a team shares, leave it.
      </Text>
      <Button
        label={busy ? 'Sending…' : 'Send report'}
        disabled={busy}
        reason={!reason ? 'Choose what is wrong first.' : online ? null : 'Connect to the internet to send it.'}
        onPress={send}
      />
    </TeamScreen>
  );
}

const styles = StyleSheet.create({
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  reasons: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  reason: { minHeight: 40, borderRadius: 20, paddingHorizontal: 16, justifyContent: 'center' },
  reasonLabel: { fontFamily: font.medium, fontSize: 14 },
  input: { ...field.box, minHeight: 100, padding: 14, paddingTop: 14, color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21, textAlignVertical: 'top' },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
