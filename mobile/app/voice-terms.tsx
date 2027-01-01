import { useRouter } from 'expo-router';
import { useEffect } from 'react';
import { Linking, StyleSheet, Text, View } from 'react-native';

import { fail } from '../src/engine';
import { color, font } from '../src/theme';
import { Button, FitSheet, SheetScroll } from '../src/ui';
import { answerTerms, useVoices } from '../src/voices';

/** What a voice must not be used for and what its user has to do, to agree to before it is downloaded. */
export default function VoiceTerms() {
  const router = useRouter();
  const voice = useVoices((s) => s.asking?.voice);
  const gone = !voice;
  // Closing the sheet any way but by Agree is a no.
  useEffect(() => () => answerTerms(false), []);
  useEffect(() => {
    if (gone && router.canGoBack()) router.back();
  }, [gone, router]);
  const terms = voice?.terms;
  if (!terms) return null;
  return (
    <FitSheet title={`Terms of the voice ${voice.name}`}>
      <SheetScroll upTo={0.5} style={styles.content}>
        {voice.caution && <Text style={styles.body}>{voice.caution}</Text>}
        <Text style={styles.duty}>{terms.duty} What it says is your responsibility.</Text>
        <Text accessibilityRole="header" style={styles.head}>
          Never use it for
        </Text>
        <View style={styles.uses}>
          {terms.forbidden.map((use) => (
            <View key={use} style={styles.use}>
              <View style={styles.dot} />
              <Text style={styles.useText}>{use}</Text>
            </View>
          ))}
        </View>
        <Text style={styles.body}>
          This is a summary. What counts is the{' '}
          <Text accessibilityRole="link" onPress={() => Linking.openURL(terms.url).catch(fail)} style={styles.link}>
            {terms.name} licence
          </Text>
          .
        </Text>
      </SheetScroll>
      <View style={styles.footer}>
        <Button label="Agree and download" onPress={() => answerTerms(true)} />
      </View>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 20, gap: 12 },
  footer: { paddingHorizontal: 20, paddingTop: 16 },
  duty: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  body: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  head: { color: color.fg, fontFamily: font.semibold, fontSize: 15, paddingTop: 4 },
  uses: { gap: 8 },
  use: { flexDirection: 'row', gap: 10 },
  dot: { width: 4, height: 4, borderRadius: 2, marginTop: 8, backgroundColor: color.muted },
  useText: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
  link: { color: color.accent },
});
