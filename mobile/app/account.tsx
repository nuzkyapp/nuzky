import { useFocusEffect, useRouter } from 'expo-router';
import { ChevronLeft, Download, History, KeyRound, Laptop, LogOut, QrCode, RefreshCw, TriangleAlert } from 'lucide-react-native';
import { useCallback, useEffect, useState } from 'react';
import { ActivityIndicator, Alert, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { syncedLabel } from '../../src/lib/revisions';
import type { AccountStatus } from '../../src/lib/types';
import { showActionSheet } from '../src/ActionSheet';
import { checkAccount, openAccountPage, signOut, syncNow, useAccount } from '../src/account';
import { SignInButtons } from '../src/components/SignIn';
import { message, useEngine } from '../src/engine';
import { computers, setLimit, useNearbyStatus } from '../src/nearby';
import { useOnline } from '../src/settings';
import { color, font } from '../src/theme';
import { Button, GlassButton, Group, NavBar, Row } from '../src/ui';

type SignedIn = Extract<AccountStatus, { state: 'signedIn' }>;

const NOTICE = {
  ended: 'Your sign-in ended. Sign in again to keep using your account.',
  notRevoked: "Signed out on this phone, but Nuzky couldn't reach the account server to end the sign-in there.",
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
              Your projects copy between your phone and your computer over Wi-Fi, and Your style comes along. Use the same account on both.
              Everything in Nuzky works without one.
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
  const { online } = useOnline();
  const sync = useAccount((s) => s.sync);
  const action = useAccount((s) => s.action);
  const synced = useSynced(sync?.syncedMs ?? null);
  const syncing = !sync || sync.syncing;
  const offline = online ? undefined : 'Offline';
  const busy = action !== null;

  const askDelete = () =>
    Alert.alert(
      'Delete your Nuzky account?',
      "You delete it on Nuzky's account page, which opens now. Your email, your devices, your synced style and caption styles and their history go for good. Everything on this phone stays.",
      [
        { text: 'Cancel', style: 'cancel' },
        { text: 'Continue', style: 'destructive', onPress: () => openAccountPage('#delete') },
      ],
    );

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
        disabled={busy}
        onPress={askDelete}
      />
    </>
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
        <Row Icon={Download} label="Copy to this phone" value={limitLabel(status?.limitGb ?? null)} onPress={chooseLimit} />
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
