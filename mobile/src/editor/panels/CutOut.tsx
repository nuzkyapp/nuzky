import { Undo2 } from 'lucide-react-native';
import { useEffect, useEffectEvent, useState, type ReactNode } from 'react';
import { ActivityIndicator, StyleSheet, Text, View } from 'react-native';

import { cutoutOf, reversed } from '../../../../src/lib/cutout';
import { mainClips } from '../../../../src/lib/project';
import { isKeyed } from '../../../../src/lib/screenKey';
import { formatTime } from '../../../../src/lib/time';
import type { Following } from '../../../../src/lib/types';
import { call, fail, latestJob, result, sessionEpoch, useEngine } from '../../engine';
import { getVision, refreshVision, useModels } from '../../models';
import { useOnline } from '../../settings';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { megabytes } from '../../ui';
import { changeClips } from '../clipActions';
import { Dimmed, HeadButton } from '../controls';
import {
  BACKGROUND,
  fileOf,
  finishMarking,
  followAgain,
  setTaking,
  startMarking,
  stopMarking,
  undoStroke,
  useMarkingSays,
  useObject,
} from '../ObjectBrush';
import { Note, PanelTabs, SliderRow } from '../parts';
import { useEditor, useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';

const SMALLEST = 10;
const LARGEST = 80;

/** What marks an object in the preview: what to do next, Add and Erase, and the size of the brush. */
export function MarkObject({ clip }: { clip: Clip }) {
  const marking = useObject((s) => s.marking);
  const size = useObject((s) => s.size);
  const says = useMarkingSays(clip);
  return (
    <ToolPanel
      title="Cut out object"
      done={false}
      right={
        <>
          <HeadButton
            label="Undo"
            name="Take the last stroke back"
            Icon={Undo2}
            always
            why={marking?.before.length ? null : 'There is no stroke to take back in this frame.'}
            onPress={undoStroke}
          />
          <HeadButton label="Cancel" always onPress={stopMarking} />
          <HeadButton label="Done" onPress={finishMarking} />
        </>
      }>
      <View style={styles.says}>
        <Text accessibilityLiveRegion="polite" style={styles.text}>
          {says}
        </Text>
        {marking?.busy && <ActivityIndicator size="small" color={color.accent} />}
      </View>
      <PanelTabs
        label="Brush"
        value={marking?.taking ? 'erase' : 'add'}
        onChange={(tab) => setTaking(tab === 'erase')}
        tabs={[
          { id: 'add', label: 'Add' },
          { id: 'erase', label: 'Erase' },
        ]}
      />
      <SliderRow label="Size" value={size} min={SMALLEST} max={LARGEST} onDone={(size) => useObject.setState({ size })} />
    </ToolPanel>
  );
}

/** How far following the object of the clip is and where it needs a look, asked again when the project changes and as it
 * goes on. */
function useFollowing(clipId: string, wanted: boolean): Following | null {
  const revision = useEngine((s) => s.snapshot?.revision);
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  // Every tenth of the way, so parts it is not sure of show while it goes on.
  const steps = useEngine((s) =>
    Object.values(s.jobs).reduce((sum, j) => sum + (j.kind !== 'object' ? 0 : j.done ? 100 : Math.floor((j.progress ?? 0) * 10)), 0),
  );
  const [following, setFollowing] = useState<{ clipId: string; found: Following } | null>(null);
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    const ask = setTimeout(() => {
      result<Following>('followingObject', { clipId, epoch }).then(
        (found) => live && setFollowing({ clipId, found }),
        () => {},
      );
    }, 200);
    return () => {
      live = false;
      clearTimeout(ask);
    };
  }, [clipId, wanted, revision, epoch, steps]);
  return wanted && following?.clipId === clipId ? following.found : null;
}

/** A line of the panel with what it offers at its end. */
const Line = ({ text, children }: { text: string; children: ReactNode }) => (
  <View style={styles.line}>
    <Text style={styles.text}>{text}</Text>
    {children}
  </View>
);

const percent = (part: number | undefined) => `${Math.round((part ?? 0) * 100)}%`;

/** Cuts an object out of one video or picture, or takes it out of it: marking it, getting its model first, whether it stays
 * or goes, and how far following it through the clip is. */
export function CutOutRows({ project, item: { clip } }: { project: Project; item: Item }) {
  const lock = useLock();
  const { cellular } = useOnline();
  const model = useModels((s) => s.vision?.object);
  const getting = useEngine(latestJob('vision-models'));
  const downloading = !!getting && !getting.done;
  const cutout = cutoutOf(clip);
  const path = fileOf(project, clip);
  const job = useEngine((s) => Object.values(s.jobs).findLast((j) => j.kind === 'object' && j.subject === path));
  const following = useFollowing(clip.id, !!cutout);
  const look = useEffectEvent(() => void refreshVision().catch(() => {}));
  useEffect(() => look(), [downloading]);

  const lacks = !!model && model.missing > 0;
  const small = model?.needsGb ? `Cutting out an object needs a phone with ${model.needsGb} GB of memory.` : null;
  const mark = () => startMarking(clip);
  const download = async () => {
    const epoch = sessionEpoch();
    if (!(await getVision('object', cellular)) || cutout) return;
    const { panel, selection } = useEditor.getState();
    if (epoch === sessionEpoch() && panel === BACKGROUND && selection?.clipId === clip.id) mark();
  };
  const set = (remove: boolean) =>
    changeClips([clip.id], ({ clip }) => {
      const now = cutoutOf(clip);
      return now && { type: 'updateClip', clipId: clip.id, cutout: reversed(now, remove) };
    }).catch(fail);
  const clear = () => changeClips([clip.id], ({ clip }) => ({ type: 'updateClip', clipId: clip.id, cutout: { type: 'none' } })).catch(fail);

  const size = model && megabytes(model.missing);
  const needs = downloading ? (
    <Line text={`${getting.phase ?? 'Downloading'} · ${percent(getting.progress)}`}>
      <HeadButton label="Stop" always onPress={() => call('cancel', { id: getting.id }).catch(fail)} />
    </Line>
  ) : (
    lacks && <Note text={`Cutting out an object needs its model (${size}).`} action="Download" onAction={() => download().catch(fail)} />
  );
  if (!cutout)
    return small ? (
      <Text style={styles.text}>{small}</Text>
    ) : downloading ? (
      needs
    ) : (
      <Line text="Cut out any object">
        {lacks ? (
          <HeadButton label={`Download ${size}`} name={`Download the object model, ${size}`} onPress={() => download().catch(fail)} />
        ) : (
          <HeadButton label="Mark it" name="Mark the object to cut out" onPress={mark} />
        )}
      </Line>
    );

  const running = !!job && !job.done;
  const waits = !running && !!path && !!following?.waiting.includes(path);
  const stopped = waits && !!following?.stopped.includes(path);
  const failed = stopped && !!job?.error && !job.cancelled;
  const found = following?.clips[clip.id];
  // What it is not sure of first: an object behind something is not seen there for good reason.
  const parts = [
    ...(found?.unsure ?? []).map(([from]) => ({ from, seen: true })),
    ...(found?.gone ?? []).map(([from]) => ({ from, seen: false })),
  ];
  const [part] = parts;
  const others = parts.length > 1 ? ` and in ${parts.length - 1} more ${parts.length === 2 ? 'place' : 'places'}` : '';
  const { content } = clip;
  const bare =
    content.type === 'media' &&
    (content.background?.type ?? 'none') === 'none' &&
    !isKeyed(clip) &&
    mainClips(project).some((c) => c.id === clip.id);
  return (
    <>
      <Dimmed why={lock}>
        <PanelTabs
          label="Object"
          value={cutout.remove ? 'out' : 'keep'}
          onChange={(tab) => set(tab === 'out')}
          tabs={[
            { id: 'keep', label: 'Keep it' },
            { id: 'out', label: 'Take it out' },
          ]}
        />
      </Dimmed>
      <Line text="Cut out object">
        <HeadButton
          label="Correct"
          name="Correct the object in this frame"
          why={small ?? (lacks ? `Correcting it needs the object model (${size}).` : null)}
          onPress={mark}
        />
        <HeadButton label="Clear" name="Clear the cut out object" onPress={clear} />
      </Line>
      {needs}
      {running && (
        <Line text={`Following the object · ${percent(job.progress)}`}>
          <HeadButton label="Stop" name="Stop following the object" always onPress={() => call('cancel', { id: job.id }).catch(fail)} />
        </Line>
      )}
      {stopped && !lacks && (
        <Line text={failed ? 'The object could not be followed.' : 'Stopped. The rest shows as recorded.'}>
          <HeadButton label={failed ? 'Try again' : 'Continue'} always onPress={() => followAgain(clip)} />
        </Line>
      )}
      {waits && !stopped && !lacks && !downloading && <Text style={styles.text}>Waiting to follow the object</Text>}
      {part && !lacks && (
        <Note
          text={`${part.seen ? 'Not sure of it' : 'Not seen'} at ${formatTime(part.from)}${others}.`}
          action={lock || small ? undefined : 'Check'}
          onAction={() => startMarking(clip, part.from)}
        />
      )}
      {bare && (
        <Note text={`Nothing ${cutout.remove ? 'shows in the hole' : 'is behind the object'}. Choose Blur, Color or Image above.`} />
      )}
    </>
  );
}

const styles = StyleSheet.create({
  says: { flexDirection: 'row', alignItems: 'center', gap: 10, minHeight: 22 },
  text: { flex: 1, marginLeft: 2, color: color.muted, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
  line: { minHeight: 32, flexDirection: 'row', alignItems: 'center', gap: 8 },
});
