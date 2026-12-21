import { useRouter } from 'expo-router';
import { ChevronLeft, ChevronRight } from 'lucide-react-native';
import { useMemo } from 'react';
import { Platform, Pressable, SectionList, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { licences } from '../src/licences';
import { color, font } from '../src/theme';
import { GlassButton, NavBar } from '../src/ui';

/** Nuzky's own licence, then those of everything the app ships. */
export default function Licences() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const sections = useMemo(
    () =>
      licences().groups.map(({ title, items }, group) => ({
        title,
        data: items.map((item, index) => ({ ...item, group, index })).filter(({ system }) => !system || system === Platform.OS),
      })),
    [],
  );
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back to Settings" onPress={() => router.back()} />} title="Licences" />
      <SectionList
        sections={sections}
        keyExtractor={(item) => `${item.group}:${item.index}`}
        stickySectionHeadersEnabled={false}
        contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}
        renderSectionHeader={({ section }) =>
          section.title ? (
            <Text accessibilityRole="header" style={styles.title}>
              {section.title}
            </Text>
          ) : null
        }
        renderItem={({ item, index, section }) => (
          <Pressable
            accessibilityRole="button"
            onPress={() => router.push({ pathname: '/licence', params: { group: item.group, index: item.index } })}
            style={[styles.row, index === 0 && styles.first, index === section.data.length - 1 && styles.last]}>
            <Text numberOfLines={1} style={styles.name}>
              {item.name}
            </Text>
            <Text numberOfLines={1} style={styles.licence}>
              {item.licence}
            </Text>
            <ChevronRight size={14} color={color.subtle} />
          </Pressable>
        )}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20 },
  title: { color: color.muted, fontFamily: font.semibold, fontSize: 13, paddingTop: 20, paddingBottom: 8 },
  row: {
    minHeight: 52,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    paddingHorizontal: 16,
    backgroundColor: color.panel,
    borderTopWidth: 1,
    borderColor: color.hairline,
  },
  first: { borderTopWidth: 0, borderTopLeftRadius: 20, borderTopRightRadius: 20 },
  last: { borderBottomLeftRadius: 20, borderBottomRightRadius: 20 },
  name: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  licence: { maxWidth: '45%', color: color.muted, fontFamily: font.regular, fontSize: 13 },
});
