import { useFocusEffect, useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useCallback } from 'react';
import { Linking, ScrollView, StyleSheet, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { loadStatus, planReady, useAi } from '../src/ai';
import { message, useEngine } from '../src/engine';
import { color } from '../src/theme';
import { GlassButton, Group, NavBar, Row } from '../src/ui';

const POLICY = 'https://nuzky.app/privacy';

/** Everything that leaves the phone, to whom and whether it does now, then what stays. Each new network destination of
 * the phone's engine belongs here. */
export default function Privacy() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const status = useAi((s) => s.status);
  const claude = useAi((s) => s.claude);
  useFocusEffect(
    useCallback(() => {
      loadStatus().catch(() => {});
    }, []),
  );
  const ai = () => router.push('/ai-picker');
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back to Settings" onPress={() => router.back()} />} title="Privacy" />
      <ScrollView contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}>
        <Group title="Goes online">
          <Row
            label="Claude"
            detail="Anthropic gets your messages, the pictures you attach, your style, the transcript and the frames Claude checks, with your API key."
            value={claude?.key ? 'On' : 'Off'}
            onPress={ai}
          />
          <Row
            label="ChatGPT"
            detail="OpenAI gets your messages, the pictures you attach, your style, the transcript and the frames ChatGPT checks."
            value={planReady(status) ? 'On' : 'Off'}
            onPress={ai}
          />
          <Row label="Pictures from the web" detail="When AI adds one, the site it names gets a request for it." />
          <Row label="Model downloads" detail="Hugging Face or GitHub, when a feature needs a model." />
          <Row label="Sound library" detail="Openverse gets the words you search for, and a sound's own site the request for it." />
        </Group>
        <Group title="Stays on this phone">
          <Row label="Videos, projects and transcripts" detail="Captions, faces, cutting and export all run here." />
          <Row label="How you use Nuzky" detail="No analytics and no crash reports. A problem report goes only where you share it." />
        </Group>
        <Group>
          <Row label="Privacy policy" onPress={() => Linking.openURL(POLICY).catch((e) => useEngine.setState({ error: message(e) }))} />
        </Group>
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, gap: 20 },
});
