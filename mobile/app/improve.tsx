import { useRouter } from 'expo-router';
import { useEffect, useRef, useState } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { say } from '../src/Messages';
import { SHARED, notNow, setTelemetry } from '../src/telemetry';
import { color, font, liquidGlass } from '../src/theme';
import { Button, Group, Row, SheetHeader } from '../src/ui';

/** The question Nuzky asks once: what it may send its author, both off. Closing it any other way than Share keeps both
 * off, and it does not come back by itself. */
export default function Improve() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const [problems, setProblems] = useState(false);
  const [conversations, setConversations] = useState(false);
  const shared = useRef(false);
  useEffect(
    () => () => {
      if (!shared.current) notNow();
    },
    [],
  );

  const share = async () => {
    if (shared.current) return;
    shared.current = true;
    if (!(await setTelemetry(problems, conversations))) return void (shared.current = false);
    say('Thank you! Change it any time in Settings, Privacy.');
    router.back();
  };

  return (
    <View collapsable={false} style={[styles.sheet, !liquidGlass && { paddingBottom: insets.bottom }]}>
      <SheetHeader title="Can you help me make Nuzky better?" grabber={false} closeLabel="Don't share" onClose={() => router.back()} />
      <ScrollView contentContainerStyle={styles.content}>
        <Text style={styles.text}>
          I build Nuzky alone in my free time and can only test it on my own videos and my own phones. To make it work well for you too, I
          need to see where it breaks on other phones and how people really use it.
        </Text>
        <Text style={styles.small}>Tomáš Mach, author of Nuzky</Text>
        <Group style={styles.choices}>
          <Row {...SHARED.problems} toggle={{ value: problems, onChange: setProblems }} />
          <Row {...SHARED.conversations} toggle={{ value: conversations, onChange: setConversations }} />
        </Group>
        <Text style={styles.small}>
          What you share is never tied to your name, email or account. You can see it, stop it and delete it in Settings, Privacy.
        </Text>
      </ScrollView>
      <View style={styles.footer}>
        <Button label="Share" reason={problems || conversations ? null : 'Turn on what Nuzky may send first.'} onPress={share} />
        <Button kind="raised" label="Don't share" onPress={() => router.back()} />
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  sheet: { flex: 1, backgroundColor: color.panel },
  content: { paddingHorizontal: 20, paddingBottom: 16, gap: 14 },
  // On a sheet the group's surface does not show, so its rows start where the text does.
  choices: { marginHorizontal: -16 },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  small: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  footer: { paddingTop: 12, paddingHorizontal: 20, paddingBottom: 16, gap: 10, borderTopWidth: 1, borderColor: color.hairline },
});
