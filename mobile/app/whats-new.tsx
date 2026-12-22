import { useRouter } from 'expo-router';
import { ChevronDown, ChevronLeft, ChevronUp } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { FlatList, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { titled, type Notes } from '../../src/lib/notes';
import { color, font } from '../src/theme';
import { GlassButton, NavBar } from '../src/ui';
import { NOTES, read, useFresh } from '../src/whatsNew';

const longDate = (date: string) => {
  const [year, month, day] = date.split('-').map(Number);
  return new Date(year, month - 1, day).toLocaleDateString('en', { day: 'numeric', month: 'long', year: 'numeric' });
};

/** Bold and code marks of the notes, which stand in running text here. */
const bare = (text: string) => text.replace(/\*\*|`/g, '');

/** What each version brought to the phone, the newest first; the ones not read before say New. */
export default function WhatsNew() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const fresh = useFresh((s) => s.fresh);
  useEffect(read, []);
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back" onPress={() => router.back()} />} title="What's new" />
      <FlatList
        data={NOTES}
        keyExtractor={(notes) => notes.version}
        contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}
        renderItem={({ item }) => <Version notes={item} fresh={fresh.includes(item.version)} />}
      />
    </View>
  );
}

function Version({ notes, fresh }: { notes: Notes; fresh: boolean }) {
  const [open, setOpen] = useState(false);
  const Fold = open ? ChevronUp : ChevronDown;
  return (
    <View style={styles.version}>
      <View style={styles.head}>
        <Text accessibilityRole="header" style={styles.number}>
          Nuzky {notes.version.split('-')[0]}
        </Text>
        {fresh && <Text style={styles.fresh}>New</Text>}
        {notes.date && <Text style={styles.date}>{longDate(notes.date)}</Text>}
      </View>
      {notes.added.map((item, i) => {
        const { title, text } = titled(item);
        return (
          <View key={i} style={styles.item}>
            {title && <Text style={styles.title}>{title}</Text>}
            <Text style={styles.text}>{bare(text)}</Text>
          </View>
        );
      })}
      {notes.fixes.length > 0 && (
        <Pressable accessibilityRole="button" accessibilityState={{ expanded: open }} onPress={() => setOpen(!open)} style={styles.fold}>
          <Text style={styles.title}>Fixes</Text>
          <Text style={styles.date}>{notes.fixes.length}</Text>
          <Fold size={16} color={color.muted} />
        </Pressable>
      )}
      {open &&
        notes.fixes.map((fix, i) => (
          <Text key={i} style={styles.text}>
            {bare(fix)}
          </Text>
        ))}
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, gap: 20 },
  version: { backgroundColor: color.panel, borderRadius: 20, padding: 16, gap: 14 },
  head: { flexDirection: 'row', alignItems: 'baseline', gap: 8 },
  number: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  fresh: { flex: 1, color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  date: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, textAlign: 'right' },
  item: { gap: 4 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
  fold: { minHeight: 44, flexDirection: 'row', alignItems: 'center', gap: 8 },
});
