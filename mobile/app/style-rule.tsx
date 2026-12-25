import { useLocalSearchParams, useRouter } from 'expo-router';
import { useEffect } from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { BY_YOU, RULE_STATE, fromTemplate, revertedText } from '../../src/lib/styleText';
import type { StyleAction, StyleRule } from '../../src/lib/types';
import { changeStyle, useStyle, type Said } from '../src/style';
import { color, font } from '../src/theme';
import { Button, FitSheet } from '../src/ui';
import { Confidence } from '../src/YourStyle';

/** Why a rule is as it is, when the videos learned from do not simply back it. */
function standing(rule: StyleRule): string | null {
  if (rule.byYou) return `${BY_YOU}.`;
  if (rule.state === 'fromTemplate') return fromTemplate(rule.template);
  return rule.state === 'backed' ? null : RULE_STATE[rule.state][1];
}

/** A learned rule of the style: what it says, what backs it, and Revert and Remove. */
export default function StyleRuleSheet() {
  const router = useRouter();
  const { title } = useLocalSearchParams<{ title: string }>();
  const rule = useStyle((s) => s.view?.rules.find((r) => r.title === title));
  const busy = useStyle((s) => s.busy);
  const gone = !rule;
  useEffect(() => {
    if (gone && router.canGoBack()) router.back();
  }, [gone, router]);
  if (!rule) return null;
  const why = standing(rule);
  const change = async (action: StyleAction, said: Said) => {
    // Removing it closes the sheet by itself.
    if ((await changeStyle(action, said)) && useStyle.getState().view?.rules.some((r) => r.title === title)) router.back();
  };
  return (
    <FitSheet title={rule.title}>
      <View style={styles.content}>
        <Text style={styles.text}>{rule.summary || 'As written in your style'}</Text>
        {rule.confidence && <Confidence c={rule.confidence} />}
        {why && <Text style={styles.why}>{why}</Text>}
        <Button
          kind="raised"
          label="Revert to how it was"
          disabled={busy}
          onPress={() => change({ type: 'revert', title }, (now) => revertedText(title, now))}
          style={styles.first}
        />
        <Button
          kind="raised"
          danger
          label="Remove from my style"
          disabled={busy}
          onPress={() => change({ type: 'remove', title }, `Removed ${title}`)}
        />
      </View>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 20, gap: 12 },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  why: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  first: { marginTop: 8 },
});
