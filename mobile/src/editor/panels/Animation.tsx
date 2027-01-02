import { LOOP_ROUND_US } from '../../../../src/lib/presets';
import { maxAnimationUs } from '../../../../src/lib/project';
import type { AnimationKind, LoopAnimation } from '../../../../src/lib/types';
import { edit, fail } from '../../engine';
import type { Clip, Project } from '../../types';
import { Slide, useInView } from '../controls';
import { PanelTabs } from '../parts';
import type { Item } from '../state';
import { passEntry } from '../steps';
import { ANIMATION_US } from '../styles';
import { ToolPanel } from '../ToolPanel';
import { AnimationTiles, LoopTiles } from './AnimationTiles';
import { usePanelState } from '../state';

const SLOTS = [
  { id: 'in', label: 'In' },
  { id: 'out', label: 'Out' },
  { id: 'loop', label: 'Loop' },
] as const;

export function AnimationPanel({ project, item }: { project: Project; item: Item }) {
  useInView(item.clip);
  return (
    <ToolPanel title="Animation">
      <Animations project={project} clip={item.clip} />
    </ToolPanel>
  );
}

/** How a clip comes in, goes out and moves in between, each kind playing on the clip itself, and how long it takes. */
export function Animations({ project, clip }: { project: Project; clip: Clip }) {
  const [slot, setSlot] = usePanelState<'in' | 'out' | 'loop'>('animation.slot', 'in');
  return (
    <>
      <PanelTabs label="Animation" value={slot} onChange={setSlot} tabs={[...SLOTS]} />
      {slot === 'loop' ? <Loop project={project} clip={clip} /> : <End key={slot} project={project} clip={clip} slot={slot} />}
    </>
  );
}

function End({ project, clip, slot }: { project: Project; clip: Clip; slot: 'in' | 'out' }) {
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
      <AnimationTiles project={project} clip={clip} slot={slot} durationUs={durationUs} onPick={pick} />
      {set && (
        <Slide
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

/** The movement that repeats while the clip shows, and how long one round of it takes. */
function Loop({ project, clip }: { project: Project; clip: Clip }) {
  const pick = (loop: LoopAnimation | null) => edit([{ type: 'setLoop', clipId: clip.id, loop }]).catch(fail);
  return (
    <>
      <LoopTiles project={project} clip={clip} onPick={pick} />
      {clip.animLoop && (
        <Slide
          ids={[clip.id]}
          label="Each round"
          values={[clip.animLoop.durationUs]}
          scale={1e-6}
          min={LOOP_ROUND_US[0] / 1e6}
          max={LOOP_ROUND_US[1] / 1e6}
          step={0.1}
          format={(v) => `${v.toFixed(1)} s`}
          change={(us) =>
            ({ clip }) =>
              clip.animLoop ? { type: 'setLoop', clipId: clip.id, loop: { ...clip.animLoop, durationUs: Math.round(us) } } : null
            }
        />
      )}
    </>
  );
}
