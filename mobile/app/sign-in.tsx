import { useRouter } from 'expo-router';
import { Play, X } from 'lucide-react-native';
import { Image, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { SignInButtons } from '../src/components/SignIn';
import { useEngine } from '../src/engine';
import { EdgeButtons } from '../src/Screen';
import { LARGE_TEXT, color, font } from '../src/theme';
import { GlassButton } from '../src/ui';
import { useBack } from '../src/useBack';

/** What the account is for and the ways into it, from Settings. */
export default function SignIn() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const leave = () => {
    if (router.canGoBack()) router.back();
    else router.replace('/');
  };
  useBack(() => {
    leave();
    return true;
  });
  return (
    <View style={styles.screen}>
      <ScrollView
        alwaysBounceVertical={false}
        contentContainerStyle={[styles.content, { paddingTop: insets.top + 8, paddingBottom: Math.max(insets.bottom, 20) + 8 }]}>
        <EdgeButtons>
          <GlassButton Icon={X} label="Not now" onPress={leave} style={styles.close} />
        </EdgeButtons>
        <View style={styles.middle}>
          <Devices />
          <Text accessibilityRole="header" maxFontSizeMultiplier={LARGE_TEXT} style={styles.title}>
            Your projects, on your phone and computer
          </Text>
          <Text style={styles.text}>Use the same account on both. Videos copy straight between them over Wi-Fi.</Text>
        </View>
        <SignInButtons onSignedIn={leave} />
      </ScrollView>
    </View>
  );
}

/** A cut as the timeline draws it: captions over the video over its sound. */
const TRACKS = [
  { tint: color.captions, clips: [3, 2, 4, 3] },
  { tint: color.video, clips: [5, 3, 6] },
  { tint: color.sound, clips: [14] },
];

/** The person's last project, or none yet, over its timeline. */
function Cut({ poster, small }: { poster?: string; small?: boolean }) {
  return (
    <View style={styles.cut}>
      <View style={styles.picture}>
        {poster ? (
          <Image source={{ uri: `file://${poster}` }} resizeMode="cover" style={StyleSheet.absoluteFill} />
        ) : (
          <View style={[styles.play, small && styles.playSmall]}>
            <Play size={small ? 11 : 18} color="#000" fill="#000" />
          </View>
        )}
      </View>
      <View style={[styles.tracks, small && styles.tracksSmall]}>
        {TRACKS.map(({ tint, clips }) => (
          <View key={tint} style={styles.track}>
            {clips.map((length, i) => (
              <View key={i} style={[styles.clip, { flex: length, backgroundColor: tint, height: small ? 6 : 10 }]} />
            ))}
          </View>
        ))}
        <View style={styles.playhead} />
      </View>
    </View>
  );
}

/** The same cut on a computer and on a phone. */
function Devices() {
  const poster = useEngine((s) => s.projects?.find((p) => p.poster)?.poster) ?? undefined;
  return (
    <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={styles.devices}>
      <View style={styles.laptop}>
        <Cut poster={poster} />
      </View>
      <View style={styles.base} />
      <View style={styles.halo}>
        <View style={styles.phone}>
          <Cut poster={poster} small />
        </View>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { flexGrow: 1, paddingHorizontal: 20, gap: 24 },
  close: { alignSelf: 'flex-start', marginLeft: -4 },
  middle: { flexGrow: 1, justifyContent: 'center' },
  title: { color: color.fg, fontFamily: font.bold, fontSize: 28, lineHeight: 34, letterSpacing: -0.6, marginTop: 30 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 16, lineHeight: 23, marginTop: 10 },
  devices: { width: 330, height: 226, alignSelf: 'center' },
  laptop: { position: 'absolute', left: 20, top: 0, width: 284, height: 178, borderRadius: 14, padding: 7, backgroundColor: '#000', borderWidth: 1, borderColor: '#ffffff33' },
  cut: { flex: 1, borderRadius: 8, overflow: 'hidden', backgroundColor: color.well },
  picture: { flex: 1, alignItems: 'center', justifyContent: 'center', backgroundColor: color.panel },
  play: { width: 44, height: 44, borderRadius: 22, paddingLeft: 3, alignItems: 'center', justifyContent: 'center', backgroundColor: color.fg },
  playSmall: { width: 28, height: 28, paddingLeft: 2 },
  tracks: { gap: 3, padding: 8 },
  tracksSmall: { gap: 2, padding: 5, paddingBottom: 9 },
  track: { flexDirection: 'row', gap: 2 },
  clip: { borderRadius: 3 },
  playhead: { position: 'absolute', top: 3, bottom: 3, left: '46%', width: 2, borderRadius: 1, backgroundColor: color.playhead },
  base: { position: 'absolute', left: 0, top: 182, width: 324, height: 10, borderBottomLeftRadius: 10, borderBottomRightRadius: 10, borderTopLeftRadius: 3, borderTopRightRadius: 3, backgroundColor: color.raised },
  halo: { position: 'absolute', right: -6, top: 40, padding: 6, borderRadius: 25, backgroundColor: color.bg },
  phone: { width: 92, height: 184, borderRadius: 19, padding: 5, backgroundColor: '#000', borderWidth: 1, borderColor: '#ffffff40' },
});
