import { useLocalSearchParams, useRouter } from 'expo-router';
import { Captions, Check, ChevronRight, Plus, SwatchBook } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { ruleWords } from '../../src/lib/styleText';
import { valueName, valueText } from '../../src/lib/teamValues';
import type { TeamStyleAction, TeamStyleChange, TeamStyleWaiting } from '../../src/lib/types';
import { fail } from '../src/engine';
import { say } from '../src/Messages';
import { loadStyle, useStyle } from '../src/style';
import { changeTeamStyle, loadTeamStyle, useTeams } from '../src/teams';
import { Empty, TeamScreen, useTeam, useTeamItems } from '../src/team/parts';
import { dayOf, standing } from '../src/team/words';
import { color, font } from '../src/theme';
import { Button, GlassButton, Group, Row } from '../src/ui';

/** What a change is about, and what the rule or value says before or after it. */
function wordsOf(change: TeamStyleChange, said: TeamStyleChange['after']) {
  if (!said) return null;
  return change.kind === 'setting' ? { about: valueName(said.name), text: valueText(said.name, said.text) } : ruleWords(said.name, said.text);
}

/** The style the AI follows in every video of the team: what it suggests, the rules with who wrote them, and the caption styles. */
export default function TeamStyleScreen() {
  const router = useRouter();
  const { team: id } = useLocalSearchParams<{ team: string }>();
  const team = useTeam(id);
  const style = useTeams((s) => s.styles[id]);
  const items = useTeamItems(id);
  const own = useStyle((s) => s.view);
  useEffect(() => {
    if (id) void loadTeamStyle(id);
    loadStyle();
  }, [id]);
  const captions = items?.filter(({ item }) => item.kind === 'caption-style') ?? [];
  const by = (author: string, at: string) => (author ? `${author}, ${dayOf(at)}` : 'Not sent yet');
  const rule = (params: { rule?: string; value?: string }) => router.push({ pathname: '/team-rule', params: { team: id, ...params } });
  const ownRules = own ? own.rules.length + own.own.length : 0;
  return (
    <TeamScreen team={team} title="Style" loading={!style || !items} right={<GlassButton Icon={Plus} label="Add a rule" onPress={() => rule({})} />}>
      {style?.proposals.map((waiting) => (
        <Proposal key={waiting.proposal.id} team={id} waiting={waiting} only={style.proposals.length === 1} />
      ))}
      <Group title="Rules">
        {style?.rules.map((r) => ({ ...r, ...ruleWords(r.heading, r.text) })).map((r) => (
          <Pressable key={r.id} accessibilityRole="button" onPress={() => rule({ rule: r.id })} style={styles.rule}>
            <View style={styles.words}>
              {r.about !== '' && <Text style={styles.heading}>{r.about}</Text>}
              <Text style={styles.text}>{r.text}</Text>
              <Text style={styles.by}>{by(r.author, r.updatedAt)}</Text>
            </View>
            <ChevronRight size={14} color={color.subtle} />
          </Pressable>
        ))}
        <Row Icon={Plus} label="Add a rule" acts onPress={() => rule({})} />
      </Group>
      {!!style?.values.length && (
        <Group title="Set for every video">
          {style.values.map((v) => <Row key={v.id} label={valueName(v.name)} detail={by(v.author, v.updatedAt)} value={valueText(v.name, v.value)} onPress={() => rule({ value: v.id })} />)}
        </Group>
      )}
      {captions.length > 0 && (
        <Group title="Caption styles">
          {captions.map((entry) => (
            <Row
              key={entry.item.id}
              Icon={Captions}
              label={entry.item.name}
              detail={standing(entry)}
              onPress={() => router.push({ pathname: '/team-item', params: { team: id, item: entry.item.id } })}
            />
          ))}
        </Group>
      )}
      <Group>
        <Row Icon={Plus} label="Add caption styles or your rules" onPress={() => router.push({ pathname: '/team-add', params: { team: id, kind: 'caption-style' } })} />
        <Row
          Icon={SwatchBook}
          label="From your own style"
          detail="Used only where the team says nothing"
          value={ownRules > 0 ? String(ownRules) : 'None'}
          onPress={() => router.push('/your-style')}
        />
      </Group>
      {style && style.rules.length + style.values.length === 0 && <Empty>The AI follows these rules in every video for the team, whoever makes it.</Empty>}
    </TeamScreen>
  );
}

/** What an agent suggests, with what goes away struck through. Nothing is written until a person accepts it. */
function Proposal({ team, waiting: { proposal, outdated }, only }: { team: string; waiting: TeamStyleWaiting; only: boolean }) {
  const [busy, setBusy] = useState(false);
  const decide = async (action: TeamStyleAction, said: string) => {
    setBusy(true);
    try {
      await changeTeamStyle(team, action);
      say(said);
    } catch (e) {
      fail(e);
      setBusy(false);
    }
  };
  return (
    <View accessibilityLabel="Suggested by the AI" style={styles.card}>
      <Text numberOfLines={2} style={styles.kind}>
        Suggested by the AI{proposal.project && ` in ${proposal.project}`}
      </Text>
      {proposal.changes.map((change, i) => {
        const [before, after] = [wordsOf(change, change.before), wordsOf(change, change.after)];
        return (
          <View key={i} style={styles.words}>
            <Text style={styles.heading}>{(after ?? before)?.about || 'Rule'}</Text>
            {before && <Text style={[styles.text, styles.gone]}>{before.text}</Text>}
            {after && <Text style={styles.text}>{after.text}</Text>}
            {!after && <Text style={styles.by}>The rule goes away</Text>}
          </View>
        );
      })}
      <Text style={styles.by}>{outdated ? 'The style changed since, so it can only be rejected.' : 'Once accepted, it holds for everyone in the team.'}</Text>
      <View style={styles.buttons}>
        <Button
          kind="raised"
          height={44}
          label="Reject"
          disabled={busy}
          onPress={() => void decide({ type: 'refuse', proposal: proposal.id }, 'Rejected. The style stays as it is.')}
          style={styles.reject}
        />
        <Button
          kind={only ? 'prominent' : 'raised'}
          Icon={Check}
          height={44}
          label="Accept for the team"
          disabled={busy}
          reason={outdated ? 'The style changed since it was suggested. Ask the AI again.' : null}
          onPress={() => void decide({ type: 'confirm', proposal: proposal.id }, "Added to the team's style. From now on the AI follows it for everyone.")}
          style={styles.accept}
        />
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  card: { backgroundColor: color.panel, borderRadius: 20, padding: 16, gap: 12 },
  kind: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  rule: { flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 16, paddingVertical: 12 },
  words: { flex: 1, gap: 3 },
  heading: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  gone: { color: color.muted, textDecorationLine: 'line-through' },
  by: { color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 17 },
  buttons: { flexDirection: 'row', gap: 8 },
  reject: { paddingHorizontal: 20 },
  accept: { flex: 1, paddingHorizontal: 12 },
});
