import { useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { ActivityIndicator, FlatList, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { when } from '../../src/lib/time';
import { message, result, useEngine } from '../src/engine';
import { hourCycle } from '../src/phone';
import { color, font } from '../src/theme';
import { GlassButton, NavBar } from '../src/ui';

type Sent = { kind: string; at: string; data: unknown };

const KINDS: Record<string, string> = {
  start: 'This phone, when Nuzky started',
  usage: 'What was used',
  error: 'An error',
  panic: 'A crash inside Nuzky',
  job: 'A job',
  aiTurn: 'An AI answer, without its words',
  aiChat: 'An AI conversation',
  report: 'A report you sent',
};

/** The newest of what this phone sent, word for word. */
export default function SentScreen() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const clock = hourCycle();
  const [events, setEvents] = useState<Sent[] | null>(null);
  useEffect(() => {
    let live = true;
    result<Sent[][]>('telemetrySent').then(
      (batches) => live && setEvents(batches.flatMap((batch) => [...batch].reverse())),
      (e) => {
        if (!live) return;
        setEvents([]);
        useEngine.setState({ error: message(e) });
      },
    );
    return () => {
      live = false;
    };
  }, []);
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back to Privacy" onPress={() => router.back()} />} title="What was sent" />
      {!events ? (
        <ActivityIndicator color={color.muted} style={styles.waiting} />
      ) : (
        <FlatList
          data={events}
          keyExtractor={(_, i) => String(i)}
          contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}
          ListEmptyComponent={<Text style={styles.empty}>Nothing was sent yet.</Text>}
          renderItem={({ item }) => (
            <View style={styles.event}>
              <Text style={styles.title}>
                {KINDS[item.kind] ?? item.kind}
                <Text style={styles.when}>{`  ${when(Date.parse(item.at), clock)}`}</Text>
              </Text>
              <Text selectable style={styles.data}>
                {JSON.stringify(item.data, null, 2)}
              </Text>
            </View>
          )}
        />
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  waiting: { marginTop: 32 },
  content: { paddingTop: 8, paddingHorizontal: 20, gap: 12 },
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 15, textAlign: 'center', marginTop: 24 },
  event: { backgroundColor: color.panel, borderRadius: 20, padding: 16, gap: 8 },
  title: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  when: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  data: { color: color.muted, fontFamily: font.mono, fontSize: 11, lineHeight: 16 },
});
