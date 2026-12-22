import { useLocalSearchParams, useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useMemo } from 'react';
import { FlatList, Linking, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { message, useEngine } from '../src/engine';
import { licences } from '../src/licences';
import { color, font } from '../src/theme';
import { GlassButton, Group, NavBar, Row } from '../src/ui';

/** The paragraphs of a licence, whose lines were broken for a wide terminal; lists and tables keep theirs. */
const paragraphs = (text: string) =>
  text
    .split(/\n\s*\n/)
    .map((block) => block.replace(/\n(?!\s{3,}|\s*(?:[-*•=]|\(?\w{1,3}[.)]))\s*/g, ' ').trim())
    .filter(Boolean);

/** One licence in full. */
export default function Licence() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const { group, index } = useLocalSearchParams<{ group: string; index: string }>();
  const { groups, texts } = licences();
  const item = groups[Number(group)]?.items[Number(index)];
  const blocks = useMemo(() => item?.texts.flatMap(({ by, text }) => [...by, ...paragraphs(texts[text])]) ?? [], [item, texts]);
  if (!item) return null;
  const { url } = item;
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        left={<GlassButton Icon={ChevronLeft} label="Back to Licences" onPress={() => router.back()} />}
        title={item.name}
        subtitle={[item.version, item.licence].filter(Boolean).join(' · ')}
      />
      <FlatList
        data={blocks}
        keyExtractor={(_, i) => String(i)}
        contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}
        ListHeaderComponent={
          url ? (
            <Group style={styles.link}>
              <Row
                label={item.name === 'Nuzky' ? 'Source code' : 'Where it comes from'}
                onPress={() => Linking.openURL(url).catch((e) => useEngine.setState({ error: message(e) }))}
              />
            </Group>
          ) : undefined
        }
        renderItem={({ item: text }) => (
          <Text selectable style={styles.text}>
            {text}
          </Text>
        )}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20 },
  link: { paddingBottom: 16 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 19, paddingBottom: 12 },
});
