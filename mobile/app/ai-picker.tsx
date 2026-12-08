import { ChevronDown, CircleCheck, Sparkles } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { ActionSheetIOS, Alert, Platform, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { loadModels, loadStatus, modelName, planReady, signIn, useAi } from '../src/ai';
import { setSettings, useOnline, useSettings } from '../src/settings';
import { color, font } from '../src/theme';

/** Who edits for you: ChatGPT on the user's plan, and its model. */
export default function AiPicker() {
  const insets = useSafeAreaInsets();
  const status = useAi((s) => s.status);
  const models = useAi((s) => s.models);
  const model = useSettings((s) => s.aiModel);
  const { online } = useOnline();
  const [signingIn, setSigningIn] = useState(false);
  const ready = planReady(status);
  const hasModels = models !== null;

  useEffect(() => {
    loadStatus().catch(() => {});
  }, []);
  useEffect(() => {
    if (ready && online && !hasModels) loadModels();
  }, [ready, online, hasModels]);

  const chatGpt = async () => {
    if (ready) return;
    setSigningIn(true);
    const why = await signIn(status?.state === 'signedIn').catch((e) => String(e));
    setSigningIn(false);
    if (why) Alert.alert("Signing in didn't work", why);
  };

  const chooseModel = () => {
    if (!models?.length) return;
    const labels = models.map((m) => m.displayName);
    const pick = (i: number) => i < models.length && setSettings({ aiModel: models[i].slug });
    if (Platform.OS === 'ios')
      ActionSheetIOS.showActionSheetWithOptions({ options: [...labels, 'Cancel'], cancelButtonIndex: labels.length, title: 'Model' }, pick);
    else
      Alert.alert('Model', undefined, [
        ...labels.map((text, i) => ({ text, onPress: () => pick(i) })),
        { text: 'Cancel', style: 'cancel' },
      ]);
  };

  const detail =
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
      <Pressable
        accessibilityRole="radio"
        accessibilityState={{ selected: true, disabled: ready || signingIn || !online }}
        disabled={ready || signingIn || !online}
        onPress={chatGpt}
        style={[styles.option, styles.optionOn]}>
        <View style={styles.icon}>
          <Sparkles size={18} color="#fff" />
        </View>
        <View style={styles.text}>
          <Text style={styles.optionTitle}>ChatGPT</Text>
          <Text style={styles.optionDetail}>{detail}</Text>
        </View>
        <CircleCheck size={20} color={color.accent} />
      </Pressable>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel="Model"
        disabled={!models?.length}
        onPress={chooseModel}
        style={[styles.modelRow, !models?.length && styles.dim]}>
        <Text style={styles.modelLabel}>Model</Text>
        <View style={styles.modelValue}>
          <Text style={styles.muted}>{modelName(models, model) ?? (ready && online ? 'Loading…' : '')}</Text>
          <ChevronDown size={14} color={color.muted} />
        </View>
      </Pressable>
    </View>
  );
}

const styles = StyleSheet.create({
  sheet: { paddingTop: 24, paddingHorizontal: 16, gap: 14 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  option: { flexDirection: 'row', alignItems: 'center', gap: 12, padding: 14, borderRadius: 14, backgroundColor: color.raised },
  optionOn: { backgroundColor: '#2997ff14', borderWidth: 1.5, borderColor: color.accent },
  icon: { width: 36, height: 36, borderRadius: 10, backgroundColor: '#10a37f', alignItems: 'center', justifyContent: 'center' },
  text: { flex: 1, gap: 2 },
  optionTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  optionDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  modelRow: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', padding: 4 },
  modelLabel: { color: color.fg, fontFamily: font.regular, fontSize: 13 },
  modelValue: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  muted: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  dim: { opacity: 0.35 },
});
