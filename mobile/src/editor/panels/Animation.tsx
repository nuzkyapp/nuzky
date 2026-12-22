import { useState } from 'react';

import { maxAnimationUs } from '../../../../src/lib/project';
import type { AnimationKind } from '../../../../src/lib/types';
import { edit } from '../../engine';
import type { Clip, Project } from '../../types';
import { Slide, fail, useInView } from '../controls';
import { PanelTabs } from '../parts';
import type { Item } from '../state';
import { passEntry } from '../steps';
import { ANIMATION_US } from '../styles';
import { ToolPanel } from '../ToolPanel';
import { AnimationTiles } from './AnimationTiles';

const SLOTS = [
  { id: 'in', label: 'In' },
  { id: 'out', label: 'Out' },
] as const;

export function AnimationPanel({ project, item }: { project: Project; item: Item }) {
  useInView(item.clip);
  return (
    <ToolPanel title="Animation">
      <Animations project={project} clip={item.clip} />
    </ToolPanel>
  );
}

/** How a clip comes in and goes out, each kind playing on the clip itself, and how long it takes. */
export function Animations({ project, clip }: { project: Project; clip: Clip }) {
  const [slot, setSlot] = useState<'in' | 'out'>('in');
  const field = slot === 'in' ? 'animIn' : 'animOut';
  const set = clip[field];
  const longest = maxAnimationUs(clip.durationUs);
  const durationUs = Math.min(set?.durationUs ?? ANIMATION_US, longest);
  const pick = (kind: AnimationKind | null) =>
    edit([{ type: 'setAnimation', clipId: clip.id, slot, animation: kind && { kind, durationUs } }])
      .then((done) => slot === 'in' && passEntry(done, [clip.id]))
      .catch(fail);
  return (
    <>
      <PanelTabs label="Animation" value={slot} onChange={setSlot} tabs={[...SLOTS]} />
      <AnimationTiles project={project} clip={clip} slot={slot} durationUs={durationUs} onPick={pick} />
      {set && (
        <Slide
          key={slot}
          ids={[clip.id]}
          label="Length"
          values={[durationUs]}
          scale={1e-6}
          min={0.1}
          max={Math.max(0.2, longest / 1e6)}
          step={0.1}
          format={(v) => `${v.toFixed(1)} s`}
          change={(us) =>
            ({ clip }) => {
              const now = clip[field];
              return now
                ? { type: 'setAnimation', clipId: clip.id, slot, animation: { ...now, durationUs: Math.min(longest, Math.round(us)) } }
                : null;
            }}
        />
      )}
    </>
  );
}
