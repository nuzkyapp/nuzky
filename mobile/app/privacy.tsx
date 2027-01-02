import { useFocusEffect, useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useCallback, useState } from 'react';
import { Alert, Linking, ScrollView, StyleSheet, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { checkAccount, useAccount } from '../src/account';
import { loadStatus, planReady, useAi } from '../src/ai';
import { loadElevenLabs, useElevenLabs } from '../src/elevenlabs';
import { message, useEngine } from '../src/engine';
import { SHARED, deleteTelemetry, refreshTelemetry, setTelemetry, useTelemetry } from '../src/telemetry';
import { useHasTeams, useTeamsOffered } from '../src/teams';
import { color } from '../src/theme';
import { GlassButton, Group, NavBar, Row } from '../src/ui';

const POLICY = 'https://nuzky.app/privacy';

/** What Nuzky may send its author, everything else that leaves the phone, to whom and whether it does now, then what
 * stays. Each new network destination of the phone's engine belongs here. */
export default function Privacy() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const status = useAi((s) => s.status);
  const keys = useAi((s) => s.keys);
  const account = useAccount((s) => s.status);
  const labs = useElevenLabs((s) => s.account);
  useFocusEffect(
    useCallback(() => {
      loadStatus().catch(() => {});
      checkAccount().catch(() => {});
      loadElevenLabs();
      refreshTelemetry().catch(() => {});
    }, []),
  );
  const ai = () => router.push('/ai-picker');
  const signedIn = account?.state === 'signedIn';
  const inTeams = useHasTeams();
  const offered = useTeamsOffered();
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back to Settings" onPress={() => router.back()} />} title="Privacy" />
      <ScrollView contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}>
        <Improve />
        <Group title="Goes online">
          <Row
            label="Claude"
            detail="Anthropic gets your messages, the pictures you attach, your style, the transcript and the frames Claude checks, with your API key."
            value={keys?.claude.key ? 'On' : 'Off'}
            onPress={ai}
          />
          <Row
            label="OpenRouter"
            detail="OpenRouter and the company that runs your model get the same, with your API key and a random number for the chat. When you or AI have a sound made, OpenRouter and Google or ByteDance get its description."
            value={keys?.openrouter.key ? 'On' : 'Off'}
            onPress={ai}
          />
          <Row
            label="ChatGPT"
            detail="OpenAI gets your messages, the pictures you attach, your style, the transcript and the frames ChatGPT checks."
            value={planReady(status) ? 'On' : 'Off'}
            onPress={ai}
          />
          <Row
            label="ElevenLabs"
            detail="With your API key, ElevenLabs gets what you have made there: a sound's description, the text to read, the speech to dub and, once you choose it for captions, the sound of your recordings."
            value={labs ? 'On' : 'Off'}
            onPress={() => router.push('/elevenlabs')}
          />
          <Row
            label="Nuzky account"
            detail="account.nuzky.app gets your email, the names and network addresses of your devices, Your style and your caption styles, while you are signed in. Signed in with Google, your picture comes from googleusercontent.com. Projects go straight between your own devices."
            value={signedIn ? 'On' : 'Off'}
            onPress={() => router.push('/account')}
          />
          {offered && (
            <Row
              label="Teams"
              detail="account.nuzky.app keeps what you add to a team, with your name: images, music and sounds, fonts, filters, caption styles, templates and the rules of its style. The people in the team get it, and see your name and email. Somebody you invite gets an email. Videos and projects never go to a team."
              value={inTeams ? 'On' : 'Off'}
              onPress={() => router.push('/account')}
            />
          )}
          <Row label="Pictures from the web" detail="When AI adds one, the site it names gets a request for it." />
          <Row label="Model downloads" detail="Hugging Face or GitHub, when a feature needs a model." />
          <Row
            label="Sound library"
            detail="Openverse, or Freesound with your key, gets the words you search for, and a sound's own site the request for it."
          />
          <Row
            label="Reports you send"
            detail={`account.nuzky.app gets a crash report${offered ? ', an AI answer or something in a team' : ' or an AI answer'} you report, when you send it. A problem report goes where you share it.`}
          />
        </Group>
        <Group title="Stays on this phone">
          <Row label="Videos, projects and transcripts" detail="Captions, faces, cutting and export all run here, and so do the voices on this phone, unless you choose ElevenLabs." />
        </Group>
        <Group>
          <Row label="Privacy policy" onPress={() => Linking.openURL(POLICY).catch((e) => useEngine.setState({ error: message(e) }))} />
        </Group>
      </ScrollView>
    </View>
  );
}

/** Help improve Nuzky: the two switches, what was sent, and deleting it from the server. */
function Improve() {
  const router = useRouter();
  const status = useTelemetry((s) => s.status);
  const [deleting, setDeleting] = useState(false);
  if (!status) return null;
  const { problems, conversations, sent } = status;
  const nothing = sent === 0 ? 'Nothing yet' : undefined;
  const askDelete = () =>
    Alert.alert('Delete everything this phone sent?', "It goes from Nuzky's server, and both choices turn off.", [
      { text: 'Cancel', style: 'cancel' },
      {
        text: 'Delete',
        style: 'destructive',
        onPress: async () => {
          setDeleting(true);
          await deleteTelemetry();
          setDeleting(false);
        },
      },
    ]);
  return (
    <Group title="Help improve Nuzky">
      <Row {...SHARED.problems} toggle={{ value: problems, onChange: (on) => setTelemetry(on, conversations) }} />
      <Row {...SHARED.conversations} toggle={{ value: conversations, onChange: (on) => setTelemetry(problems, on) }} />
      <Row label="What was sent" value={nothing} disabled={!!nothing} onPress={() => router.push('/sent')} />
      <Row label="Delete what was sent" value={deleting ? 'Deleting…' : nothing} disabled={!!nothing || deleting} onPress={askDelete} />
    </Group>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, gap: 20 },
});
