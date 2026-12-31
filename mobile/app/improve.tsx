import { useRouter } from 'expo-router';
import { useEffect, useRef, useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { say } from '../src/Messages';
import { SHARED, notNow, setTelemetry } from '../src/telemetry';
import { color, font } from '../src/theme';
import { Button, FitSheet, Group, Row, SheetScroll } from '../src/ui';

/** The question Nuzky asks once: what it may send its author, both off. Closing it any other way than Share keeps both
 * off, and it does not come back by itself. */
export default function Improve() {
  const router = useRouter();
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
    <FitSheet title="Can you help me make Nuzky better?" closeLabel="Don't share">
      <SheetScroll upTo={0.55} style={styles.content}>
        <Text style={styles.text}>I build it alone and can only test it on my phone.</Text>
        <Text style={styles.signed}>Tomáš Mach, author of Nuzky</Text>
        <Group style={styles.choices}>
          <Row
            label={SHARED.problems.label}
            detail="Crashes, errors and the features you use."
            toggle={{ value: problems, onChange: setProblems }}
          />
          <Row
            label={SHARED.conversations.label}
            detail="What you write to the AI and what it answers."
            toggle={{ value: conversations, onChange: setConversations }}
          />
          <Row label="See exactly what is sent" onPress={() => router.push('/report-example')} />
        </Group>
      </SheetScroll>
      <View style={styles.footer}>
        <Button label="Share" reason={problems || conversations ? null : 'Turn on what Nuzky may send first.'} onPress={share} />
        <Button kind="raised" label="Don't share" onPress={() => router.back()} />
      </View>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 20, paddingBottom: 8, gap: 8 },
  // On a sheet the group's surface does not show, so its rows start where the text does.
  choices: { marginHorizontal: -16 },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  signed: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  footer: { paddingTop: 12, paddingHorizontal: 20, gap: 10 },
});
