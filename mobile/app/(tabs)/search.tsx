import { useRouter } from 'expo-router';
import { Search as SearchIcon } from 'lucide-react-native';
import { useState } from 'react';
import { ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { message, openProject, useEngine } from '../../src/engine';
import { color, font, time } from '../../src/theme';
import { Group, Row, ScreenTitle } from '../../src/ui';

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
    <SafeAreaView edges={['top']} style={styles.screen}>
      <ScrollView
        contentInsetAdjustmentBehavior="never"
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="on-drag"
        contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 96 }]}>
        <View style={styles.titleRow}>
          <ScreenTitle large>Search</ScreenTitle>
        </View>
        <View style={styles.field}>
          <SearchIcon size={18} color={color.muted} />
          <TextInput
            value={text}
            onChangeText={setText}
            placeholder="Projects"
            placeholderTextColor={color.muted}
            returnKeyType="search"
            autoCorrect={false}
            autoCapitalize="none"
            clearButtonMode="while-editing"
            keyboardAppearance="dark"
            accessibilityLabel="Search projects"
            style={styles.input}
          />
        </View>
        {found.length > 0 ? (
          <Group>
            {found.map((p) => (
              <Row key={p.path} label={p.name} value={time(p.durationUs)} onPress={() => open(p.path)} />
            ))}
          </Group>
        ) : (
          <Text style={styles.empty}>{projects.length ? 'No project has that name.' : 'No projects yet.'}</Text>
        )}
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 4, paddingHorizontal: 20, gap: 16 },
  titleRow: { minHeight: 44, justifyContent: 'center' },
  field: {
    height: 44,
    borderRadius: 22,
    backgroundColor: color.panel,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 10,
    paddingHorizontal: 14,
  },
  input: { flex: 1, height: 44, color: color.fg, fontFamily: font.regular, fontSize: 15, paddingVertical: 0 },
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 15, textAlign: 'center', marginTop: 24 },
});
