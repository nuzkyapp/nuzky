import { useEffect, useState } from 'react';
import { ActivityIndicator, ScrollView, StyleSheet, Text } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { formatDuration } from '../../../../src/lib/time';
import type { BrollSuggestions, SuggestedBroll } from '../../../../src/lib/types';
import { clipsOf } from '../../../../src/lib/usage';
import { acceptSnapshot, result, call, message, seek, sessionEpoch, useEngine } from '../../engine';
import { sayDone } from '../../Messages';
import { color, font } from '../../theme';
import type { Project, Snapshot } from '../../types';
import { Button } from '../../ui';
import { Note, TickRow } from '../parts';
import { useLock } from '../state';

/** The project's silent videos, such as screen recordings, to show over what is said. */
const recordings = (project: Project) => project.assets.filter((a) => a.kind === 'video' && !a.hasAudio && a.durationUs > 0);

export const hasRecordings = (project: Project) => recordings(project).length > 0;

/** Why there is nothing to add. */
function noneText(project: Project) {
  const all = recordings(project);
  if (all.some((a) => clipsOf(project, a.id) === 0)) return 'No recording here is named after an app or tool you mention.';
  return all.length === 1 ? 'Your recording is in the video.' : 'All your recordings are in the video.';
}

const id = (item: SuggestedBroll) => `${item.from} ${item.assetId}`;

const lengthOf = (item: SuggestedBroll) => {
  const said = item.endUs - item.startUs;
  const short = item.durationUs < said ? ` of ${formatDuration(said)} said` : '';
  return `${item.assetName} · ${formatDuration(item.durationUs)}${short}`;
};

/** Recordings to show where the speaker names what is in them, found again whenever the words or the timeline change. */
export function BrollTab({ project }: { project: Project }) {
  const insets = useSafeAreaInsets();
  const lock = useLock();
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const revision = useEngine((s) => s.snapshot?.revision);
  const heard = useEngine((s) => s.heard);
  const [found, setFound] = useState<BrollSuggestions | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [skipped, setSkipped] = useState<string[]>([]);
  const [adding, setAdding] = useState(false);

  useEffect(() => {
    let live = true;
    result<BrollSuggestions>('suggestBroll').then(
      (next) => {
        if (!live) return;
        setFound(next);
        setError(null);
      },
      (e) => live && setError(message(e)),
    );
    return () => {
      live = false;
    };
  }, [epoch, revision, heard]);

  if (error) return <Note text={error} />;
  if (!found) return <ActivityIndicator color={color.muted} style={styles.loading} />;
  if (found.items.length === 0) return <Text style={styles.none}>{noneText(project)}</Text>;

  const chosen = found.items.filter((item) => !skipped.includes(id(item)));
  const add = async () => {
    setAdding(true);
    try {
      const choices = chosen.map(({ from, to, assetId }) => ({ from, to, assetId }));
      const { snapshot } = await call<{ snapshot: Snapshot }>('addBroll', { key: found.key, choices, epoch });
      if (snapshot.sessionEpoch !== sessionEpoch()) return;
      acceptSnapshot(snapshot);
      sayDone(`Added ${chosen.length === 1 ? chosen[0].assetName : `${chosen.length} recordings`} over the video`, snapshot);
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setAdding(false);
    }
  };
  return (
    <>
      <ScrollView showsVerticalScrollIndicator={false} contentContainerStyle={styles.list}>
        {found.items.map((item) => {
          const on = !skipped.includes(id(item));
          return (
            <TickRow
              key={id(item)}
              text={item.text}
              detail={lengthOf(item)}
              on={on}
              onToggle={() => setSkipped((s) => (on ? [...s, id(item)] : s.filter((other) => other !== id(item))))}
              onPress={() => seek(item.startUs)}
            />
          );
        })}
      </ScrollView>
      <Button
        label={chosen.length === 0 ? 'Pick a sentence' : `Add ${chosen.length} ${chosen.length === 1 ? 'recording' : 'recordings'}`}
        disabled={chosen.length === 0 || adding}
        reason={lock}
        onPress={add}
        style={{ marginBottom: Math.max(insets.bottom, 16) }}
      />
    </>
  );
}

const styles = StyleSheet.create({
  loading: { marginTop: 24 },
  none: { color: color.muted, fontFamily: font.regular, fontSize: 14 },
  list: { gap: 4 },
});
