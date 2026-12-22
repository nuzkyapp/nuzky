import { useRouter } from 'expo-router';
import { Check, Sparkles } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { when } from '../../src/lib/time';
import type { ProjectVersion } from '../../src/lib/types';
import { useLock } from '../src/editor/state';
import { hourCycle } from '../src/phone';
import { acceptSnapshot, call, isOpen, message, useEngine } from '../src/engine';
import { say, sayDone, sayWhy } from '../src/Messages';
import { color, font } from '../src/theme';
import type { Snapshot } from '../src/types';
import { SheetHeader } from '../src/ui';

/** How many of the kept versions are listed, the newest first. */
const SHOWN = 50;

/** The kept versions of the open project, which outlive the app; pressing one restores it as one undo step. */
export default function Versions() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const lock = useLock();
  const [versions, setVersions] = useState<ProjectVersion[] | null>(null);
  const [busy, setBusy] = useState(false);
  const clock = hourCycle();

  useEffect(() => {
    let live = true;
    call<ProjectVersion[]>('versions', { limit: SHOWN, epoch }).then(
      (all) => live && setVersions(all),
      (e) => {
        if (!live) return;
        setVersions([]);
        useEngine.setState({ error: message(e) });
      },
    );
    return () => {
      live = false;
    };
  }, [epoch]);

  const restore = async (version: ProjectVersion) => {
    if (busy || version.current) return;
    if (lock) return sayWhy(lock);
    setBusy(true);
    try {
      const before = useEngine.getState().snapshot?.revision;
      const snapshot = await call<Snapshot>('restoreVersion', { index: version.index, epoch });
      if (!isOpen(snapshot)) return;
      acceptSnapshot(snapshot);
      if (snapshot.revision === before) say(`The project already looks like "${version.label}".`);
      else sayDone(`Restored "${version.label}". Undo takes it back.`, snapshot);
      router.back();
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <View collapsable={false} style={styles.sheet}>
      <SheetHeader title="Versions" grabber={false} onClose={() => router.back()} />
      {!versions && <ActivityIndicator color={color.muted} style={styles.waiting} />}
      <ScrollView contentContainerStyle={{ paddingBottom: insets.bottom + 16 }}>
        {versions?.map((version, i) => (
          <Pressable
            key={version.index}
            accessibilityRole="button"
            accessibilityLabel={`${version.label}${version.runId ? ', by the AI' : ''}, ${when(version.atMs, clock)}`}
            accessibilityHint={version.current ? undefined : (lock ?? 'Restores this version')}
            accessibilityState={{ selected: version.current, disabled: !!lock || busy }}
            onPress={() => restore(version)}
            style={[styles.row, i > 0 && styles.divided, (lock || busy) && !version.current && styles.off]}>
            <View style={styles.mark}>{version.runId && <Sparkles size={16} color={color.accent} />}</View>
            <Text numberOfLines={2} style={styles.label}>
              {version.label}
            </Text>
            <Text style={styles.time}>{when(version.atMs, clock)}</Text>
            <View style={styles.mark}>{version.current && <Check size={16} color={color.fg} />}</View>
          </Pressable>
        ))}
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  sheet: { flex: 1, backgroundColor: color.panel },
  waiting: { marginTop: 32 },
  row: { minHeight: 52, paddingVertical: 8, paddingHorizontal: 16, gap: 10, flexDirection: 'row', alignItems: 'center' },
  divided: { borderTopWidth: 1, borderTopColor: color.hairline },
  mark: { width: 18, alignItems: 'center' },
  label: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  time: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  off: { opacity: 0.4 },
});
