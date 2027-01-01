import { useEffect, useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { splitSoundBlocker } from '../../../../src/lib/project';
import { call, fail, latestJob, runJob, sessionEpoch, useEngine } from '../../engine';
import { sayDone } from '../../Messages';
import { allowVision, getVision, refreshVision, useModels } from '../../models';
import { useOnline } from '../../settings';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { Button, megabytes } from '../../ui';
import { undoOffer } from '../clipActions';
import { HeadButton } from '../controls';
import { Note } from '../parts';
import { useLock } from '../state';

const percent = (part: number | undefined) => `${Math.round((part ?? 0) * 100)}%`;
const split = latestJob('split-sound');

/** Splits the clip's sound into clips of the voice and the background, as one undo step; the message about it offers Undo. */
async function splitSound(clipId: string, cellular: boolean) {
  const epoch = sessionEpoch();
  if (!(await allowVision('separation', cellular)) || !epoch || epoch !== sessionEpoch()) return;
  const job = await runJob('splitSound', { clipIds: [clipId], epoch });
  refreshVision().catch(() => {});
  if (epoch !== sessionEpoch() || job.cancelled) return;
  if (job.error) throw new Error(job.error);
  const done = { sessionEpoch: epoch, revision: job.result.revision };
  sayDone('Voice and background are on their own tracks', done, undoOffer(done));
}

/** Whether the file of a clip that plays the voice or the background alone still waits to be split on this phone, as in
 * a project from the computer. */
function useUnsplit(assetId: string | null) {
  const ended = useEngine((s) => Object.values(s.jobs).filter((j) => j.done && !j.error).length);
  const [unsplit, setUnsplit] = useState(false);
  useEffect(() => {
    if (!assetId) return setUnsplit(false);
    let live = true;
    call<string[]>('stemsMissing', { epoch: sessionEpoch() }).then(
      (missing) => live && setUnsplit(missing.includes(assetId)),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [assetId, ended]);
  return unsplit;
}

/** Split voice and background under a clip's volume: the button, then how far the split is, with Stop; or for a part
 * of a sound that is not split on this phone yet, what that takes. */
export function SplitSound({ project, clip }: { project: Project; clip: Clip }) {
  const lock = useLock();
  const { cellular } = useOnline();
  const vision = useModels((s) => s.vision);
  const job = useEngine(split);
  const getting = useEngine(latestJob('vision-models'));
  const part = clip.content.type === 'media' && (clip.content.stem ?? 'full') !== 'full' ? clip.content.assetId : null;
  const unsplit = useUnsplit(part);
  useEffect(() => {
    refreshVision().catch(() => {});
  }, []);
  const missing = vision?.separation.missing ?? 0;
  const lacks = vision?.splitNeedsGb
    ? `Splitting voice and background needs a phone with at least ${vision.splitNeedsGb} GB of memory.`
    : null;

  if (part) {
    if (!unsplit) return null;
    const until = 'Until this sound is split on this phone, the voice plays all of it.';
    if (lacks) return <Note text={`${until} ${lacks}`} />;
    if (missing > 0 && getting && !getting.done)
      return <Text style={styles.tip}>{`${getting.phase ?? 'Downloading'} · ${percent(getting.progress)}`}</Text>;
    if (missing === 0) return <Text style={styles.tip}>{until}</Text>;
    return (
      <Note
        text={`${until} That needs the voice separation model (${megabytes(missing)}).`}
        action="Download"
        onAction={() => {
          getVision('separation', cellular).catch(fail);
        }}
      />
    );
  }
  if (job && !job.done)
    return (
      <View style={styles.running}>
        <Text accessibilityLiveRegion="polite" style={styles.doing}>
          {`${job.phase || 'Splitting voice and background'} · ${percent(job.progress)}`}
        </Text>
        <HeadButton label="Stop" always onPress={() => call('cancel', { id: job.id }).catch(fail)} />
      </View>
    );
  const why = splitSoundBlocker(project, clip) ?? lacks;
  return (
    <>
      <Button
        label="Split voice and background"
        kind="raised"
        height={44}
        reason={lock ?? why}
        onPress={() => splitSound(clip.id, cellular).catch(fail)}
      />
      {missing > 0 && !why && <Text style={styles.tip}>{`Downloads the voice separation model first (${megabytes(missing)}).`}</Text>}
    </>
  );
}

const styles = StyleSheet.create({
  running: { minHeight: 44, flexDirection: 'row', alignItems: 'center', gap: 10 },
  doing: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  tip: { color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 17 },
});
