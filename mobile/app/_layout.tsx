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
import { AppState, Platform, Text, View } from 'react-native';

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
        <Stack.Screen name="sounds" options={sheet(SOUNDS_HEIGHT)} />
        <Stack.Screen name="reels-review" options={{ gestureEnabled: false }} />
        <Stack.Screen name="ai-picker" options={fitted} />
        <Stack.Screen name="claude-key" options={fitted} />
      </Stack>
      <ActionSheetHost />
    </>
  );
}

const SHEET_RADIUS = 34;
const SOUNDS_HEIGHT = Platform.OS === 'ios' ? 0.96 : 740 / 844;

const sheetSurface: NativeStackNavigationOptions = {
  presentation: 'formSheet',
  sheetGrabberVisible: true,
  sheetCornerRadius: liquidGlass ? undefined : SHEET_RADIUS,
  contentStyle: liquidGlass
    ? { backgroundColor: 'transparent' }
    : {
        backgroundColor: color.panel,
        borderColor: color.rim,
        borderTopWidth: 1,
        borderLeftWidth: 1,
        borderRightWidth: 1,
        borderTopLeftRadius: SHEET_RADIUS,
        borderTopRightRadius: SHEET_RADIUS,
      },
};

const fitted: NativeStackNavigationOptions = { ...sheetSurface, sheetAllowedDetents: 'fitToContents' };

const sheet = (height: number): NativeStackNavigationOptions => ({ ...sheetSurface, sheetAllowedDetents: [height] });
