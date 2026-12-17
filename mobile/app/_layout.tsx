import { JetBrainsMono_400Regular, JetBrainsMono_500Medium, JetBrainsMono_600SemiBold } from '@expo-google-fonts/jetbrains-mono';
import {
  Inter_400Regular,
  Inter_500Medium,
  Inter_600SemiBold,
  Inter_700Bold,
  Inter_800ExtraBold,
  useFonts,
} from '@expo-google-fonts/inter';
import { Stack, type NativeStackNavigationOptions } from 'expo-router';
import { StatusBar } from 'expo-status-bar';
import { useEffect } from 'react';
import { AppState, Text, View } from 'react-native';

import { ActionSheetHost } from '../src/ActionSheet';
import { call, message, startEngine, useEngine } from '../src/engine';
import { color, font, liquidGlass } from '../src/theme';

export default function Root() {
  const [fonts] = useFonts({
    Inter_400Regular,
    Inter_500Medium,
    Inter_600SemiBold,
    Inter_700Bold,
    Inter_800ExtraBold,
    JetBrainsMono_400Regular,
    JetBrainsMono_500Medium,
    JetBrainsMono_600SemiBold,
  });
  const ready = useEngine((s) => s.ready);
  const error = useEngine((s) => s.error);

  useEffect(() => {
    startEngine().catch((e) => useEngine.setState({ error: message(e) }));
    const sub = AppState.addEventListener('change', (state) => {
      if (state === 'background' && useEngine.getState().ready) call('flush').catch(() => {});
    });
    return () => sub.remove();
  }, []);

  if (!fonts || !ready) {
    return (
      <View style={{ flex: 1, backgroundColor: color.bg, justifyContent: 'center', padding: 32 }}>
        {fonts && error && <Text style={{ color: color.fg, fontFamily: font.regular, fontSize: 15 }}>{error}</Text>}
      </View>
    );
  }
  return (
    <>
      <StatusBar style="light" />
      <Stack screenOptions={{ headerShown: false, orientation: 'portrait', contentStyle: { backgroundColor: color.bg } }}>
        <Stack.Screen name="(tabs)" />
        <Stack.Screen name="editor" options={{ gestureEnabled: false, orientation: 'all' }} />
        <Stack.Screen name="new" options={{ presentation: 'fullScreenModal' }} />
        <Stack.Screen name="setup" options={{ gestureEnabled: false }} />
        <Stack.Screen name="add-media" options={sheet(0.72)} />
        <Stack.Screen name="sounds" options={sheet(0.78)} />
        <Stack.Screen name="reels-review" options={{ gestureEnabled: false }} />
        <Stack.Screen name="ai-picker" options={fitted} />
        <Stack.Screen name="claude-key" options={fitted} />
      </Stack>
      <ActionSheetHost />
    </>
  );
}

/** A short sheet as tall as what it holds. */
const fitted: NativeStackNavigationOptions = {
  presentation: 'formSheet',
  sheetAllowedDetents: 'fitToContents',
  sheetGrabberVisible: true,
  contentStyle: { backgroundColor: liquidGlass ? 'transparent' : color.panel },
};

/** A library over the editor: the system sheet, glass on iOS 26 and the solid panel before it. */
const sheet = (height: number): NativeStackNavigationOptions => ({
  presentation: 'formSheet',
  sheetAllowedDetents: [height],
  sheetGrabberVisible: true,
  sheetCornerRadius: liquidGlass ? undefined : 20,
  contentStyle: { backgroundColor: liquidGlass ? 'transparent' : color.panel },
});
