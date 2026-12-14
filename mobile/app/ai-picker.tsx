import { useRouter } from 'expo-router';
import { ChevronDown, ChevronRight, CircleCheck, Sparkles, type LucideIcon } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { ActionSheetIOS, Alert, Platform, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { CLAUDE_DEFAULT, isClaude, loadModels, loadStatus, modelName, planReady, signIn, signOut, useAi } from '../src/ai';
import { message } from '../src/engine';
import { setSettings, useOnline, useSettings } from '../src/settings';
import { color, font } from '../src/theme';

/** Who edits for you: Claude on the user's API key or ChatGPT on their plan, and the model. */
export default function AiPicker() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const status = useAi((s) => s.status);
  const claude = useAi((s) => s.claude);
  const models = useAi((s) => s.models);
  const model = useSettings((s) => s.aiModel);
  const { online } = useOnline();
  const [signingIn, setSigningIn] = useState(false);
  const chatGptReady = planReady(status);
  const ready = chatGptReady || !!claude?.key;
  const hasModels = models !== null;
  const onClaude = isClaude(model) && !!claude?.key;
  const choices = models?.filter((m) => isClaude(m.slug) === onClaude) ?? [];

  useEffect(() => {
    loadStatus().catch(() => {});
  }, []);
  useEffect(() => {
    if (ready && online && !hasModels) loadModels();
  }, [ready, online, hasModels]);

  const useClaude = () => {
    if (!claude?.key) return router.push('/claude-key');
    if (!onClaude) setSettings({ aiModel: CLAUDE_DEFAULT });
  };

  const startSignIn = async (anotherAccount: boolean) => {
    setSigningIn(true);
    const why = await signIn(anotherAccount).catch((e) => message(e));
    setSigningIn(false);
    if (why) Alert.alert("Signing in didn't work", why);
  };

  const useChatGpt = () => {
    if (!chatGptReady) return startSignIn(status?.state === 'signedIn');
    if (onClaude) setSettings({ aiModel: models?.find((m) => !isClaude(m.slug))?.slug ?? null });
  };

  const chatGptAccount = () => {
    const out = () => signOut().catch((e) => Alert.alert("Couldn't sign out", message(e)));
    const options = online ? ['Use another account', 'Sign out', 'Cancel'] : ['Sign out', 'Cancel'];
    const pick = (i: number) => (options[i] === 'Sign out' ? out() : options[i] === 'Use another account' ? startSignIn(true) : null);
    const title = status?.state === 'signedIn' ? (status.email ?? 'ChatGPT') : 'ChatGPT';
    if (Platform.OS === 'ios')
      ActionSheetIOS.showActionSheetWithOptions(
        { options, cancelButtonIndex: options.length - 1, destructiveButtonIndex: options.indexOf('Sign out'), title },
        pick,
      );
    else Alert.alert(title, undefined, options.map((text, i) => ({ text, onPress: () => pick(i) })));
  };

  const chooseModel = () => {
    if (!choices.length) return;
    const labels = choices.map((m) => m.displayName);
    const pick = (i: number) => i < choices.length && setSettings({ aiModel: choices[i].slug });
    if (Platform.OS === 'ios')
      ActionSheetIOS.showActionSheetWithOptions({ options: [...labels, 'Cancel'], cancelButtonIndex: labels.length, title: 'Model' }, pick);
    else
      Alert.alert('Model', undefined, [
        ...labels.map((text, i) => ({ text, onPress: () => pick(i) })),
        { text: 'Cancel', style: 'cancel' },
      ]);
  };

  const chatGptDetail =
    status?.state === 'signedIn'
      ? status.plan
        ? `Your ChatGPT plan${status.email ? ` · ${status.email}` : ''}`
        : "ChatGPT hasn't allowed Nuzky to use your plan. Tap to sign in again."
      : online
        ? 'Sign in with your ChatGPT account'
        : 'Sign in when you are online';

  return (
    <View style={[styles.sheet, { paddingBottom: insets.bottom + 16 }]}>
      <Text style={styles.title}>Who edits for you</Text>
      <Text style={styles.body}>
        AI reads what you ask, the transcript and the frames it checks, and sends them to the company you choose. Your
        videos stay on this phone.
      </Text>
      <Option
        title="Claude"
        detail={claude?.key ? `Your Anthropic API key ${claude.hint ?? ''}` : 'Add your Anthropic API key'}
        tint="#d97757"
        chosen={onClaude}
        onPress={useClaude}
        onMore={claude?.key ? () => router.push('/claude-key') : undefined}
      />
      <Option
        title="ChatGPT"
        detail={chatGptDetail}
        tint="#10a37f"
        chosen={!onClaude && chatGptReady}
        disabled={signingIn || (!chatGptReady && !online)}
        onPress={useChatGpt}
        onMore={status?.state === 'signedIn' ? chatGptAccount : undefined}
      />
      <Pressable
        accessibilityRole="button"
        accessibilityLabel="Model"
        disabled={!choices.length}
        onPress={chooseModel}
        style={[styles.modelRow, !choices.length && styles.dim]}>
        <Text style={styles.modelLabel}>Model</Text>
        <View style={styles.modelValue}>
          <Text style={styles.muted}>{modelName(models, model) ?? (ready && online ? 'Loading…' : '')}</Text>
          <ChevronDown size={14} color={color.muted} />
        </View>
      </Pressable>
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
  onMore,
  Icon = Sparkles,
}: {
  title: string;
  detail: string;
  tint: string;
  chosen: boolean;
  disabled?: boolean;
  onPress: () => void;
  onMore?: () => void;
  Icon?: LucideIcon;
}) {
  return (
    <Pressable
      accessibilityRole="radio"
      accessibilityState={{ selected: chosen, disabled }}
      disabled={disabled}
      onPress={onPress}
      style={[styles.option, chosen && styles.optionOn, disabled && styles.dim]}>
      <View style={[styles.icon, { backgroundColor: tint }]}>
        <Icon size={18} color="#fff" />
      </View>
      <View style={styles.text}>
        <Text style={styles.optionTitle}>{title}</Text>
        <Text style={styles.optionDetail} numberOfLines={2}>
          {detail}
        </Text>
      </View>
      {chosen && !onMore && <CircleCheck size={20} color={color.accent} />}
      {onMore && (
        <Pressable accessibilityRole="button" accessibilityLabel={`${title} settings`} onPress={onMore} hitSlop={10} style={styles.more}>
          {chosen && <CircleCheck size={20} color={color.accent} />}
          <ChevronRight size={16} color={color.muted} />
        </Pressable>
      )}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  sheet: { paddingTop: 24, paddingHorizontal: 16, gap: 14 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  body: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  option: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    padding: 14,
    borderRadius: 14,
    backgroundColor: color.raised,
    borderWidth: 1.5,
    borderColor: 'transparent',
  },
  optionOn: { backgroundColor: '#2997ff14', borderColor: color.accent },
  icon: { width: 36, height: 36, borderRadius: 10, alignItems: 'center', justifyContent: 'center' },
  text: { flex: 1, gap: 2 },
  optionTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  optionDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  more: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  modelRow: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', padding: 4 },
  modelLabel: { color: color.fg, fontFamily: font.regular, fontSize: 13 },
  modelValue: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  muted: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  dim: { opacity: 0.35 },
});
