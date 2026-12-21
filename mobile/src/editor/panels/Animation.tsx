import { maxAnimationUs } from '../../../../src/lib/project';
import { ANIMATIONS } from '../../../../src/lib/presets';
import type { AnimationKind } from '../../../../src/lib/types';
import { edit } from '../../engine';
import type { Project } from '../../types';
import { Slide, fail } from '../controls';
import { ChipRow } from '../parts';
import { useLock, type Item } from '../state';
import { ANIMATION_US } from '../styles';
import { ToolPanel } from '../ToolPanel';

const KINDS: { id: AnimationKind | null; label: string }[] = [
  { id: null, label: 'None' },
  ...ANIMATIONS.filter((a) => !a.textOnly).map(({ kind, label }) => ({ id: kind, label })),
];

const SLOTS = [
  { slot: 'in', field: 'animIn', label: 'In', length: 'In length' },
  { slot: 'out', field: 'animOut', label: 'Out', length: 'Out length' },
] as const;

/** How a picture or a shape comes in and goes out, and how long each takes. */
export function AnimationPanel({ item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { clip } = item;
  const longest = maxAnimationUs(clip.durationUs);
  return (
    <ToolPanel title="Animation">
      {SLOTS.map(({ slot, field, label, length }) => {
        const set = clip[field];
        const durationUs = Math.min(set?.durationUs ?? ANIMATION_US, longest);
        const pick = (kind: AnimationKind | null) =>
          kind !== (set?.kind ?? null) &&
          edit([{ type: 'setAnimation', clipId: clip.id, slot, animation: kind && { kind, durationUs } }]).catch(fail);
        return [
          <ChipRow key={slot} label={label} items={KINDS} current={set?.kind ?? null} disabled={!!lock} onPick={pick} />,
          set && (
            <Slide
              key={length}
              ids={[clip.id]}
              label={length}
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
          ),
        ];
      })}
    </ToolPanel>
  );
}
