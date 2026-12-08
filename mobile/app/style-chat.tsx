import { useRouter } from 'expo-router';
import { useEffect } from 'react';
import { View } from 'react-native';

import { useAi } from '../src/ai';
import { AiPanel, useAiPanelHeight } from '../src/editor/panels/Ai';
import { loadStyle } from '../src/style';
import { color } from '../src/theme';
import { YourStyle } from '../src/YourStyle';

/** Your style with the AI panel over it, to talk the style through; what the AI changes shows at once. */
export default function StyleChat() {
  const router = useRouter();
  const height = useAiPanelHeight();
  useEffect(() => useAi.subscribe((s, prev) => prev.turn && !s.turn && loadStyle().catch(() => {})), []);
  return (
    <View style={{ flex: 1, backgroundColor: color.bg }}>
      <YourStyle bottom={height + 24} />
      <AiPanel about="style" onClose={() => router.back()} />
    </View>
  );
}
