import { useFocusEffect, useLocalSearchParams, useRouter } from 'expo-router';
import { useCallback, useState } from 'react';
import { Alert, StyleSheet, Text } from 'react-native';

import { clockLabel, dayLabel } from '../../src/lib/revisions';
import { ruleWords } from '../../src/lib/styleText';
import { valueName, valueText } from '../../src/lib/teamValues';
import type { TeamItem, TeamRevision } from '../../src/lib/types';
import { fail, message } from '../src/engine';
import { say } from '../src/Messages';
import { hourCycle } from '../src/phone';
import { teams } from '../src/teams';
import { Empty, TeamScreen, useTeam, useTeamItems } from '../src/team/parts';
import { closed } from '../src/team/words';
import { color, font } from '../src/theme';
import { Button, Group, Row } from '../src/ui';

/** What a version says: the text of a rule or a value, else the name it had. */
function said(item: TeamItem | undefined, { name, meta }: TeamRevision) {
  const { text, value } = meta as { text?: string; value?: string };
  if (item?.kind === 'setting' && value !== undefined) return valueText(name, value);
  if (item?.kind !== 'rule' || text === undefined) return name;
  const words = ruleWords(name, text);
  return words.about && words.about !== aboutOf(item) ? `${words.about}: ${words.text}` : words.text;
}

/** What the thing is called: a rule by what it is about. */
function aboutOf({ kind, name, meta }: TeamItem) {
  if (kind === 'setting') return valueName(name);
  return kind === 'rule' ? ruleWords(name, String(meta.text ?? '')).about || 'the rule' : name;
}

/** The versions of one thing a team shares, who made each and when, any of which can come back. */
export default function TeamHistory() {
  const router = useRouter();
  const { team: id, item: itemId } = useLocalSearchParams<{ team: string; item: string }>();
  const team = useTeam(id);
  const item = useTeamItems(id)?.find((entry) => entry.item.id === itemId)?.item;
  const [versions, setVersions] = useState<TeamRevision[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    setError(null);
    teams.history(id, itemId).then(setVersions, (e) => setError(message(e)));
  }, [id, itemId]);
  useFocusEffect(load);

  const ask = (version: TeamRevision) =>
    Alert.alert('Bring this version back?', `Everyone in ${team?.team.name} gets it. Finished videos don't change, and the version now stays here.`, [
      { text: 'Cancel', style: 'cancel' },
      {
        text: 'Bring it back',
        isPreferred: true,
        onPress: () =>
          void teams
            .revertItem(id, itemId, version.revision)
            .then(() => {
              say(`Brought back ${closed(item ? aboutOf(item) : version.name)}`);
              router.back();
            })
            .catch(fail),
      },
    ]);
  const days = versions?.reduce<{ day: string; of: TeamRevision[] }[]>((all, version) => {
    const day = dayLabel(new Date(version.at).getTime());
    if (all.at(-1)?.day === day) all.at(-1)!.of.push(version);
    else all.push({ day, of: [version] });
    return all;
  }, []);
  return (
    <TeamScreen team={team} title={item ? `Versions of ${aboutOf(item)}` : 'Earlier versions'} loading={!versions && !error} note={false}>
      {error && (
        <>
          <Text accessibilityRole="alert" style={styles.error}>
            {error}
          </Text>
          <Button kind="raised" height={44} label="Try again" onPress={load} />
        </>
      )}
      {versions?.length === 0 && <Empty>No earlier versions.</Empty>}
      {days?.map(({ day, of }) => (
        <Group key={day} title={day}>
          {of.map((version) => {
            const now = version.revision === item?.revision;
            const by = [version.author, clockLabel(new Date(version.at).getTime(), hourCycle()), now ? 'now' : version.won ? null : 'a later change won'];
            return (
              <Row
                key={`${version.revision} ${version.at}`}
                label={said(item, version)}
                detail={by.filter(Boolean).join(' · ')}
                value={version.fileGone ? 'No longer kept' : undefined}
                reason={version.fileGone ? "That version's file is no longer kept." : null}
                acts
                onPress={now ? undefined : () => ask(version)}
              />
            );
          })}
        </Group>
      ))}
    </TeamScreen>
  );
}

const styles = StyleSheet.create({
  error: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
});
