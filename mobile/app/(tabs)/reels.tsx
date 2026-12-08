import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { ReelsPick } from '../../src/ReelsPick';

export default function Reels() {
  const insets = useSafeAreaInsets();
  return <ReelsPick bottom={insets.bottom + 84} />;
}
