import { useEffect, useState } from 'react';
import { StyleSheet, Text } from 'react-native';

import { STABILIZE_STRENGTH, stabilizeOf } from '../../../../src/lib/stabilize';
import type { Stabilize, Stabilized, Stabilizing } from '../../../../src/lib/types';
import { fail, result, sessionEpoch, useEngine } from '../../engine';
import { color, font } from '../../theme';
import type { Project } from '../../types';
import { changeClips, type Change } from '../clipActions';
import { Dimmed, Slide, Switch } from '../controls';
import { Note, PanelTabs } from '../parts';
import { turnOff } from '../Preparing';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { FindingNote, StopFinding, assetsOf, useFinding } from './Background';

const steady =
  (stabilize: Stabilize): Change =>
  ({ clip }) =>
    clip.content.type === 'media' ? { type: 'updateClip', clipId: clip.id, stabilize } : null;

/** What came of stabilizing the clips `ids` once the camera's motion they show is measured (`ready`), asked again after
 * every edit. */
function useStabilized(ids: string[], ready: boolean): Stabilized[] {
  const revision = useEngine((s) => s.snapshot?.revision);
  const [found, setFound] = useState<Stabilized[]>([]);
  const wanted = ready ? ids.join('\n') : '';
  useEffect(() => {
    if (!wanted) return setFound([]);
    let live = true;
    const clipIds = wanted.split('\n');
    result<Stabilizing>('stabilizing', { clipIds, epoch: sessionEpoch() }).then(
      ({ clips }) => live && setFound(clipIds.flatMap((id) => clips[id] ?? [])),
      () => live && setFound([]),
    );
    return () => {
      live = false;
    };
  }, [wanted, revision]);
  return found;
}

/**
 * Takes the shake of the camera out of videos, or has the picture stand still as on a tripod. The camera's motion is
 * measured once per file in the background; until then the clips show as recorded.
 */
export function StabilizePanel({ project, items }: { project: Project; items: Item[] }) {
  const lock = useLock();
  const clips = items.map((i) => i.clip);
  const ids = clips.map((c) => c.id);
  const all = clips.map(stabilizeOf);
  const first = all.find((s) => s.type !== 'none');
  const kind = first && all.every((s) => s.type === first.type) ? first.type : 'mixed';
  const strengths = all.flatMap((s) => (s.type === 'smooth' ? [s.strength] : []));
  const paths = assetsOf(
    project,
    clips.filter((c) => stabilizeOf(c).type !== 'none'),
  ).map((a) => a.path);
  const finding = useFinding('stabilize', paths);
  const found = useStabilized(ids, !!first && !finding.detail && !finding.failed);
  const set = (change: Change) => void changeClips(ids, change).catch(fail);
  const smooth: Stabilize = { type: 'smooth', strength: strengths[0] ?? STABILIZE_STRENGTH };
  const zoom = Math.round((Math.max(1, ...found.map((f) => f.zoom)) - 1) * 100);
  return (
    <ToolPanel
      title="Stabilize"
      detail={finding.detail}
      right={<StopFinding finding={finding} onStop={() => void turnOff(project, paths, { stabilize: { type: 'none' } }).catch(fail)} />}>
      <Switch
        label="Take out the camera shake"
        on={all.map((s) => s.type !== 'none')}
        onChange={(on) =>
          set((item, project) => (on && stabilizeOf(item.clip).type !== 'none' ? null : steady(on ? smooth : { type: 'none' })(item, project)))
        }
      />
      {first && (
        <Dimmed why={lock}>
          <PanelTabs
            label="How the camera moves"
            value={kind}
            onChange={(to) => to !== kind && set(steady(to === 'tripod' ? { type: 'tripod' } : smooth))}
            tabs={[
              { id: 'smooth', label: 'Smooth' },
              { id: 'tripod', label: 'Tripod' },
            ]}
          />
        </Dimmed>
      )}
      {kind === 'smooth' && (
        <Slide ids={ids} label="Strength" values={strengths} min={0} max={100} change={(strength) => steady({ type: 'smooth', strength })} />
      )}
      {kind === 'tripod' && found.some((f) => !f.still) ? (
        <Note text="The camera moved too far to stand still, so it moves smoothly instead." />
      ) : (
        found.length > 0 && (
          <Text style={styles.zoomed}>{`Zoomed in ${zoom < 1 ? 'less than 1' : zoom} % to hide the moving edges.`}</Text>
        )
      )}
      <FindingNote finding={finding} off="turn it off" />
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  zoomed: { color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 17, fontVariant: ['tabular-nums'] },
});
