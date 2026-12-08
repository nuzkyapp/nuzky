import { useRouter } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { YourStyle } from '../../src/YourStyle';

export default function Style() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  return <YourStyle bottom={insets.bottom + 96} onTalk={() => router.push('/style-chat')} />;
}
