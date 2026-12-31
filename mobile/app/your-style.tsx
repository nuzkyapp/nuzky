import { useRouter } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { YourStyle } from '../src/YourStyle';

/** Your style on a screen of its own, while its tab shows a team. */
export default function OwnStyle() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  return <YourStyle bottom={insets.bottom + 24} onBack={() => router.back()} onTalk={() => router.push('/style-chat')} />;
}
