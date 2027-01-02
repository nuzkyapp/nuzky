import { CircleAlert, CircleCheck, CloudOff } from 'lucide-react-native';
import { ActivityIndicator, Pressable, StyleSheet, Text, View } from 'react-native';

import { message } from '../engine';
import { checkKey, useKeyChecks, type KeyCheck, type KeyOf } from '../keyCheck';
import { color, font } from '../theme';

const SAID: Record<KeyCheck['state'], { title: string; Icon: typeof CircleCheck; tint: string }> = {
  works: { title: 'The key works', Icon: CircleCheck, tint: color.ok },
  rejected: { title: "The key doesn't work", Icon: CircleAlert, tint: color.danger },
  noCredit: { title: 'Nothing left to spend', Icon: CircleAlert, tint: color.warn },
  unchecked: { title: 'Saved, but not checked', Icon: CloudOff, tint: color.warn },
};

/** Whether the kept key works, with Check again. */
export function KeyState({ whose }: { whose: KeyOf }) {
  const check = useKeyChecks((s) => s[whose]);
  if (!check) return null;
  const checking = check === 'checking';
  const { title, Icon, tint } = SAID[checking ? 'works' : check.state];
  return (
    <View style={styles.state}>
      <View style={styles.icon}>{checking ? <ActivityIndicator size="small" color={color.accent} /> : <Icon size={20} color={tint} />}</View>
      <View accessible accessibilityLiveRegion="polite" style={styles.words}>
        <Text style={styles.title}>{checking ? 'Checking the key…' : title}</Text>
        {!checking && check.detail && <Text style={styles.detail}>{message(check.detail)}</Text>}
      </View>
      {!checking && (
        <Pressable accessibilityRole="button" accessibilityLabel="Check the key again" hitSlop={12} onPress={() => checkKey(whose)}>
          <Text style={styles.again}>Check again</Text>
        </Pressable>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  state: { flexDirection: 'row', gap: 10, minHeight: 56, paddingHorizontal: 4 },
  icon: { width: 20, height: 20, alignItems: 'center', justifyContent: 'center' },
  words: { flex: 1, gap: 2 },
  title: { color: color.fg, fontFamily: font.medium, fontSize: 15, lineHeight: 20 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  again: { color: color.accent, fontFamily: font.semibold, fontSize: 13, lineHeight: 20 },
});
