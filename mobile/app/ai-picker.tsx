import { useRouter } from 'expo-router';
import { ChevronDown, Circle, CircleCheck } from 'lucide-react-native';
import { useEffect, useState, type ReactNode } from 'react';
import { Alert, Linking, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { showActionSheet } from '../src/ActionSheet';
import { ChatGptMark, ClaudeMark } from '../src/components/AiMarks';
import {
  WAIT,
  askConsent,
  chooseEffort,
  chooseModel,
  editWith,
  effortOf,
  isClaude,
  loadModels,
  loadStatus,
  modelName,
  planReady,
  signIn,
  signOut,
  useAi,
} from '../src/ai';
import { message, useEngine } from '../src/engine';
import { say } from '../src/Messages';
import { useOnline, useSettings } from '../src/settings';
import { color, font, liquidGlass } from '../src/theme';
import { Segmented, SheetHeader } from '../src/ui';
import { EFFORTS, effortLabel } from '../../src/lib/efforts';

const CHATGPT_USAGE = 'https://chatgpt.com/settings/usage';

export default function AiPicker() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const status = useAi((s) => s.status);
  const claude = useAi((s) => s.claude);
  const models = useAi((s) => s.models);
  const model = useSettings((s) => s.aiModel);
  const chosenEfforts = useSettings((s) => s.aiChoices);
  const working = useAi((s) => !!s.turn);
  const { online } = useOnline();
  const [signingIn, setSigningIn] = useState(false);
  const chatGptReady = planReady(status);
  const ready = chatGptReady || !!claude?.key;
  const hasModels = models !== null;
  const onClaude = isClaude(model) && !!claude?.key;
  const choices = models?.filter((m) => isClaude(m.slug) === onClaude) ?? [];
  const { effort, efforts } = effortOf(models, model, chosenEfforts);

  useEffect(() => {
    loadStatus().catch(() => {});
  }, []);
  useEffect(() => {
    if (ready && online && !hasModels) loadModels();
  }, [ready, online, hasModels]);

  const pickClaude = async () => {
    if (working) return say(WAIT);
    if (!(await askConsent('claude'))) return;
    if (claude?.key) editWith('claude');
    else router.push('/claude-key');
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
    <View style={{ paddingBottom: liquidGlass ? 0 : insets.bottom + 16 }}>
      <View style={[styles.backdrop, { bottom: -insets.bottom }]} />
      <SheetHeader title="Who edits for you" grabber={false} onClose={() => router.back()} />
      <View style={styles.content}>
        <Text style={styles.body}>
          What you ask, the pictures you attach, the transcript and the frames the AI checks go to Anthropic for Claude or to OpenAI for
          ChatGPT. Your videos stay on this phone.
        </Text>
        <Option
          title="Claude"
          mark={<ClaudeMark />}
          detail={claude?.key ? `Your Anthropic API key ${claude.hint ?? ''}` : 'Add your Anthropic API key'}
          tint="#d97757"
          chosen={onClaude}
          onPress={pickClaude}
          more={claude?.key ? { label: 'Key', onPress: () => router.push('/claude-key') } : undefined}
        />
        <Option
          title="ChatGPT"
          mark={<ChatGptMark />}
          detail={chatGptDetail}
          tint="#10a37f"
          chosen={!onClaude && chatGptReady}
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
    </View>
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
  backdrop: { position: 'absolute', top: 0, left: 0, right: 0, backgroundColor: color.panel },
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
