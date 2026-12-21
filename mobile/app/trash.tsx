import { useFocusEffect, useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useCallback, useState } from 'react';
import { Alert, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { showActionSheet } from '../src/ActionSheet';
import { call, message, result, useEngine } from '../src/engine';
import { amount } from '../src/errors';
import { restoreProjects } from '../src/library';
import { say } from '../src/Messages';
import { color, font, time } from '../src/theme';
import type { Trashed } from '../src/types';
import { Button, GlassButton, Group, NavBar, Row } from '../src/ui';

const left = (days: number) => (days === 0 ? 'Goes today' : days === 1 ? '1 day left' : `${days} days left`);

/** The deleted projects, to put back or to delete for good. */
export default function Trash() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const [projects, setProjects] = useState<Trashed[] | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(
    () =>
      call<Trashed[]>('trashed')
        .then(setProjects)
        .catch((e) => useEngine.setState({ error: message(e) })),
    [],
  );
  useFocusEffect(
    useCallback(() => {
      load();
    }, [load]),
  );

  const run = async (work: () => Promise<unknown>) => {
    if (busy) return;
    setBusy(true);
    await work().catch((e) => useEngine.setState({ error: message(e) }));
    await load();
    setBusy(false);
  };

  const remove = (ids: string[] | null) =>
    run(async () => {
      const { freed } = await result<{ freed: number }>('deleteTrashed', { ids });
      say(freed > 1e6 ? `Deleted. ${amount(freed)} is free again.` : 'Deleted.');
    });

  const ask = (title: string, ids: string[] | null) =>
    Alert.alert(title, 'This cannot be undone. Your originals in Photos and Files stay.', [
      { text: 'Cancel', style: 'cancel' },
      { text: 'Delete', style: 'destructive', onPress: () => remove(ids) },
    ]);

  const menu = (p: Trashed) =>
    showActionSheet(
      {
        title: p.name,
        options: ['Put back', 'Delete now', 'Cancel'],
        cancelButtonIndex: 2,
        destructiveButtonIndex: 1,
        userInterfaceStyle: 'dark',
      },
      (i) => {
        if (i === 0) run(() => restoreProjects([p.id]));
        else if (i === 1) ask(`Delete “${p.name}”?`, [p.id]);
      },
    );

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back" onPress={() => router.back()} />} title="Trash" />
      <ScrollView contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}>
        {projects?.length === 0 && <Text style={styles.empty}>No deleted projects.</Text>}
        {!!projects?.length && (
          <>
            <Group>
              {projects.map((p) => (
                <Row
                  key={p.id}
                  label={p.name}
                  detail={p.durationUs > 0 ? `${time(p.durationUs)} · ${left(p.daysLeft)}` : left(p.daysLeft)}
                  disabled={busy}
                  onPress={() => menu(p)}
                />
              ))}
            </Group>
            <Button
              kind="raised"
              danger
              label="Empty Trash"
              disabled={busy}
              onPress={() => ask(projects.length === 1 ? 'Delete 1 project?' : `Delete ${projects.length} projects?`, null)}
            />
          </>
        )}
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, gap: 20 },
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 15, textAlign: 'center', marginTop: 24 },
});
