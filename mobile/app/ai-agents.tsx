import { useRouter } from 'expo-router';
import { Check } from 'lucide-react-native';
import { Fragment } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { AT_ONCE, useAi } from '../src/ai';
import { say } from '../src/Messages';
import { color, font, liquidGlass } from '../src/theme';
import { Segmented, SheetHeader } from '../src/ui';
import { MODE_LINES, MODE_NAMES, MOST_AGENTS, costOf, type TeamMode } from '../../src/lib/agentTeam';

const COUNTS = Array.from({ length: MOST_AGENTS }, (_, i) => ({ value: i + 1, label: String(i + 1) }));
const MODES: TeamMode[] = ['split', 'looks'];

/** How many agents the next message goes to, how they work when it is several, and what that costs. */
export default function AiAgents() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const agents = useAi((s) => s.agentCount);
  const mode = useAi((s) => s.teamMode);
  const several = agents > 1;
  return (
    <View style={{ paddingBottom: liquidGlass ? 8 : insets.bottom + 16 }}>
      <View style={[styles.backdrop, { bottom: -insets.bottom }]} />
      <SheetHeader title="Agents" grabber={false} onClose={() => router.back()} />
      <View style={styles.content}>
        <Segmented
          label="How many agents"
          fill
          value={agents}
          options={COUNTS}
          onChange={(agentCount) => useAi.setState({ agentCount })}
          segmentStyle={styles.count}
          labelStyle={styles.countLabel}
        />
        <View accessibilityRole="radiogroup" accessibilityLabel="How they work" style={styles.modes}>
          {MODES.map((m, i) => (
            <Fragment key={m}>
              {i > 0 && <View style={styles.divider} />}
              <Pressable
                accessibilityRole="radio"
                accessibilityState={{ selected: several && m === mode, disabled: !several }}
                accessibilityHint={several ? undefined : CHOOSE_MORE}
                onPress={() => (several ? useAi.setState({ teamMode: m }) : say(CHOOSE_MORE))}
                style={[styles.mode, !several && styles.dim]}>
                <View style={styles.modeText}>
                  <Text style={styles.modeName}>{MODE_NAMES[m]}</Text>
                  <Text style={styles.modeLine}>{MODE_LINES[m]}</Text>
                </View>
                {several && m === mode && <Check size={20} color={color.accent} strokeWidth={2.5} />}
              </Pressable>
            </Fragment>
          ))}
        </View>
        <View style={styles.notes}>
          <Text accessibilityLiveRegion="polite" style={styles.cost}>
            {several
              ? `You pay Anthropic for ${costOf({ agents, mode })} as much as with one agent, from your own API key.`
              : 'More agents cost more. You pay Anthropic for them from your own API key.'}
          </Text>
          <Text style={styles.note}>
            {agents > AT_ONCE
              ? 'On a phone two agents work at once and the others follow. Keep Nuzky open until they finish.'
              : several
                ? 'Keep Nuzky open until they finish.'
                : ''}
          </Text>
        </View>
      </View>
    </View>
  );
}

const CHOOSE_MORE = 'Choose two or more agents first.';

const styles = StyleSheet.create({
  backdrop: { position: 'absolute', top: 0, left: 0, right: 0, backgroundColor: color.panel },
  content: { paddingHorizontal: 16, gap: 14 },
  count: { minHeight: 44 },
  countLabel: { fontSize: 16, fontVariant: ['tabular-nums'] },
  modes: { borderRadius: 20, backgroundColor: color.raised, overflow: 'hidden' },
  divider: { height: 1, backgroundColor: color.hairline, marginLeft: 16 },
  mode: { minHeight: 64, paddingHorizontal: 16, paddingVertical: 11, gap: 12, flexDirection: 'row', alignItems: 'center' },
  modeText: { flex: 1, gap: 2 },
  modeName: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  modeLine: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  dim: { opacity: 0.4 },
  notes: { minHeight: 88, gap: 8, paddingHorizontal: 4 },
  cost: { color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
