import { useFocusEffect, useRouter } from 'expo-router';
import { UserRound, X } from 'lucide-react-native';
import { useCallback } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { checkAccount, signIn, useAccount } from '../account';
import { useEngine } from '../engine';
import { setSettings, useOnline, useSettings } from '../settings';
import { color, font } from '../theme';
import { Button, Row } from '../ui';

const start = async (anotherAccount: boolean) => {
  const why = await signIn(anotherAccount);
  if (why) useEngine.setState({ error: why });
};

/** Signs in on Nuzky's page, or creates an account there. After `email` signed in before, another one can. */
export function SignInButton({ email, height }: { email?: string | null; height?: number }) {
  const { online } = useOnline();
  const signing = useAccount((s) => s.action === 'signingIn');
  return (
    <View style={styles.buttons}>
      <Button
        label={signing ? 'Signing in…' : 'Sign in or create an account'}
        height={height}
        disabled={signing}
        reason={online || signing ? null : 'Connect to the internet to sign in.'}
        onPress={() => start(false)}
      />
      {!!email && !signing && (
        <Pressable accessibilityRole="button" disabled={!online} onPress={() => start(true)} style={styles.another}>
          <Text style={styles.last}>
            Last signed in as {email}. <Text style={styles.link}>Use another account</Text>
          </Text>
        </Pressable>
      )}
    </View>
  );
}

/** The account's row at the top of Settings: who is signed in, or Sign in. */
export function AccountRow() {
  const router = useRouter();
  const status = useAccount((s) => s.status);
  useFocusEffect(
    useCallback(() => {
      checkAccount().catch(() => {});
    }, []),
  );
  const signedIn = status?.state === 'signedIn';
  return (
    <Row
      Icon={UserRound}
      label={signedIn ? status.name || status.email : 'Nuzky account'}
      detail={signedIn ? 'Nuzky account' : undefined}
      value={status?.state === 'signedOut' ? 'Sign in' : undefined}
      onPress={() => router.push('/account')}
    />
  );
}

/** Your style's offer of the account, while nobody is signed in and there is a style to keep, until it is closed for good. */
export function SignInCard({ styled }: { styled: boolean }) {
  const closed = useSettings((s) => s.styleSignInClosed);
  const status = useAccount((s) => s.status);
  useFocusEffect(
    useCallback(() => {
      checkAccount().catch(() => {});
    }, []),
  );
  if (closed || !styled || status?.state !== 'signedOut') return null;
  return (
    <View style={styles.card}>
      <View style={styles.head}>
        <Text style={styles.title}>Keep your style on your phone and your computer</Text>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Don't show again"
          hitSlop={13}
          onPress={() => setSettings({ styleSignInClosed: true })}>
          <X size={18} color={color.muted} />
        </Pressable>
      </View>
      <SignInButton height={44} />
    </View>
  );
}

const styles = StyleSheet.create({
  buttons: { gap: 4 },
  another: { minHeight: 44, justifyContent: 'center' },
  last: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, textAlign: 'center' },
  link: { color: color.accent, fontFamily: font.semibold },
  card: { backgroundColor: color.panel, borderRadius: 20, padding: 16, gap: 14 },
  head: { flexDirection: 'row', alignItems: 'flex-start', gap: 12 },
  title: { flex: 1, color: color.fg, fontFamily: font.semibold, fontSize: 15, lineHeight: 20 },
});
