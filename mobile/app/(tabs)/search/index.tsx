import { Stack, useRouter } from 'expo-router';
import { useState } from 'react';
import { FlatList, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { message, openProject, useEngine } from '../../../src/engine';
import { color, font, time } from '../../../src/theme';

export default function Search() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const projects = useEngine((s) => s.projects) ?? [];
  const [text, setText] = useState('');
  const found = projects.filter((p) => p.name.toLowerCase().includes(text.trim().toLowerCase()));

  const open = (path: string) =>
    openProject(path)
      .then(() => router.push('/editor'))
      .catch((e) => useEngine.setState({ error: message(e) }));

  return (
    <>
      <Stack.Screen
        options={{
          headerSearchBarOptions: {
            placeholder: 'Projects',
            placement: 'stacked',
            onChangeText: (e) => setText(e.nativeEvent.text),
            hideWhenScrolling: false,
          },
        }}
      />
      <FlatList
        contentInsetAdjustmentBehavior="automatic"
        style={styles.list}
        contentContainerStyle={{ paddingBottom: insets.bottom + 96 }}
        data={found}
        keyExtractor={(p) => p.path}
        ListEmptyComponent={<Text style={styles.empty}>{projects.length ? 'No project has that name.' : 'No projects yet.'}</Text>}
        renderItem={({ item }) => (
          <Pressable accessibilityRole="button" accessibilityLabel={`Open ${item.name}`} onPress={() => open(item.path)} style={styles.row}>
            <Text numberOfLines={1} style={styles.name}>
              {item.name}
            </Text>
            <Text style={styles.detail}>{time(item.durationUs)}</Text>
          </Pressable>
        )}
        ItemSeparatorComponent={() => <View style={styles.divider} />}
      />
    </>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1, backgroundColor: color.bg },
  row: { height: 52, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12, paddingHorizontal: 20 },
  name: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 15, fontVariant: ['tabular-nums'] },
  divider: { height: 1, backgroundColor: color.hairline, marginLeft: 20 },
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 15, textAlign: 'center', marginTop: 40 },
});
