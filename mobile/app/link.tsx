import { useLocalSearchParams, useRouter } from 'expo-router';
import { ArrowRight, Laptop, Smartphone } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { ActivityIndicator, StyleSheet, Text, View } from 'react-native';

import { signInWithCode, useAccount } from '../src/account';
import { message, result } from '../src/engine';
import { say } from '../src/Messages';
import { setSettings } from '../src/settings';
import { LARGE_TEXT, color, font } from '../src/theme';
import { Button, FitSheet } from '../src/ui';

type Offer = { email: string; name: string | null; computer: string };

/** Whose account a scanned code signs in to, and the question whether to: the code may be somebody else's. The page the
 * phone's camera opens leads here too, as `nuzky://link?secret=…`. */
export default function Link() {
  const router = useRouter();
  const params = useLocalSearchParams<{ code?: string; secret?: string }>();
  const code = params.code ?? `nuzky://link?secret=${params.secret ?? ''}`;
  const now = useAccount((s) => (s.status?.state === 'signedIn' ? s.status.email : null));
  const signing = useAccount((s) => s.action === 'signingIn');
  const [offer, setOffer] = useState<Offer | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  useEffect(() => {
    result<Offer>('accountReadCode', { code })
      .then(setOffer)
      .catch((e) => setWhy(message(e)));
  }, [code]);

  const leave = () => (router.canGoBack() ? router.back() : router.replace('/'));
  const go = async () => {
    const failed = await signInWithCode(code);
    if (failed) return setWhy(failed);
    setSettings({ signInOffered: true });
    say(`Signed in. Your projects copy with ${offer?.computer} while both are on the same Wi-Fi.`);
    router.dismissTo('/');
  };
  const same = offer && now === offer.email;
  return (
    <FitSheet title={why ? "That code can't be used" : same ? 'You are signed in already' : 'Sign in with the code?'}>
      <View style={styles.content}>
        {why ? (
          <>
            <Text style={styles.text}>{why}</Text>
            <Button label="Scan again" onPress={() => router.replace('/scan')} />
          </>
        ) : !offer ? (
          <ActivityIndicator accessibilityLabel="Reading the code" color={color.muted} style={styles.waiting} />
        ) : (
          <>
            <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={styles.devices}>
              <View style={styles.device}>
                <Laptop size={28} color={color.fg} />
              </View>
              <ArrowRight size={20} color={color.subtle} />
              <View style={styles.device}>
                <Smartphone size={28} color={color.fg} />
              </View>
            </View>
            <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.email}>
              {offer.email}
            </Text>
            <Text style={[styles.text, styles.centred]}>
              {same
                ? `It is the account on ${offer.computer}.`
                : `The code is from ${offer.computer}. Only go on if that is your computer: your projects will copy to it.${now ? ` ${now} signs out on this phone.` : ''}`}
            </Text>
            {!same && <Button label={signing ? 'Signing in…' : 'Sign in'} disabled={signing} onPress={go} />}
          </>
        )}
        <Button kind="raised" label={same ? 'Done' : 'Not now'} disabled={signing} onPress={leave} />
      </View>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { gap: 12, paddingHorizontal: 20 },
  waiting: { marginVertical: 32 },
  devices: { flexDirection: 'row', alignItems: 'center', justifyContent: 'center', gap: 16, marginTop: 8 },
  device: { width: 62, height: 62, borderRadius: 18, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  email: { color: color.fg, fontFamily: font.semibold, fontSize: 19, textAlign: 'center', marginTop: 6 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  centred: { textAlign: 'center', marginBottom: 6 },
});
