import { useLocalSearchParams, useRouter } from 'expo-router';
import { ChevronLeft } from 'lucide-react-native';
import { useCallback, useEffect, useState, type ReactNode } from 'react';
import { ActivityIndicator, FlatList, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { CAPTION_CHANGE, SYNCED_NAME, backAgain, whenChanged, type SyncedKind } from '../../src/lib/revisions';
import type { CaptionChange, RevisionView } from '../../src/lib/types';
import { restoreVersion, useAccount } from '../src/account';
import { StyleDiff } from '../src/components/StyleDiff';
import { call, message, result } from '../src/engine';
import { hourCycle } from '../src/phone';
import { changeStyle, useStyle } from '../src/style';
import { color, font } from '../src/theme';
import { Button, GlassButton, NavBar } from '../src/ui';

const TONE: Record<CaptionChange, string> = { back: color.ok, goes: color.danger, changes: color.fg, same: color.muted };

/** One version of Your style or My caption styles, what restoring it would change, and Restore. A version of the style
 * this phone keeps itself is read and restored here, without the network. */
export default function SyncVersion() {
  const { kind, revision, at, now, version } = useLocalSearchParams<{
    kind: SyncedKind;
    revision: string;
    at: string;
    now: string;
    version: string;
  }>();
  const shown = { kind, at: Number(at), now: !!now };
  return version ? <Kept {...shown} index={Number(version)} /> : <Synced {...shown} revision={Number(revision)} />;
}

type Shown = { kind: SyncedKind; at: number; now: boolean };

function Synced({ kind, at, now, revision }: Shown & { revision: number }) {
  const router = useRouter();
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
      await restoreVersion(kind, revision, view.seen, `${backAgain(kind, at, hourCycle())} ${EVERYWHERE}`);
      router.back();
    } catch (e) {
      setFailed(message(e));
      setRestoring(false);
      if (String(e).includes('RESTORE_CHANGED')) load();
    }
  };

  return (
    <Screen
      kind={kind}
      at={at}
      error={error}
      onAgain={load}
      failed={failed}
      restoring={restoring}
      reason={now || view?.same ? NOW : !view && !error ? LOADING : null}
      onRestore={restore}>
      {view && (kind === 'style' ? <StyleChanges then={view.text} now={view.nowText} /> : <CaptionChanges changes={view.captionStyles} />)}
    </Screen>
  );
}

/** Version `index` of the style as this phone keeps it, compared with the style as it is while this shows. */
function Kept({ kind, at, index }: Shown & { index: number }) {
  const router = useRouter();
  const view = useStyle((s) => s.view);
  const busy = useStyle((s) => s.busy);
  const signedIn = useAccount((s) => s.status?.state === 'signedIn');
  const [then, setThen] = useState<{ text: string | null } | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    let live = true;
    setError(null);
    call<{ text: string | null }>('styleVersion', { index }).then(
      (then) => live && setThen(then),
      (e) => live && setError(message(e)),
    );
    return () => {
      live = false;
    };
  }, [index]);
  useEffect(load, [load]);

  const restore = async () => {
    const said = backAgain(kind, at, hourCycle());
    if (await changeStyle({ type: 'restore', index }, signedIn ? `${said} ${EVERYWHERE}` : said)) router.back();
  };

  const loading = !then || !view;
  return (
    <Screen
      kind={kind}
      at={at}
      error={error}
      onAgain={load}
      restoring={busy}
      reason={view?.version === index ? NOW : loading && !error ? LOADING : null}
      onRestore={restore}>
      {!loading &&
        (then.text === view.text && view.version !== index ? (
          <Head>The rules read the same now. Restoring brings back what learning may change in them.</Head>
        ) : (
          <StyleChanges then={then.text} now={view.text} />
        ))}
    </Screen>
  );
}

const EVERYWHERE = 'Your other devices get it too.';
const NOW = 'This is how it is now.';
const LOADING = 'This version is still loading.';

/** A version with its time, what restoring it changes (`children`, once it is read) and Restore. */
function Screen({
  kind,
  at,
  error,
  onAgain,
  failed,
  restoring,
  reason,
  onRestore,
  children,
}: {
  kind: SyncedKind;
  at: number;
  error: string | null;
  onAgain: () => void;
  failed?: string | null;
  restoring: boolean;
  reason: string | null;
  onRestore: () => void;
  children: ReactNode;
}) {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        left={<GlassButton Icon={ChevronLeft} label="Back to History" onPress={() => router.back()} />}
        title={SYNCED_NAME[kind]}
        subtitle={whenChanged(at, hourCycle())}
      />
      {error ? (
        <View style={styles.state}>
          <Text accessibilityRole="alert" style={styles.text}>
            {error}
          </Text>
          <Button kind="raised" label="Try again" onPress={onAgain} />
        </View>
      ) : (
        <View style={styles.well}>
          {children || <ActivityIndicator accessibilityLabel="Loading this version" color={color.muted} style={styles.state} />}
        </View>
      )}
      {!error && (
        <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, 16) }]}>
          {failed && (
            <Text accessibilityRole="alert" style={styles.failed}>
              {failed}
            </Text>
          )}
          <Button label={restoring ? 'Restoring…' : 'Restore this version'} reason={reason} disabled={restoring} onPress={onRestore} />
        </View>
      )}
    </View>
  );
}

const Head = ({ children }: { children: ReactNode }) => <Text style={[styles.text, styles.head]}>{children}</Text>;

function StyleChanges({ then, now }: { then: string | null; now: string | null }) {
  if (then === null && now === null) return <Head>No style, then or now. The AI edits as it does by itself.</Head>;
  const head =
    then === null
      ? 'There was no style then. Restoring removes yours, and the AI edits as it does by itself.'
      : 'Green lines come back, red ones go away.';
  const long = then === null ? head : 'It is too long to compare line by line. This is the version as it was.';
  return <StyleDiff then={then} now={now} head={head} long={long} />;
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
  caption: { minHeight: 52, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 20 },
  name: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  change: { fontFamily: font.regular, fontSize: 13 },
  footer: { paddingTop: 12, paddingHorizontal: 20, gap: 10, borderTopWidth: 1, borderColor: color.hairline },
  failed: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
