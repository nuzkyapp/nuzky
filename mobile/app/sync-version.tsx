import { useLocalSearchParams, useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react';
import { ActivityIndicator, FlatList, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { CAPTION_CHANGE, SYNCED_NAME, backAgain, lineDiff, whenChanged, type DiffLine, type SyncedKind } from '../../src/lib/revisions';
import type { CaptionChange, RevisionView } from '../../src/lib/types';
import { restoreVersion } from '../src/account';
import { message, result } from '../src/engine';
import { color, font } from '../src/theme';
import { Button, GlassButton, NavBar } from '../src/ui';

const TONE: Record<CaptionChange, string> = { back: color.ok, goes: color.danger, changes: color.fg, same: color.muted };

/** One version of Your style or My caption styles the account keeps, what restoring it would change, and Restore. */
export default function SyncVersion() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const params = useLocalSearchParams<{ kind: SyncedKind; revision: string; at: string; now: string }>();
  const { kind } = params;
  const revision = Number(params.revision);
  const at = Number(params.at);
  const [view, setView] = useState<RevisionView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [restoring, setRestoring] = useState(false);

  const load = useCallback(() => {
    let live = true;
    setView(null);
    setError(null);
    result<RevisionView>('syncRevision', { kind, revision }).then(
      (view) => live && setView(view),
      (e) => live && setError(message(e)),
    );
    return () => {
      live = false;
    };
  }, [kind, revision]);
  useEffect(load, [load]);

  const restore = async () => {
    if (!view || restoring) return;
    setRestoring(true);
    setFailed(null);
    try {
      await restoreVersion(kind, revision, view.seen, `${backAgain(kind, at)} Your other devices get it too.`);
      router.back();
    } catch (e) {
      setFailed(message(e));
      setRestoring(false);
      if (String(e).includes('RESTORE_CHANGED')) load();
    }
  };

  const same = !!params.now || !!view?.same;
  const reason = same ? 'This is how it is now.' : !view && !error ? 'This version is still loading.' : null;
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        left={<GlassButton Icon={ChevronLeft} label="Back to History" onPress={() => router.back()} />}
        title={SYNCED_NAME[kind]}
        subtitle={whenChanged(at)}
      />
      {error ? (
        <View style={styles.state}>
          <Text accessibilityRole="alert" style={styles.text}>
            {error}
          </Text>
          <Button kind="raised" label="Try again" onPress={load} />
        </View>
      ) : !view ? (
        <ActivityIndicator accessibilityLabel="Loading this version" color={color.muted} style={styles.state} />
      ) : kind === 'style' ? (
        <StyleChanges then={view.text} now={view.nowText} />
      ) : (
        <CaptionChanges changes={view.captionStyles} />
      )}
      {!error && (
        <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, 16) }]}>
          {failed && (
            <Text accessibilityRole="alert" style={styles.failed}>
              {failed}
            </Text>
          )}
          <Button label={restoring ? 'Restoring…' : 'Restore this version'} reason={reason} disabled={restoring} onPress={restore} />
        </View>
      )}
    </View>
  );
}

const Head = ({ children }: { children: ReactNode }) => <Text style={[styles.text, styles.head]}>{children}</Text>;

function StyleChanges({ then, now }: { then: string | null; now: string | null }) {
  const lines = useMemo(() => lineDiff(then ?? '', now ?? ''), [then, now]);
  const shown: DiffLine[] = lines ?? (then ?? '').split('\n').map((text) => ({ kind: 'same', text }));
  if (then === null && now === null) return <Head>No style, then or now. The AI edits as it does by itself.</Head>;
  return (
    <FlatList
      data={shown}
      keyExtractor={(_, i) => String(i)}
      style={styles.well}
      contentContainerStyle={styles.lines}
      ListHeaderComponent={
        <Head>
          {then === null
            ? 'There was no style then. Restoring removes yours, and the AI edits as it does by itself.'
            : lines === null
              ? 'It is too long to compare line by line. This is the version as it was.'
              : 'Green lines come back, red ones go away.'}
        </Head>
      }
      renderItem={({ item }) => (
        <Text
          accessibilityLabel={`${item.kind === 'back' ? 'Comes back: ' : item.kind === 'goes' ? 'Goes away: ' : ''}${item.text}`}
          style={[styles.line, item.kind === 'back' && styles.back, item.kind === 'goes' && styles.goes]}>
          {item.text || ' '}
        </Text>
      )}
    />
  );
}

/** The caption styles that change, then how many stay as they are. */
function CaptionChanges({ changes }: { changes: [string, CaptionChange][] }) {
  const changed = changes.filter(([, change]) => change !== 'same');
  const kept = changes.length - changed.length;
  if (changes.length === 0) return <Head>No caption styles of your own, then or now.</Head>;
  return (
    <FlatList
      data={changed}
      keyExtractor={([name]) => name}
      style={styles.well}
      renderItem={({ item: [name, change] }) => (
        <View accessible style={styles.caption}>
          <Text numberOfLines={1} style={styles.name}>
            {name}
          </Text>
          <Text style={[styles.change, { color: TONE[change] }]}>{CAPTION_CHANGE[change]}</Text>
        </View>
      )}
      ListFooterComponent={
        kept > 0 ? <Head>{`${kept} ${changed.length > 0 ? 'more' : kept === 1 ? 'style' : 'styles'}, no change`}</Head> : undefined
      }
    />
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  state: { flex: 1, padding: 20, gap: 16 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  head: { paddingHorizontal: 20, paddingVertical: 8 },
  well: { flex: 1 },
  lines: { paddingBottom: 16 },
  line: { color: color.fg, fontFamily: font.mono, fontSize: 13, lineHeight: 19, paddingHorizontal: 20 },
  back: { backgroundColor: '#30d15826' },
  goes: { backgroundColor: '#ff453a26', textDecorationLine: 'line-through' },
  caption: { minHeight: 52, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 20 },
  name: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  change: { fontFamily: font.regular, fontSize: 13 },
  footer: { paddingTop: 12, paddingHorizontal: 20, gap: 10, borderTopWidth: 1, borderColor: color.hairline },
  failed: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
