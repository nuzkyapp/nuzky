import { useLocalSearchParams, useRouter } from 'expo-router';
import { useEffect } from 'react';
import { Linking, Pressable, StyleSheet, Text, View } from 'react-native';

import { answerConsent } from '../src/ai';
import { message, useEngine } from '../src/engine';
import type { AiProvider } from '../src/settings';
import { color, font } from '../src/theme';
import { Button, FitSheet } from '../src/ui';

const COMPANY: Record<AiProvider, { name: string; policy: string; gets: string }> = {
  claude: { name: 'Anthropic', policy: 'https://www.anthropic.com/legal/privacy', gets: 'Anthropic gets' },
  openrouter: {
    name: 'OpenRouter',
    policy: 'https://openrouter.ai/privacy',
    gets: 'OpenRouter and the company that runs your model get',
  },
  chatgpt: { name: 'OpenAI', policy: 'https://openai.com/policies/privacy-policy', gets: 'OpenAI gets' },
};

const SOUNDS = 'only its description is sent, to OpenRouter and the company whose AI makes it.';

/** Asks once for each AI company, before a sign-in, a key or the first message, whether what the AI needs may go to it. */
export default function AiConsent() {
  const router = useRouter();
  const { provider, use } = useLocalSearchParams<{ provider: AiProvider; use?: 'sounds' }>();
  const { name, policy, gets } = COMPANY[provider];
  // Closing the sheet any other way is no.
  useEffect(() => () => answerConsent(provider, false), [provider]);
  const agree = () => {
    router.back();
    answerConsent(provider, true);
  };
  return (
    <FitSheet title={`Send to ${name}?`}>
      <View style={styles.content}>
        {use === 'sounds' && <Text style={styles.text}>To make a sound, {SOUNDS}</Text>}
        <Text style={styles.text}>
          {use === 'sounds' && 'If you also edit with OpenRouter: '}
          {gets} your messages and pictures, editing style, the transcript and some video frames. The videos stay on this phone.
        </Text>
        {provider === 'openrouter' && use !== 'sounds' && <Text style={styles.text}>When you have a sound made, {SOUNDS}</Text>}
        <Button label="Agree" onPress={agree} />
        <Button kind="raised" label="Not now" onPress={() => router.back()} />
        <Pressable
          accessibilityRole="link"
          onPress={() => Linking.openURL(policy).catch((e) => useEngine.setState({ error: message(e) }))}
          style={styles.policy}>
          <Text style={styles.link}>{name}&apos;s privacy policy</Text>
        </Pressable>
      </View>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 20, gap: 12 },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  policy: { minHeight: 44, alignItems: 'center', justifyContent: 'center' },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 15 },
});
