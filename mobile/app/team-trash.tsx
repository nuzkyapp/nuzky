import { useLocalSearchParams } from 'expo-router';
import { useCallback, useEffect, useState } from 'react';
import { StyleSheet, Text } from 'react-native';

import type { TeamEntry } from '../../src/lib/types';
import { showActionSheet } from '../src/ActionSheet';
import { fail, message } from '../src/engine';
import { say } from '../src/Messages';
import { useOnline } from '../src/settings';
import { loadTeamItems, teams, useTeams } from '../src/teams';
import { Empty, TeamScreen, useTeam } from '../src/team/parts';
import { confirm } from '../src/team/people';
import { closed, KIND_NAMES, counted, daysInTrash, stored } from '../src/team/words';
import { color, font } from '../src/theme';
import { Button, Group, Row } from '../src/ui';

/** What was deleted from the team in the last 30 days, to put back, or for an admin to delete for good. */
export default function TeamTrash() {
  const { team: id } = useLocalSearchParams<{ team: string }>();
  const view = useTeam(id);
  const { online } = useOnline();
  const [gone, setGone] = useState<TeamEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const live = useTeams((s) => s.view);
  const load = useCallback(() => {
    if (!id) return Promise.resolve();
    return teams.items(id, null, true).then(
      (items) => {
        setGone(items);
        setError(null);
      },
      (e) => setError(message(e)),
    );
  }, [id]);
  useEffect(() => void load(), [load, live]);
  const admin = view?.team.role === 'admin';
  const run = async (work: () => Promise<unknown>, said: string) => {
    if (busy) return;
    setBusy(true);
    try {
      await work();
      say(said);
    } catch (e) {
      fail(e);
    }
    await load();
    void loadTeamItems(id);
    setBusy(false);
  };
  const offline = online ? null : 'Connect to the internet to delete for good.';
  const menu = ({ item }: TeamEntry) => {
    const options = ['Put back', ...(admin && online ? ['Delete for good'] : []), 'Cancel'];
    showActionSheet(
      { title: item.name, options, cancelButtonIndex: options.length - 1, destructiveButtonIndex: options.length > 2 ? 1 : undefined, userInterfaceStyle: 'dark' },
      (i) => {
        if (i === 0) void run(() => teams.trashItems(id, [item.id], false), `Put back ${closed(item.name)}`);
        else if (options[i] === 'Delete for good')
          confirm(`Delete ${item.name} for good?`, "It goes for everyone, and this can't be undone. Videos that use it keep it.", 'Delete for good', () =>
            run(() => teams.purgeItem(id, item.id), `Deleted ${closed(item.name)}`),
          );
      },
    );
  };
  return (
    <TeamScreen team={view} title="Trash" loading={!gone && !error} note={false}>
      {error && <Text style={styles.text}>{error}</Text>}
      {gone?.length === 0 && <Empty>The Trash is empty. What anyone in the team deletes rests here for 30 days.</Empty>}
      {!!gone?.length && (
        <>
          <Text style={styles.text}>Things go for good 30 days after somebody deletes them. Until then they take up the storage of the team.</Text>
          <Group>
            {gone.map((entry) => {
              const { item } = entry;
              const days = daysInTrash(item.deletedAt ?? item.updatedAt);
              return (
                <Row
                  key={item.id}
                  label={item.name}
                  detail={[KIND_NAMES[item.kind], item.author && `by ${item.author}`, days === 0 ? 'goes today' : `${counted(days, 'day')} left`].filter(Boolean).join(' · ')}
                  value={item.size ? stored(item.size) : undefined}
                  disabled={busy}
                  onPress={() => menu(entry)}
                />
              );
            })}
          </Group>
          {admin && (
            <Button
              kind="raised"
              danger
              label="Empty Trash"
              disabled={busy}
              reason={offline}
              onPress={() =>
                confirm(`Delete ${counted(gone.length, 'thing')} for good?`, "They go for everyone, and this can't be undone.", 'Empty Trash', () =>
                  run(() => teams.emptyTrash(id), 'Emptied the Trash.'),
                )
              }
            />
          )}
        </>
      )}
    </TeamScreen>
  );
}

const styles = StyleSheet.create({
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
});
