import { useLocalSearchParams, useRouter } from 'expo-router';
import { useEffect } from 'react';
import { Linking, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { NAMES, answerConsent } from '../src/ai';
import { message, useEngine } from '../src/engine';
import type { AiProvider } from '../src/settings';
import { color, font, liquidGlass } from '../src/theme';
import { Button, SheetHeader } from '../src/ui';

const COMPANY: Record<AiProvider, { name: string; policy: string }> = {
  claude: { name: 'Anthropic', policy: 'https://www.anthropic.com/legal/privacy' },
  chatgpt: { name: 'OpenAI', policy: 'https://openai.com/policies/privacy-policy' },
};

const SENT = [
  'What you write and the pictures you attach',
  'Your editing style',
  'The transcript of the project',
  'Frames of the video the AI looks at',
];

/** Asks once for each AI company, before a sign-in, a key or the first message, whether what the AI needs may go to it. */
export default function AiConsent() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const { provider } = useLocalSearchParams<{ provider: AiProvider }>();
  const { name, policy } = COMPANY[provider];
  // Closing the sheet any other way is no.
  useEffect(() => () => answerConsent(provider, false), [provider]);
  const agree = () => {
    router.back();
    answerConsent(provider, true);
  };
  return (
    <View style={{ paddingBottom: liquidGlass ? 0 : insets.bottom + 16 }}>
      <View style={[styles.backdrop, { bottom: -insets.bottom }]} />
      <SheetHeader title={`Send to ${name}?`} grabber={false} onClose={() => router.back()} />
      <View style={styles.content}>
        <Text style={styles.text}>
          To edit with {NAMES[provider]}, Nuzky sends this to {name} when you write to the AI:
        </Text>
        <View style={styles.list}>
          {SENT.map((line) => (
            <View key={line} style={styles.line}>
              <Text style={styles.text}>•</Text>
              <Text style={[styles.text, styles.flex]}>{line}</Text>
            </View>
          ))}
        </View>
        <Text style={styles.text}>Your videos and their sound stay on this phone.</Text>
        <Button label="Agree" onPress={agree} />
        <Button kind="raised" label="Not now" onPress={() => router.back()} />
        <Pressable
          accessibilityRole="link"
          onPress={() => Linking.openURL(policy).catch((e) => useEngine.setState({ error: message(e) }))}
          style={styles.policy}>
          <Text style={styles.link}>{name}&apos;s privacy policy</Text>
        </Pressable>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 20, gap: 12 },
  backdrop: { position: 'absolute', top: 0, left: 0, right: 0, backgroundColor: color.panel },
  flex: { flex: 1 },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  list: { gap: 4 },
  line: { flexDirection: 'row', gap: 10 },
  policy: { minHeight: 44, alignItems: 'center', justifyContent: 'center' },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 15 },
});
