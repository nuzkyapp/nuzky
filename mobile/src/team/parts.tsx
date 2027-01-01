import { usePathname, useRouter } from 'expo-router';
import { ChevronDown, ChevronLeft, CloudDownload, HardDrive, TriangleAlert, UserRound, WifiOff } from 'lucide-react-native';
import { Children, Fragment, useEffect, type ReactNode } from 'react';
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import type { TeamEntry, TeamView } from '../../../src/lib/types';
import { fail } from '../engine';
import { Glass } from '../Glass';
import { useOnline } from '../settings';
import { loadTeamItems, teamOf, teams, useHasTeams, useShownTeam, useTeams } from '../teams';
import { FIXED_TEXT, LARGE_TEXT, color, font } from '../theme';
import { GlassButton, NavBar, Progress } from '../ui';
import { syncStanding } from './words';

const initial = (name: string) => [...name.trim()][0]?.toUpperCase() ?? '';

/** A team's mark: the first letter of its name on a small square. */
export function TeamMark({ name, size = 22 }: { name: string; size?: number }) {
  return (
    <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={[styles.mark, { width: size, height: size, borderRadius: size * 0.27 }]}>
      <Text allowFontScaling={false} style={[styles.markLetter, { fontSize: size * 0.58 }]}>
        {initial(name)}
      </Text>
    </View>
  );
}

/** A person's first letter in a circle. */
export function Avatar({ name, children }: { name?: string; children?: ReactNode }) {
  return (
    <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={[styles.avatar, !name && styles.avatarEmpty]}>
      {name ? (
        <Text allowFontScaling={false} style={styles.avatarLetter}>
          {initial(name)}
        </Text>
      ) : (
        children
      )}
    </View>
  );
}

/** Which projects and things Home shows, and the sheet that changes it. There for people in a team alone. */
export function HomeSwitcher() {
  const router = useRouter();
  const has = useHasTeams();
  const shown = useShownTeam();
  if (!has) return null;
  const name = shown?.team.name ?? 'Personal';
  return (
    <Glass radius={22} style={styles.switcherPlace}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`Showing ${name}`}
        accessibilityHint="Switches between your own things and your teams"
        onPress={() => router.push({ pathname: '/team-switch', params: { for: 'home' } })}
        style={styles.switcher}>
        {shown ? <TeamMark name={name} /> : <UserRound size={18} color={color.fg} />}
        <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.switcherName}>
          {name}
        </Text>
        <ChevronDown size={16} color={color.muted} />
      </Pressable>
    </Glass>
  );
}

/** The team a screen is about, and leaves the screen once the person is not in it, as after a deep link. */
export function useTeam(id: string | undefined): TeamView | null {
  const router = useRouter();
  const known = useTeams((s) => s.view !== null);
  const team = useTeams((s) => teamOf(s.view, id));
  const gone = known && !team;
  useEffect(() => {
    if (!gone) return;
    if (router.canGoBack()) router.back();
    else router.replace('/');
  }, [gone, router]);
  return team;
}

const NOTHING: TeamEntry[] = [];

/** What a team shares, null until it was read once. */
export function useTeamItems(id: string | undefined): TeamEntry[] | null {
  const items = useTeams((s) => (id ? s.items[id] : NOTHING));
  useEffect(() => {
    if (id && !useTeams.getState().items[id]) void loadTeamItems(id);
  }, [id]);
  return items ?? null;
}

/** A screen of a team: the bar with Back, how the team syncs when that matters, then `children`. */
export function TeamScreen({
  team,
  title,
  right,
  loading,
  note = true,
  children,
}: {
  team: TeamView | null;
  title: string;
  right?: ReactNode;
  loading?: boolean;
  note?: boolean;
  children: ReactNode;
}) {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back" onPress={() => router.back()} />} title={title} right={right} />
      {team && (
        <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}>
          {note && <SyncNote view={team} />}
          {loading ? <ActivityIndicator accessibilityLabel="Loading" color={color.muted} style={styles.loading} /> : children}
        </ScrollView>
      )}
    </View>
  );
}

const TONES = { offline: WifiOff, downloading: CloudDownload, storageFull: HardDrive } as Record<string, typeof WifiOff>;

/** That the team is offline, still downloading, full, blocked or did not take a change, with what helps. */
export function SyncNote({ view: { team, sync } }: { view: TeamView }) {
  const router = useRouter();
  const { online } = useOnline();
  /** What takes space is on this screen already. */
  const here = usePathname() === '/team-people';
  const shown = syncStanding(team.name, !online && ['upToDate', 'syncing', 'downloading', 'failed'].includes(sync.state) ? { ...sync, state: 'offline' } : sync);
  if (!shown) return null;
  const { tone, title, text, progress } = shown;
  const action = shown.action === 'space' && here ? undefined : shown.action;
  const Icon = TONES[online ? sync.state : 'offline'] ?? TriangleAlert;
  const act = () => (action === 'space' ? router.push({ pathname: '/team-people', params: { team: team.id } }) : teams.retry(team.id).catch(fail));
  return (
    <View accessibilityRole={tone === 'warn' ? 'alert' : undefined} style={styles.note}>
      <Icon size={18} color={tone === 'warn' ? color.warn : color.muted} style={styles.noteIcon} />
      <View style={styles.noteWords}>
        <Text style={styles.noteTitle}>{title}</Text>
        {text && <Text style={styles.noteText}>{text}</Text>}
        {progress !== undefined && (
          <View style={styles.noteBar}>
            <Progress value={progress} />
          </View>
        )}
        {action && (
          <Pressable accessibilityRole="button" hitSlop={6} onPress={act} style={styles.noteAction}>
            <Text style={styles.link}>{action === 'space' ? 'See what takes space' : 'Try again'}</Text>
          </Pressable>
        )}
      </View>
    </View>
  );
}

/** A title over a part of a screen, with how many there are or what leads on at its right. */
export function PartHead({ mark, title, count, action, onAction }: { mark?: string; title: string; count?: number; action?: string; onAction?: () => void }) {
  return (
    <View style={styles.partHead}>
      {mark && <TeamMark name={mark} size={20} />}
      <Text accessibilityRole="header" numberOfLines={1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.partTitle}>
        {title}
      </Text>
      {count !== undefined && <Text style={styles.partCount}>{count}</Text>}
      {action && (
        <Pressable accessibilityRole="button" accessibilityLabel={`${action}, ${title}`} hitSlop={10} onPress={onAction} style={styles.partAction}>
          <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.link}>{action}</Text>
        </Pressable>
      )}
    </View>
  );
}

/** Rows in a sheet, divided as those of a `Group`, on a fill that shows over the sheet's own. */
export const SheetRows = ({ children }: { children: ReactNode }) => (
  <View style={styles.sheetRows}>
    {Children.toArray(children).map((row, i) => (
      <Fragment key={i}>
        {i > 0 && <View style={styles.sheetLine} />}
        {row}
      </Fragment>
    ))}
  </View>
);

/** What stands in an empty part of a screen. */
export const Empty = ({ children }: { children: ReactNode }) => <Text style={styles.empty}>{children}</Text>;

const styles = StyleSheet.create({
  mark: { backgroundColor: color.textOn, alignItems: 'center', justifyContent: 'center' },
  markLetter: { color: color.fg, fontFamily: font.bold },
  avatar: { width: 34, height: 34, borderRadius: 17, backgroundColor: color.textOn, alignItems: 'center', justifyContent: 'center' },
  avatarEmpty: { backgroundColor: 'transparent', borderWidth: 1, borderColor: color.rim },
  avatarLetter: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
  switcherPlace: { flexShrink: 1 },
  switcher: { height: 44, maxWidth: 240, paddingLeft: 11, paddingRight: 14, gap: 9, flexDirection: 'row', alignItems: 'center' },
  switcherName: { flexShrink: 1, color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, gap: 20 },
  loading: { marginTop: 32 },
  note: { flexDirection: 'row', gap: 12, padding: 16, borderRadius: 20, backgroundColor: color.panel },
  noteIcon: { marginTop: 1 },
  noteWords: { flex: 1, gap: 4 },
  noteTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15, fontVariant: ['tabular-nums'] },
  noteText: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  noteBar: { flexDirection: 'row', paddingTop: 6 },
  noteAction: { alignSelf: 'flex-start', minHeight: 32, justifyContent: 'center' },
  partHead: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 28 },
  partTitle: { flexShrink: 1, color: color.fg, fontFamily: font.bold, fontSize: 20, letterSpacing: -0.3 },
  partCount: { color: color.muted, fontFamily: font.medium, fontSize: 13, fontVariant: ['tabular-nums'] },
  partAction: { marginLeft: 'auto' },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
  sheetRows: { borderRadius: 20, backgroundColor: '#ffffff0a', overflow: 'hidden' },
  sheetLine: { height: 1, backgroundColor: color.hairline },
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
});
