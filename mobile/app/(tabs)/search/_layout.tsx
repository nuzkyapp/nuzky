import { Stack } from 'expo-router';

import { color, font } from '../../../src/theme';

export default function SearchLayout() {
  return (
    <Stack
      screenOptions={{
        headerLargeTitle: true,
        headerTransparent: true,
        headerTintColor: color.fg,
        headerUserInterfaceStyle: 'dark',
        headerLargeTitleStyle: { fontFamily: font.bold, color: color.fg },
        headerTitleStyle: { fontFamily: font.semibold, color: color.fg },
        contentStyle: { backgroundColor: color.bg },
      }}>
      <Stack.Screen name="index" options={{ title: 'Search' }} />
    </Stack>
  );
}
