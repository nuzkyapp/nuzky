import { CircleCheck } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Animated, Image, StyleSheet, Text, View } from 'react-native';

import { checkAccount, useAccount } from '../account';
import { SignInButtons } from '../components/SignIn';
import { useReducedMotion } from '../phone';
import { LARGE_TEXT, color, font } from '../theme';
import { Continue, GLIDE, Heading, Quiet, Rise, Room } from './parts';

/** The optional account, with what it is good for. Somebody signed in sees as whom. */
export function AccountQuestion({ onNext }: { onNext: () => void }) {
  const status = useAccount((s) => s.status);
  useEffect(() => {
    checkAccount().catch(() => {});
  }, []);
  const signedIn = status?.state === 'signedIn' ? status : null;
  return (
    <>
      <Rise order={0}>
        <Heading>Take your work with you.</Heading>
      </Rise>
      <Rise order={1}>
        <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.text}>
          Sign in on your computer too, and your projects and your style are the same on both.
        </Text>
      </Rise>
      <Room style={styles.devices}>
        <Rise order={2}>
          <Devices />
        </Rise>
      </Room>
      {signedIn ? (
        <>
          <Rise order={3} style={styles.account}>
            <CircleCheck size={22} color={color.ok} />
            <View style={styles.who}>
              <Text style={styles.name}>You&apos;re signed in</Text>
              <Text numberOfLines={1} style={styles.email}>
                {signedIn.email}
              </Text>
            </View>
          </Rise>
          <Rise order={4}>
            <Continue onPress={onNext} />
          </Rise>
        </>
      ) : (
        <>
          <Rise order={3}>
            <SignInButtons plain onSignedIn={onNext} />
          </Rise>
          <Rise order={4} style={styles.later}>
            <Quiet label="Not now" onPress={onNext} />
          </Rise>
        </>
      )}
      <Rise order={5}>
        <Text style={styles.note}>Videos go straight between your devices.</Text>
      </Rise>
    </>
  );
}

/** One video, first on the phone and then, as a copy that slides out of it, on the computer. */
function Devices() {
  const calm = useReducedMotion();
  const [across] = useState(() => new Animated.Value(calm ? 1 : 0));
  useEffect(() => {
    if (calm) return;
    const goes = Animated.timing(across, { toValue: 1, duration: 720, delay: 260, easing: GLIDE, useNativeDriver: true });
    goes.start();
    return () => goes.stop();
  }, [across, calm]);
  const slides = across.interpolate({ inputRange: [0, 1], outputRange: [-64, 0] });
  const sharp = across.interpolate({ inputRange: [0, 0.35], outputRange: [0, 1], extrapolate: 'clamp' });
  return (
    <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={styles.stage}>
      <Animated.View style={[styles.computer, { opacity: sharp, transform: [{ translateX: slides }] }]}>
        <View style={styles.screen}>
          <Image source={require('../../assets/welcome/computer.jpg')} style={{ width: 240, height: 150 }} />
          <Text allowFontScaling={false} style={[styles.caption, styles.wide]}>
            right on the <Text style={styles.key}>takeoff</Text>
          </Text>
          <View style={styles.edge} />
        </View>
        <View style={styles.base} />
      </Animated.View>
      <View style={styles.phone}>
        <View style={styles.glass}>
          <Image source={require('../../assets/welcome/phone.jpg')} style={{ width: 86, height: 164 }} />
          <Text allowFontScaling={false} style={[styles.caption, styles.tall]}>
            right on the{'\n'}
            <Text style={styles.key}>takeoff</Text>
          </Text>
          <View style={[styles.edge, styles.phoneEdge]} />
        </View>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 22, marginTop: 8 },
  devices: { alignItems: 'center', paddingVertical: 14 },
  stage: { width: 350, height: 168 },
  computer: { position: 'absolute', left: 64, top: 0, width: 276, height: 157 },
  screen: {
    position: 'absolute',
    left: 18,
    width: 240,
    height: 150,
    borderTopLeftRadius: 10,
    borderTopRightRadius: 10,
    overflow: 'hidden',
    backgroundColor: '#003d92',
  },
  edge: { ...StyleSheet.absoluteFill, borderWidth: 1, borderColor: '#ffffff33', borderTopLeftRadius: 10, borderTopRightRadius: 10 },
  base: { position: 'absolute', top: 150, width: 276, height: 7, backgroundColor: color.raised, borderBottomLeftRadius: 6, borderBottomRightRadius: 6 },
  phone: { position: 'absolute', left: 6, top: 0, padding: 4, borderRadius: 19, backgroundColor: color.bg },
  glass: { width: 86, height: 164, borderRadius: 15, overflow: 'hidden', backgroundColor: '#003d92' },
  phoneEdge: { borderColor: '#ffffff4d', borderRadius: 15 },
  caption: { position: 'absolute', left: 0, right: 0, textAlign: 'center', color: '#fff', fontFamily: font.bold },
  wide: { top: 116, fontSize: 14, lineHeight: 17, paddingLeft: 18 },
  tall: { top: 112, fontSize: 12, lineHeight: 15 },
  key: { color: '#ffd60a' },
  account: { flexDirection: 'row', alignItems: 'center', gap: 12, padding: 16, marginBottom: 14, borderRadius: 16, backgroundColor: '#ffffff0d' },
  who: { flex: 1, gap: 2 },
  name: { color: color.fg, fontFamily: font.semibold, fontSize: 16 },
  email: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  later: { marginTop: 4 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 17, textAlign: 'center', marginTop: 4 },
});
