import { useFocusEffect, useRouter } from 'expo-router';
import { ChevronLeft, Download, History, KeyRound, Laptop, LogOut, Plus, QrCode, RefreshCw, TriangleAlert, Users } from 'lucide-react-native';
import { useCallback, useEffect, useState } from 'react';
import { ActivityIndicator, Alert, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { syncedLabel } from '../../src/lib/revisions';
import type { AccountStatus, TeamView } from '../../src/lib/types';
import { showActionSheet } from '../src/ActionSheet';
import { checkAccount, openAccountPage, signOut, syncNow, useAccount } from '../src/account';
import { SignInButtons } from '../src/components/SignIn';
import { message, useEngine } from '../src/engine';
import { computers, setLimit, useNearbyStatus } from '../src/nearby';
import { useOnline } from '../src/settings';
import { teams, useTeams, useTeamsOffered } from '../src/teams';
import { counted } from '../src/team/words';
import { color, font } from '../src/theme';
import { Button, GlassButton, Group, NavBar, Row } from '../src/ui';

type SignedIn = Extract<AccountStatus, { state: 'signedIn' }>;

const NOTICE = {
  ended: 'Your sign-in ended. Sign in again to keep using your account.',
  notRevoked: "Signed out here, but Nuzky couldn't reach the account server to end the sign-in there.",
};

/** The optional Nuzky account: signing in, or who is signed in, how their style syncs, and its password and deletion. */
export default function Account() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const status = useAccount((s) => s.status);
  useFocusEffect(
    useCallback(() => {
      checkAccount(true).catch((e) => {
        useEngine.setState({ error: message(e) });
        useAccount.setState((s) => ({ status: s.status ?? { state: 'signedOut', email: null, notice: null } }));
      });
    }, []),
  );
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back" onPress={() => router.back()} />} title="Nuzky account" />
      <ScrollView contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}>
        {!status ? (
          <ActivityIndicator accessibilityLabel="Checking your sign-in" color={color.muted} style={styles.waiting} />
        ) : status.state === 'signedIn' ? (
          <SignedInAccount status={status} />
        ) : (
          <>
            {status.notice && <Warning text={NOTICE[status.notice]} />}
            <Text style={styles.text}>
              Use the same account on your computer, and your projects and your style are on both. Nuzky works without one too.
            </Text>
            <SignInButtons email={status.email} />
          </>
        )}
      </ScrollView>
    </View>
  );
}

function Warning({ text }: { text: string }) {
  return (
    <View accessibilityRole="alert" style={styles.warning}>
      <TriangleAlert size={16} color={color.warn} />
      <Text style={styles.warningText}>{text}</Text>
    </View>
  );
}

/** "Synced 12 min ago", kept current while it shows. */
function useSynced(ms: number | null) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, []);
  return ms === null ? null : syncedLabel(ms, now);
}

function SignedInAccount({ status }: { status: SignedIn }) {
  const router = useRouter();
  const teamsIn = useTeams((s) => s.view?.teams ?? NO_TEAMS);
  const { online } = useOnline();
  const sync = useAccount((s) => s.sync);
  const action = useAccount((s) => s.action);
  const synced = useSynced(sync?.syncedMs ?? null);
  const syncing = !sync || sync.syncing;
  const offline = online ? undefined : 'Offline';
  const busy = action !== null;

  const [asking, setAsking] = useState(false);
  /** The account's page refuses while the person is the only admin of a team others are in, so it is said here first. */
  const askDelete = async () => {
    const mine = teamsIn.filter(({ team }) => team.role === 'admin' && team.members > 1);
    setAsking(true);
    const people = await Promise.all(mine.map(({ team }) => teams.people(team.id).catch(() => null)));
    setAsking(false);
    const alone = mine.find((_, i) => people[i] && people[i].members.filter((m) => m.role === 'admin').length === 1)?.team;
    if (alone)
      return Alert.alert(
        `You're the only admin of ${alone.name}`,
        'Make somebody else an admin first, or close the team. Then you can delete your account.',
        [
          { text: 'Not now', style: 'cancel' },
          { text: 'People of the team', isPreferred: true, onPress: () => router.push({ pathname: '/team-people', params: { team: alone.id } }) },
        ],
      );
    const closing = teamsIn.filter(({ team }) => team.members === 1).map(({ team }) => team.name);
    Alert.alert(
      'Delete your Nuzky account?',
      "You confirm it on the page that opens. Your email, devices and synced styles go for good; everything on this phone stays."
        + (closing.length > 0 ? ` Nobody else is in ${closing.join(' and ')}, so ${closing.length === 1 ? 'it goes' : 'they go'} too.` : teamsIn.length > 0 ? ' What you added to teams stays with them.' : ''),
      [
        { text: 'Cancel', style: 'cancel' },
        { text: 'Continue', style: 'destructive', onPress: () => openAccountPage('#delete') },
      ],
    );
  };

  const askSignOut = () =>
    Alert.alert('Sign out on this phone?', 'Your projects stay here. They stop copying with your computer.', [
      { text: 'Cancel', style: 'cancel' },
      { text: 'Sign out', style: 'destructive', onPress: signOut },
    ]);

  return (
    <>
      <View accessible style={styles.who}>
        <View style={styles.circle}>
          <Text style={styles.initial}>{[...(status.name || status.email).trim()][0]?.toUpperCase()}</Text>
        </View>
        <View style={styles.names}>
          <Text numberOfLines={1} style={styles.name}>
            {status.name || status.email}
          </Text>
          {!!status.name && (
            <Text numberOfLines={1} style={styles.email}>
              {status.email}
            </Text>
          )}
        </View>
      </View>
      <Teams />
      <Devices />
      <Group title="Your style and caption styles">
        <Row
          Icon={RefreshCw}
          label="Sync now"
          value={offline ?? (syncing ? 'Syncing…' : sync.error ? undefined : (synced ?? undefined))}
          disabled={syncing || !online}
          acts
          onPress={syncNow}
        />
        <Row Icon={History} label="History" value={offline} disabled={!online} onPress={() => router.push('/sync-history')} />
      </Group>
      {!syncing && sync.error && <Warning text={sync.error} />}
      <Group title="Account">
        <Row Icon={KeyRound} label="How you sign in" value={offline} disabled={busy || !online} onPress={() => openAccountPage()} />
        <Row
          Icon={LogOut}
          label="Sign out"
          value={action === 'signingOut' ? 'Signing out…' : undefined}
          disabled={busy}
          acts
          onPress={askSignOut}
        />
      </Group>
      <Button
        kind="raised"
        danger
        label="Delete account"
        reason={online ? null : 'Connect to the internet to delete your account.'}
        disabled={busy || asking}
        onPress={() => void askDelete()}
      />
    </>
  );
}

const NO_TEAMS: TeamView[] = [];

/** The teams the person is in, and New team, the only thing somebody without a team sees of them. */
function Teams() {
  const router = useRouter();
  const all = useTeams((s) => s.view?.teams ?? NO_TEAMS);
  if (!useTeamsOffered()) return null;
  return (
    <Group title="Teams">
      {all.map(({ team }) => (
        <Row
          key={team.id}
          Icon={Users}
          label={team.name}
          detail={`${team.role === 'admin' ? "You're an admin" : "You're a member"}, ${counted(team.members, 'person', 'people')}`}
          onPress={() => router.push({ pathname: '/team-people', params: { team: team.id } })}
        />
      ))}
      <Row
        Icon={Plus}
        label="New team"
        detail={all.length === 0 ? 'Share logos, music, templates and a style with the people you work with' : undefined}
        onPress={() => router.push('/team-new')}
      />
    </Group>
  );
}

const LIMITS = [5, 20, 50, null];
const limitLabel = (gigabytes: number | null) => (gigabytes === null ? 'All of them' : `Newest, up to ${gigabytes} GB`);

/** The person's computers and how many of their projects this phone takes by itself. */
function Devices() {
  const router = useRouter();
  const status = useNearbyStatus();
  const all = computers(status);
  const chooseLimit = () =>
    showActionSheet(
      {
        title: 'Projects from your computer',
        message: 'The rest stay listed, and come here when you tap them.',
        options: [...LIMITS.map(limitLabel), 'Cancel'],
        cancelButtonIndex: LIMITS.length,
        userInterfaceStyle: 'dark',
      },
      (i) => i < LIMITS.length && setLimit(LIMITS[i]),
    );
  return (
    <Group title="Your computer">
      {all.map((device) => (
        <Row key={device.id} Icon={Laptop} label={device.name} value={device.here ? 'Connected' : 'Not connected'} />
      ))}
      {all.length === 0 && <Row Icon={QrCode} label="Scan the code on my computer" onPress={() => router.push('/scan')} />}
      {all.length > 0 && (
        <Row Icon={Download} label="Copy to phone" value={limitLabel(status?.limitGb ?? null)} onPress={chooseLimit} />
      )}
    </Group>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, gap: 20 },
  waiting: { marginTop: 32 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  warning: { flexDirection: 'row', gap: 10, alignItems: 'flex-start' },
  warningText: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  who: { flexDirection: 'row', alignItems: 'center', gap: 12, padding: 16, borderRadius: 20, backgroundColor: color.panel },
  circle: { width: 44, height: 44, borderRadius: 22, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  initial: { color: color.fg, fontFamily: font.semibold, fontSize: 18 },
  names: { flex: 1, gap: 2 },
  name: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  email: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
});
