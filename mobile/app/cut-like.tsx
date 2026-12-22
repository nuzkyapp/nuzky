import { useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useEffect } from 'react';
import { StyleSheet, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { LikedVideo, useLikedBack } from '../src/components/LikedVideo';
import { stopCopying } from '../src/picked';
import { color } from '../src/theme';
import { GlassButton, NavBar } from '../src/ui';

/** Has the AI cut the open project like a finished video the user likes. */
export default function CutLike() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  useEffect(() => stopCopying, []);
  const back = useLikedBack('project', true);
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back" onPress={() => back() || router.back()} />} title="Cut like a video" />
      <LikedVideo mode="project" />
    </View>
  );
}

const styles = StyleSheet.create({ screen: { flex: 1, backgroundColor: color.bg } });
