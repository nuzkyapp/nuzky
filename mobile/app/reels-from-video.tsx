import { useRouter } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { ReelsPick } from '../src/ReelsPick';

/** Reels from a video, opened from Home. */
export default function ReelsFromVideo() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  return <ReelsPick bottom={Math.max(insets.bottom, 16) + 14} onBack={() => router.back()} />;
}
