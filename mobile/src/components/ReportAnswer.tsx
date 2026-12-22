import { useRouter } from 'expo-router';
import { Flag } from 'lucide-react-native';
import { Pressable, StyleSheet } from 'react-native';
import { create } from 'zustand';

import { modelName, useAi } from '../ai';
import { useSettings } from '../settings';
import { color } from '../theme';

/** The answer being reported, as the AI gave it, and the model that did. */
export const useReported = create<{ text: string; model: string | null }>(() => ({ text: '', model: null }));

/** Among a finished answer's actions: opens the report of it. The tour's scripted answer comes from no AI. */
export function ReportAnswer({ text }: { text: string }) {
  const router = useRouter();
  const finished = useAi((s) => !s.turn && !s.demo);
  if (!finished || !text) return null;
  const open = () => {
    useReported.setState({ text, model: modelName(useAi.getState().models, useSettings.getState().aiModel) });
    router.push('/report-answer');
  };
  return (
    <Pressable accessibilityRole="button" accessibilityLabel="Report this answer" hitSlop={8} onPress={open} style={styles.button}>
      <Flag size={15} color={color.muted} />
    </Pressable>
  );
}

const styles = StyleSheet.create({
  button: { width: 28, height: 28, alignItems: 'center', justifyContent: 'center' },
});
