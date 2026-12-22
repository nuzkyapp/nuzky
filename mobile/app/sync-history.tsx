import { useFocusEffect, useLocalSearchParams, useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useCallback, useMemo, useState } from 'react';
import { ActivityIndicator, Alert, FlatList, Pressable, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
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
  withKept,
  type HistoryEntry,
  type HistoryKind,
} from '../../src/lib/revisions';
import type { StyleView, SyncRevision } from '../../src/lib/types';
import { checkAccount, useAccount } from '../src/account';
import { message, result } from '../src/engine';
import { hourCycle } from '../src/phone';
import { changeStyle, loadStyle, useStyle } from '../src/style';
import { LARGE_TEXT, color, font } from '../src/theme';
import { Button, GlassButton, NavBar, Segmented } from '../src/ui';

const TABS = HISTORY_TABS.map(({ id, label }) => ({ value: id, label }));

const HERE = 'This phone';

const load = () =>
  Promise.all(SYNCED_KINDS.map(async (kind) => (await result<SyncRevision[]>('syncHistory', { kind })).map((rev) => ({ kind, rev }))));

/** Every version of Your style this phone keeps and, signed in, those of it and of My caption styles the account keeps from
 * every computer and phone, in one list, the newest first. */
export default function SyncHistory() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const params = useLocalSearchParams<{ kind?: HistoryKind }>();
  const large = useWindowDimensions().fontScale >= LARGE_TEXT;
  const status = useAccount((s) => s.status);
  const signedIn = status?.state === 'signedIn';
  const view = useStyle((s) => s.view);
  const unread = useStyle((s) => (s.view ? null : s.error));
  const [chosen, setTab] = useState<HistoryKind>(params.kind ?? 'all');
  const [synced, setSynced] = useState<HistoryEntry[][] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const tab = signedIn ? chosen : 'style';

  const refresh = useCallback(() => {
    if (!signedIn) return () => {};
    let live = true;
    setError(null);
    load().then(
      (lists) => live && setSynced(lists),
      (e) => live && setError(message(e)),
    );
    return () => {
      live = false;
    };
  }, [signedIn]);
  useFocusEffect(
    useCallback(() => {
      checkAccount().catch(() => {});
      loadStyle();
    }, []),
  );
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

  const entries = useMemo(() => {
    const [style = [], captions = []] = signedIn ? (synced ?? []) : [];
    return newestFirst([withKept(style, view?.versions ?? [], HERE), captions]);
  }, [signedIn, synced, view]);
  const shown = useMemo(() => entries.filter((e) => tab === 'all' || e.kind === tab), [entries, tab]);
  const current = useMemo(() => {
    const now = currentOnes(entries);
    const here = entries.find((e) => e.kind === 'style' && e.version !== undefined && e.version === view?.version);
    return here ? new Set([...now].filter((key) => !key.startsWith('style:')).concat(entryKey(here))) : now;
  }, [entries, view]);
  const waiting = !view || (signedIn && !synced && !error);

  const row = ({ item, index }: { item: HistoryEntry; index: number }) => {
    const { rev, kind, version } = item;
    const day = dayLabel(rev.atMs);
    const now = current.has(entryKey(item));
    const from = `${rev.mine ? HERE : rev.computer} · ${clockLabel(rev.atMs, hourCycle())}${now ? ' · now' : ''}`;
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
            router.push({
              pathname: '/sync-version',
              params: { kind, revision: rev.revision, at: rev.atMs, now: now ? '1' : '', version: version ?? '' },
            })
          }
          style={styles.row}>
          <Text numberOfLines={large ? undefined : 2} style={styles.label}>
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
      {signedIn && (
        <View style={styles.tabs}>
          <Segmented label="Show" options={TABS} value={tab} onChange={setTab} fill segmentStyle={styles.tab} />
        </View>
      )}
      {unread ? (
        <View style={styles.state}>
          <Text accessibilityRole="alert" style={styles.text}>
            Your style couldn't be read. {unread}
          </Text>
          <Button kind="raised" height={44} label="Try again" onPress={loadStyle} />
        </View>
      ) : waiting ? (
        <ActivityIndicator accessibilityLabel="Loading the history" color={color.muted} style={styles.state} />
      ) : (
        <FlatList
          data={shown}
          keyExtractor={entryKey}
          renderItem={row}
          contentContainerStyle={{ paddingBottom: insets.bottom + 24 }}
          ListHeaderComponent={
            signedIn && error && !synced ? (
              <View style={styles.state}>
                <Text accessibilityRole="alert" style={styles.text}>
                  {error}
                </Text>
                <Button kind="raised" height={44} label="Try again" onPress={refresh} />
              </View>
            ) : undefined
          }
          ListEmptyComponent={error ? undefined : <Text style={[styles.text, styles.state]}>{HISTORY_EMPTY[tab]}</Text>}
          ListFooterComponent={tab === 'style' ? <BackToDefault view={view} /> : undefined}
        />
      )}
    </View>
  );
}

/** Asks, then removes the style and forgets what was learned; the versions above bring the style back. */
function BackToDefault({ view }: { view: StyleView }) {
  const busy = useStyle((s) => s.busy);
  const ask = () =>
    Alert.alert(
      'Go back to the default style?',
      "Your AI goes back to Nuzky's defaults. What was learned from your videos is forgotten; your rules and the style itself come back from History.",
      [
        { text: 'Cancel', style: 'cancel' },
        { text: 'Back to default', style: 'destructive', onPress: () => changeStyle({ type: 'reset' }, 'Your style is the default now') },
      ],
    );
  return (
    <View style={styles.state}>
      <Button
        kind="raised"
        danger
        label="Back to default"
        disabled={busy}
        reason={view.text === null && view.sources.length === 0 ? 'Your style is the default already.' : null}
        onPress={ask}
      />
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
