import { useLocalSearchParams, useRouter } from 'expo-router';
import { useEffect } from 'react';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { message, openProject, seek, useEngine } from '../src/engine';
import { ReelsPick } from '../src/ReelsPick';

/** Reels from a video, opened from Home, or with `from` the editor for the video that is open there. */
export default function ReelsFromVideo() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const { from } = useLocalSearchParams<{ from?: 'editor' }>();
  const fixed = from === 'editor';

  // Playing a reel opens its project and a moment moves the playhead, so the editor gets both back.
  useEffect(() => {
    const { snapshot, transport } = useEngine.getState();
    if (!fixed || !snapshot) return;
    return () => {
      openProject(snapshot.path).then(
        () => seek(transport.tUs),
        (e) => message(e) && useEngine.setState({ error: message(e) }),
      );
    };
  }, [fixed]);

  return <ReelsPick bottom={Math.max(insets.bottom, 16) + 14} onBack={() => router.back()} fixed={fixed} />;
}
