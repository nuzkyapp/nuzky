import { useRouter } from 'expo-router';
import { ChevronDown, Circle, CircleCheck } from 'lucide-react-native';
import { useEffect, useState, type ReactNode } from 'react';
import { Alert, Linking, Pressable, StyleSheet, Text, View } from 'react-native';

import { showActionSheet } from '../src/ActionSheet';
import { AI_TINTS, AiMark } from '../src/components/AiMarks';
import {
  WAIT,
  aiReady,
  askConsent,
  chooseEffort,
  chooseModel,
  editWith,
  effortOf,
  loadModels,
  loadStatus,
  modelName,
  planReady,
  providerOf,
  providerReady,
  signIn,
  signOut,
  useAi,
  type KeyProvider,
} from '../src/ai';
import { message, useEngine } from '../src/engine';
import { say } from '../src/Messages';
import { useOnline, useSettings } from '../src/settings';
import { color, font } from '../src/theme';
import { FitSheet, Segmented } from '../src/ui';
import { EFFORTS, effortLabel } from '../../src/lib/efforts';

const KEY_OPTIONS: { provider: KeyProvider; title: string; company: string }[] = [
  { provider: 'claude', title: 'Claude', company: 'Anthropic' },
  { provider: 'openrouter', title: 'OpenRouter', company: 'OpenRouter' },
];
const CHATGPT_USAGE = 'https://chatgpt.com/settings/usage';

export default function AiPicker() {
  const router = useRouter();
  const status = useAi((s) => s.status);
  const keys = useAi((s) => s.keys);
  const models = useAi((s) => s.models);
  const model = useSettings((s) => s.aiModel);
  const chosenEfforts = useSettings((s) => s.aiChoices);
  const working = useAi((s) => !!s.turn);
  const { online } = useOnline();
  const [signingIn, setSigningIn] = useState(false);
  const chatGptReady = planReady(status);
  const ready = aiReady({ status, keys });
  const hasModels = models !== null;
  const provider = providerOf(model);
  const chosen = providerReady(provider, { status, keys }) ? provider : null;
  const choices = models?.filter((m) => providerOf(m.slug) === (chosen ?? 'chatgpt')) ?? [];
  const { effort, efforts } = effortOf(models, model, chosenEfforts);

  useEffect(() => {
    loadStatus().catch(() => {});
  }, []);
  useEffect(() => {
    if (ready && online && !hasModels) loadModels();
  }, [ready, online, hasModels]);

  const openKey = (provider: KeyProvider) => router.push({ pathname: '/ai-key', params: { provider } });

  const pickKey = async (provider: KeyProvider) => {
    if (working) return say(WAIT);
    if (!(await askConsent(provider))) return;
    if (keys?.[provider].key) editWith(provider);
    else openKey(provider);
  };

  const startSignIn = async (anotherAccount: boolean) => {
    setSigningIn(true);
    const why = await signIn(anotherAccount).catch((e) => message(e));
    setSigningIn(false);
    if (why) Alert.alert("Signing in didn't work", why);
  };

  const pickChatGpt = async () => {
    if (working) return say(WAIT);
    if (!(await askConsent('chatgpt'))) return;
    if (chatGptReady) editWith('chatgpt');
    else await startSignIn(status?.state === 'signedIn');
  };

  const openUsage = () => Linking.openURL(CHATGPT_USAGE).catch((e) => useEngine.setState({ error: message(e) }));

  const chatGptAccount = () => {
    const out = () => signOut().catch((e) => Alert.alert("Couldn't sign out", message(e)));
    const options = online ? ['Manage usage', 'Use another account', 'Sign out', 'Cancel'] : ['Sign out', 'Cancel'];
    const pick = (i: number) => {
      if (options[i] === 'Manage usage') openUsage();
      else if (options[i] === 'Use another account') startSignIn(true);
      else if (options[i] === 'Sign out') out();
    };
    const title = status?.state === 'signedIn' ? (status.email ?? 'ChatGPT') : 'ChatGPT';
    showActionSheet({ options, cancelButtonIndex: options.length - 1, destructiveButtonIndex: options.indexOf('Sign out'), title }, pick);
  };

  const openModels = () => {
    if (!choices.length) return;
    const labels = choices.map((m) => m.displayName);
    const pick = (i: number) => i < choices.length && chooseModel(choices[i].slug);
    showActionSheet({ options: [...labels, 'Cancel'], cancelButtonIndex: labels.length, title: 'Model' }, pick);
  };

  const chatGptDetail =
    status?.state === 'signedIn'
      ? status.plan
        ? `Your ChatGPT plan${status.email ? ` · ${status.email}` : ''}`
        : "ChatGPT hasn't allowed Nuzky to use your plan. Tap to sign in again."
      : status?.notice === 'notRevoked'
        ? "Signed out here, but Nuzky couldn't reach ChatGPT to end the sign-in there."
        : status?.notice === 'ended'
          ? 'Your sign-in ended. Sign in again.'
          : online
            ? 'Sign in with your ChatGPT account'
            : 'Sign in when you are online';

  return (
    <FitSheet title="Who edits for you">
      <View style={styles.content}>
        <Text style={styles.body}>
          What you ask, the pictures you attach, the transcript and the frames the AI checks go to Anthropic for Claude, to OpenAI for
          ChatGPT, or to OpenRouter and a company that runs the model you choose there. Your videos stay on this phone.
        </Text>
        {KEY_OPTIONS.map(({ provider, title, company }) => {
          const kept = keys?.[provider];
          return (
            <Option
              key={provider}
              title={title}
              mark={<AiMark provider={provider} />}
              detail={kept?.key ? `Your ${company} API key ${kept.hint ?? ''}` : `Add your ${company} API key`}
              tint={AI_TINTS[provider]}
              chosen={chosen === provider}
              onPress={() => pickKey(provider)}
              more={kept?.key ? { label: 'Key', onPress: () => openKey(provider) } : undefined}
            />
          );
        })}
        <Option
          title="ChatGPT"
          mark={<AiMark provider="chatgpt" size={19} />}
          detail={chatGptDetail}
          tint={AI_TINTS.chatgpt}
          chosen={chosen === 'chatgpt'}
          disabled={signingIn || (!chatGptReady && !online)}
          onPress={pickChatGpt}
          more={
            status?.state === 'signedIn'
              ? { label: 'Account', onPress: chatGptAccount }
              : status?.notice === 'notRevoked'
                ? { label: 'End it', onPress: openUsage }
                : undefined
          }
        />
        {(ready || choices.length > 0) && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Model"
            disabled={!choices.length}
            onPress={openModels}
            style={[styles.modelRow, !choices.length && styles.dim]}>
            <Text style={styles.modelLabel}>Model</Text>
            <View style={styles.modelValue}>
              <Text style={styles.muted}>{modelName(models, model) ?? (ready && online ? 'Loading…' : '')}</Text>
              <ChevronDown size={14} color={color.muted} />
            </View>
          </Pressable>
        )}
        {efforts.length > 0 && effort && (
          <View style={styles.effort}>
            <View style={styles.effortHead}>
              <Text style={styles.modelLabel}>Effort</Text>
              <Text accessibilityLiveRegion="polite" style={styles.hint}>
                {EFFORTS[effort]?.hint}
              </Text>
            </View>
            <Segmented
              label="Effort"
              fill
              value={effort}
              options={efforts.map((e) => ({ value: e, label: EFFORTS[e]?.short ?? effortLabel(e) }))}
              onChange={chooseEffort}
              segmentStyle={styles.effortSegment}
            />
          </View>
        )}
      </View>
    </FitSheet>
  );
}

function Option({
  title,
  detail,
  tint,
  chosen,
  disabled,
  onPress,
  more,
  mark,
}: {
  title: string;
  detail: string;
  tint: string;
  chosen: boolean;
  disabled?: boolean;
  onPress: () => void;
  more?: { label: string; onPress: () => void };
  mark: ReactNode;
}) {
  return (
    <Pressable
      accessibilityRole="radio"
      accessibilityState={{ selected: chosen, disabled }}
      disabled={disabled}
      onPress={onPress}
      style={[styles.option, chosen && styles.optionOn, disabled && styles.dim]}>
      <View style={[styles.icon, { backgroundColor: tint }]}>{mark}</View>
      <View style={styles.text}>
        <Text style={styles.optionTitle}>{title}</Text>
        <Text style={styles.optionDetail} numberOfLines={3}>
          {detail}
        </Text>
      </View>
      {more && (
        <Pressable accessibilityRole="button" accessibilityLabel={`${title} ${more.label}`} onPress={more.onPress} style={styles.more}>
          <Text style={styles.moreLabel}>{more.label}</Text>
        </Pressable>
      )}
      {chosen ? <CircleCheck size={22} color={color.accent} /> : <Circle size={22} color={color.muted} />}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, gap: 12 },
  body: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 4, paddingBottom: 4 },
  option: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    padding: 14,
    borderRadius: 20,
    backgroundColor: color.raised,
    borderWidth: 1.5,
    borderColor: 'transparent',
  },
  optionOn: { backgroundColor: '#2997ff14', borderColor: color.accent },
  icon: { width: 36, height: 36, borderRadius: 10, alignItems: 'center', justifyContent: 'center' },
  text: { flex: 1, gap: 2 },
  optionTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  optionDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  more: { height: 44, justifyContent: 'center', paddingHorizontal: 4 },
  moreLabel: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
  modelRow: {
    height: 52,
    borderRadius: 20,
    backgroundColor: color.raised,
    paddingHorizontal: 16,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
  },
  effort: { borderRadius: 20, backgroundColor: color.raised, paddingHorizontal: 12, paddingTop: 14, paddingBottom: 12, gap: 12 },
  effortHead: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12, paddingHorizontal: 4 },
  effortSegment: { minHeight: 38 },
  hint: { flexShrink: 1, color: color.muted, fontFamily: font.regular, fontSize: 12, textAlign: 'right' },
  modelLabel: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  modelValue: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  muted: { color: color.muted, fontFamily: font.regular, fontSize: 15 },
  dim: { opacity: 0.35 },
});
