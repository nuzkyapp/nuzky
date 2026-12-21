import { useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useEffect } from 'react';
import { StyleSheet, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { LearnVideos } from '../src/components/LearnVideos';
import { LikedVideo, useLikedBack } from '../src/components/LikedVideo';
import { stopCopying, useCopying } from '../src/picked';
import { showLearning, useStyle, type LearnTab } from '../src/style';
import { color } from '../src/theme';
import { GlassButton, NavBar, Segmented } from '../src/ui';

/** Learns the style from videos the creator cut before: recordings with the finished videos cut from them, or a finished
 * video they like alone. */
export default function StyleLearn() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const tab = useStyle((s) => s.tab);
  const copying = useCopying((s) => s.running !== null);
  useEffect(() => {
    showLearning(true);
    return () => {
      stopCopying();
      showLearning(false);
    };
  }, []);
  const back = useLikedBack('style', tab === 'liked');
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back" onPress={() => back() || router.back()} />} title="Learn my style" />
      <Segmented<LearnTab>
        label="Learn from"
        fill
        disabled={copying}
        value={tab}
        options={[
          { value: 'videos', label: 'My videos' },
          { value: 'liked', label: 'A video you like' },
        ]}
        onChange={(tab) => useStyle.setState({ tab })}
        style={styles.tabs}
        segmentStyle={styles.tab}
      />
      {tab === 'videos' ? <LearnVideos /> : <LikedVideo mode="style" />}
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  tabs: { marginHorizontal: 20, marginTop: 8 },
  tab: { minHeight: 38 },
});
