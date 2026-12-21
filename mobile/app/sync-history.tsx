import { useFocusEffect, useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useCallback, useMemo, useState } from 'react';
import { ActivityIndicator, FlatList, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import {
  HISTORY_EMPTY,
  HISTORY_TABS,
  SYNCED_KINDS,
  SYNCED_NAME,
  changeLabel,
  clockLabel,
  currentOnes,
  dayLabel,
  entryKey,
  newestFirst,
  type HistoryEntry,
  type HistoryKind,
} from '../../src/lib/revisions';
import type { SyncRevision } from '../../src/lib/types';
import { useAccount } from '../src/account';
import { message, result } from '../src/engine';
import { color, font } from '../src/theme';
import { Button, GlassButton, NavBar, Segmented } from '../src/ui';

const TABS = HISTORY_TABS.map(({ id, label }) => ({ value: id, label }));

const load = () =>
  Promise.all(SYNCED_KINDS.map(async (kind) => (await result<SyncRevision[]>('syncHistory', { kind })).map((rev) => ({ kind, rev }))));

/** Every version of Your style and My caption styles the account keeps, from every computer and phone, the newest first. */
export default function SyncHistory() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const [tab, setTab] = useState<HistoryKind>('all');
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(() => {
    let live = true;
    setError(null);
    load().then(
      (lists) => live && setEntries(newestFirst(lists)),
      (e) => live && setError(message(e)),
    );
    return () => {
      live = false;
    };
  }, []);
  // What a restore or another device changed joins the list once it synced.
  useFocusEffect(
    useCallback(() => {
      let stop = refresh();
      const unsubscribe = useAccount.subscribe((s, before) => {
        if (s.sync?.syncedMs === before.sync?.syncedMs) return;
        stop();
        stop = refresh();
      });
      return () => {
        stop();
        unsubscribe();
      };
    }, [refresh]),
  );

  const shown = useMemo(() => (entries ?? []).filter((e) => tab === 'all' || e.kind === tab), [entries, tab]);
  const current = useMemo(() => currentOnes(entries ?? []), [entries]);

  const row = ({ item, index }: { item: HistoryEntry; index: number }) => {
    const { rev, kind } = item;
    const day = dayLabel(rev.atMs);
    const now = current.has(entryKey(item));
    const from = `${rev.computer}${rev.mine ? ', this phone' : ''} · ${clockLabel(rev.atMs)}${now ? ' · now' : ''}`;
    return (
      <>
        {(index === 0 || day !== dayLabel(shown[index - 1].rev.atMs)) && (
          <Text accessibilityRole="header" style={styles.day}>
            {day}
          </Text>
        )}
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`${SYNCED_NAME[kind]}, ${changeLabel(item)}, ${from}`}
          onPress={() =>
            router.push({ pathname: '/sync-version', params: { kind, revision: rev.revision, at: rev.atMs, now: now ? '1' : '' } })
          }
          style={styles.row}>
          <Text numberOfLines={2} style={styles.label}>
            {tab === 'all' && <Text style={styles.kind}>{SYNCED_NAME[kind]} · </Text>}
            {changeLabel(item)}
          </Text>
          <Text style={styles.from}>{from}</Text>
        </Pressable>
      </>
    );
  };

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={ChevronLeft} label="Back" onPress={() => router.back()} />} title="History" />
      <View style={styles.tabs}>
        <Segmented label="Show" options={TABS} value={tab} onChange={setTab} fill segmentStyle={styles.tab} />
      </View>
      {error && !entries ? (
        <View style={styles.state}>
          <Text accessibilityRole="alert" style={styles.text}>
            {error}
          </Text>
          <Button kind="raised" label="Try again" onPress={refresh} />
        </View>
      ) : !entries ? (
        <ActivityIndicator accessibilityLabel="Loading the history" color={color.muted} style={styles.state} />
      ) : (
        <FlatList
          data={shown}
          keyExtractor={entryKey}
          renderItem={row}
          contentContainerStyle={{ paddingBottom: insets.bottom + 24 }}
          ListEmptyComponent={<Text style={[styles.text, styles.state]}>{HISTORY_EMPTY[tab]}</Text>}
        />
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  tabs: { paddingHorizontal: 20, paddingVertical: 8 },
  tab: { minHeight: 38 },
  state: { padding: 20, gap: 16 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  day: { color: color.muted, fontFamily: font.semibold, fontSize: 13, paddingHorizontal: 20, paddingTop: 16, paddingBottom: 4 },
  row: { minHeight: 56, justifyContent: 'center', paddingHorizontal: 20, paddingVertical: 8, gap: 2 },
  label: { color: color.fg, fontFamily: font.medium, fontSize: 15, lineHeight: 20 },
  kind: { color: color.muted },
  from: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
});
