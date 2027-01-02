import { useFocusEffect, useRouter } from 'expo-router';
import { Mail, QrCode, UserRound, X } from 'lucide-react-native';
import { useCallback, useEffect, useState, type ReactNode } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import type { AccountProvider } from '../../../src/lib/types';
import { checkAccount, loadOptions, signIn, useAccount } from '../account';
import { sayWhy } from '../Messages';
import { AccountPicture } from './AccountPicture';
import { AppleLogo, GoogleLogo } from './Brand';
import { useEngine } from '../engine';
import { setSettings, useOnline, useSettings } from '../settings';
import { LARGE_TEXT, color, font } from '../theme';
import { Button, Row } from '../ui';

/** The ways into the account, each of which makes one when there is none: Apple and Google once the server offers them,
 * email with a code, and the code a computer shows. `plain` is how the welcome shows them: flat, and without the code. */
export function SignInButtons({ email, plain, onSignedIn }: { email?: string | null; plain?: boolean; onSignedIn?: () => void }) {
  const router = useRouter();
  const { online } = useOnline();
  const options = useAccount((s) => s.options);
  const signing = useAccount((s) => s.action === 'signingIn');
  const [chosen, setChosen] = useState<AccountProvider | null>(null);
  useEffect(() => {
    if (online) loadOptions();
  }, [online]);
  const reason = online || signing ? null : 'Connect to the internet to sign in.';
  const start = async (provider: AccountProvider) => {
    setChosen(provider);
    const why = await signIn(provider);
    setChosen(null);
    if (why) useEngine.setState({ error: why });
    else if (useAccount.getState().status?.state === 'signedIn') onSignedIn?.();
  };
  const label = (provider: AccountProvider, text: string) => (signing && chosen === provider ? 'Signing in…' : text);
  return (
    <View style={styles.buttons}>
      {options?.apple && (
        <Company label={label('apple', 'Continue with Apple')} mark={<AppleLogo />} disabled={signing} reason={reason} onPress={() => start('apple')} light />
      )}
      {options?.google && (
        <Company label={label('google', 'Continue with Google')} mark={<GoogleLogo />} disabled={signing} reason={reason} onPress={() => start('google')} flat={plain} />
      )}
      <Button kind={options?.google ? 'raised' : undefined} Icon={Mail} label={label('email', 'Continue with email')} disabled={signing} reason={reason} onPress={() => start('email')} style={plain && (options?.google ? styles.flat : styles.still)} />
      {!plain && (
        <Pressable accessibilityRole="button" disabled={signing} onPress={() => router.push('/scan')} style={styles.scan}>
          <QrCode size={18} color={color.accent} />
          <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.scanLabel}>
            Scan the code on my computer
          </Text>
        </Pressable>
      )}
      {!!email && !signing && <Text style={styles.last}>Last signed in as {email}.</Text>}
    </View>
  );
}

/** A company's own button: Apple's white one for dark screens, Google's dark one. */
function Company({
  label,
  mark,
  light,
  flat,
  disabled,
  reason,
  onPress,
}: {
  label: string;
  mark: ReactNode;
  light?: boolean;
  flat?: boolean;
  disabled: boolean;
  reason: string | null;
  onPress: () => void;
}) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ disabled: disabled || !!reason }}
      disabled={disabled}
      onPress={reason ? () => sayWhy(reason) : onPress}
      style={({ pressed }) => [styles.company, light ? styles.light : flat ? styles.flat : styles.dark, (pressed || disabled || !!reason) && styles.dimmed]}>
      {mark}
      <Text maxFontSizeMultiplier={LARGE_TEXT} style={[styles.companyLabel, { color: light ? '#000' : '#e3e3e3' }]}>
        {label}
      </Text>
    </Pressable>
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
      left={signedIn && <AccountPicture status={status} size={28} />}
      label={signedIn ? status.name || status.email : 'Nuzky account'}
      detail={signedIn ? 'Nuzky account' : undefined}
      value={status?.state === 'signedOut' ? 'Sign in' : undefined}
      onPress={() => router.push(status?.state === 'signedOut' && !status.email && !status.notice ? '/sign-in' : '/account')}
    />
  );
}

/** Your style's offer of the account, while nobody is signed in and there is a style to keep, until it is closed for good. */
export function SignInCard({ styled }: { styled: boolean }) {
  const router = useRouter();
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
      <Button height={44} label="Sign in" onPress={() => router.push('/sign-in')} />
    </View>
  );
}

const styles = StyleSheet.create({
  buttons: { gap: 10 },
  company: { minHeight: 52, borderRadius: 26, flexDirection: 'row', alignItems: 'center', justifyContent: 'center', gap: 10, paddingHorizontal: 20 },
  light: { backgroundColor: '#fff' },
  dark: { backgroundColor: '#131314', borderWidth: 1, borderColor: '#8e918f' },
  flat: { backgroundColor: '#ffffff14' },
  still: { boxShadow: [] },
  dimmed: { opacity: 0.6 },
  companyLabel: { fontFamily: font.semibold, fontSize: 16 },
  scan: { minHeight: 48, flexDirection: 'row', alignItems: 'center', justifyContent: 'center', gap: 9 },
  scanLabel: { color: color.accent, fontFamily: font.medium, fontSize: 15 },
  last: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, textAlign: 'center' },
  card: { backgroundColor: color.panel, borderRadius: 20, padding: 16, gap: 14 },
  head: { flexDirection: 'row', alignItems: 'flex-start', gap: 12 },
  title: { flex: 1, color: color.fg, fontFamily: font.semibold, fontSize: 15, lineHeight: 20 },
});
