import { useRouter } from 'expo-router';
import { Image as ImageIcon, Music2, Plus, SwatchBook, Type, UserPlus, Users } from 'lucide-react-native';
import { useEffect } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';

import type { TeamItemKind, TeamView } from '../../../src/lib/types';
import { loadTeamStyle, useTeams } from '../teams';
import { useOnline } from '../settings';
import { color, font } from '../theme';
import { Button, GlassButton, Group, Row } from '../ui';
import { EdgeButtons } from '../Screen';
import { HomeSwitcher, SyncNote, useTeamItems } from './parts';
import { invite } from './people';
import { TemplateRow } from './TemplateCard';
import { counted, stored } from './words';

/** All a team shares, each part leading to its own screen: its templates first, as they are what the phone is taken out for. */
export function TeamHome({ team: view, bottom }: { team: TeamView; bottom: number }) {
  const router = useRouter();
  const { online } = useOnline();
  const { team, proposals } = view;
  const items = useTeamItems(team.id);
  const style = useTeams((s) => s.styles[team.id]);
  useEffect(() => void loadTeamStyle(team.id), [team.id]);
  const of = (...kinds: TeamItemKind[]) => items?.filter(({ item }) => kinds.includes(item.kind)).length ?? 0;
  const go = (pathname: '/team-images' | '/team-sounds' | '/team-style' | '/team-looks' | '/team-people' | '/team-add') => () =>
    router.push({ pathname, params: { team: team.id } });
  const songs = of('youtube-song');
  const sounds = of('sound') + songs;
  const rules = style ? style.rules.length + style.values.length : of('rule', 'setting');
  const bare = items !== null && items.length === 0;
  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <ScrollView contentInsetAdjustmentBehavior="never" contentContainerStyle={[styles.content, { paddingBottom: bottom }]}>
        <View style={styles.top}>
          <View style={styles.left}>
            <HomeSwitcher />
          </View>
          {team.role === 'admin' && (
            <EdgeButtons order={1}>
              <GlassButton
                Icon={UserPlus}
                label="Invite people"
                reason={online ? null : 'Connect to the internet to invite people.'}
                onPress={() => invite(team)}
              />
            </EdgeButtons>
          )}
        </View>
        <SyncNote view={view} />
        {bare && (
          <View style={styles.bare}>
            <Text accessibilityRole="header" style={styles.title}>
              Nothing shared yet
            </Text>
            <Text style={styles.text}>Put in a logo, music, a style or a template, and everyone in {team.name} has it in their Nuzky.</Text>
            <Button Icon={Plus} label="Add what you have" height={48} onPress={go('/team-add')} />
          </View>
        )}
        <TemplateRow team={view} />
        <Group>
          <Row Icon={ImageIcon} label="Images" detail={items ? listed([of('image'), 'image']) : undefined} onPress={go('/team-images')} />
          <Row
            Icon={Music2}
            label="Music and sounds"
            detail={items ? [listed([sounds, 'sound']), songs > 0 && `${songs === sounds ? 'all' : songs === 1 ? 'one' : songs} of them only on a computer`].filter(Boolean).join(', ') : undefined}
            onPress={go('/team-sounds')}
          />
          <Row
            Icon={SwatchBook}
            label="Style"
            detail={items ? listed([of('caption-style'), 'caption style'], [rules, 'rule']) : undefined}
            right={proposals > 0 && <Badge n={proposals} />}
            onPress={go('/team-style')}
          />
          <Row Icon={Type} label="Fonts and filters" detail={items ? listed([of('font'), 'font'], [of('lut'), 'filter']) : undefined} onPress={go('/team-looks')} />
        </Group>
        <Group>
          <Row
            Icon={Users}
            label="People and storage"
            detail={`${counted(team.members, 'person', 'people')}, ${stored(team.usedBytes)} of ${stored(team.limitBytes)}`}
            onPress={go('/team-people')}
          />
        </Group>
      </ScrollView>
    </SafeAreaView>
  );
}

/** "3 caption styles, 7 rules", without those there are none of. */
const listed = (...all: [number, string][]) => all.filter(([n]) => n > 0).map(([n, one]) => counted(n, one)).join(', ') || 'None yet';

/** How many suggestions wait for a person. */
function Badge({ n }: { n: number }) {
  return (
    <View accessible accessibilityLabel={`${counted(n, 'suggestion')} waiting`} style={styles.badge}>
      <Text allowFontScaling={false} style={styles.badgeLabel}>
        {n}
      </Text>
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 4, paddingHorizontal: 20, gap: 20 },
  top: { minHeight: 44, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  left: { flex: 1, flexDirection: 'row' },
  bare: { gap: 12, padding: 16, borderRadius: 20, backgroundColor: color.panel },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  badge: { minWidth: 20, height: 20, borderRadius: 10, paddingHorizontal: 6, backgroundColor: color.accentStrong, alignItems: 'center', justifyContent: 'center' },
  badgeLabel: { color: '#fff', fontFamily: font.bold, fontSize: 11, fontVariant: ['tabular-nums'] },
});
