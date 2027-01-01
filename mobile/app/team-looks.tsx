import { useLocalSearchParams, useRouter } from 'expo-router';
import { Blend, Plus, Type } from 'lucide-react-native';

import type { TeamEntry } from '../../src/lib/types';
import { showActionSheet } from '../src/ActionSheet';
import { Empty, TeamScreen, useTeam, useTeamItems } from '../src/team/parts';
import { standing } from '../src/team/words';
import { GlassButton, Group, Row } from '../src/ui';

/** The fonts and the filters, LUTs, a team shares. */
export default function TeamLooks() {
  const router = useRouter();
  const { team: id } = useLocalSearchParams<{ team: string }>();
  const team = useTeam(id);
  const items = useTeamItems(id);
  const of = (kind: 'font' | 'lut') => items?.filter(({ item }) => item.kind === kind) ?? [];
  const row = (entry: TeamEntry) => (
    <Row
      key={entry.item.id}
      Icon={entry.item.kind === 'font' ? Type : Blend}
      label={entry.item.name}
      detail={standing(entry)}
      onPress={() => router.push({ pathname: '/team-item', params: { team: id, item: entry.item.id } })}
    />
  );
  const add = () =>
    showActionSheet({ title: 'Add to the team', options: ['Fonts', 'Filters', 'Cancel'], cancelButtonIndex: 2, userInterfaceStyle: 'dark' }, (i) => {
      if (i < 2) router.push({ pathname: '/team-add', params: { team: id, kind: i === 0 ? 'font' : 'lut' } });
    });
  const [fonts, filters] = [of('font'), of('lut')];
  return (
    <TeamScreen team={team} title="Fonts and filters" loading={!items} right={<GlassButton Icon={Plus} label="Add fonts or filters" onPress={add} />}>
      {fonts.length + filters.length === 0 && <Empty>No fonts or filters yet. A font you add draws the same in everyone&apos;s videos.</Empty>}
      {fonts.length > 0 && <Group title="Fonts">{fonts.map(row)}</Group>}
      {filters.length > 0 && <Group title="Filters">{filters.map(row)}</Group>}
    </TeamScreen>
  );
}
