import {
  EQUALIZERS,
  EQUALIZER_DB,
  ROOMS,
  VOICES,
  choiceEdit,
  cutTailUs,
  equalizerOf,
  hasChoice,
  lastShot,
  roomOf,
  voiceOf,
  type Choice,
} from '../../../../src/lib/soundChoices';
import type { Equalizer } from '../../../../src/lib/types';
import { fail } from '../../engine';
import { sayWhy } from '../../Messages';
import type { Clip, Project } from '../../types';
import { changeClips } from '../clipActions';
import { Dimmed, Slide } from '../controls';
import { Chip, Note, SideRow } from '../parts';
import { itemsOf, useLock, type Item } from '../state';
import { editNext } from '../styles';

type Group = Choice['group'];

/** The tabs of what a sound is changed into on purpose, in the order the sound goes through them. */
export const EFFECT_TABS: { id: Group; label: string }[] = [
  { id: 'voice', label: 'Changer' },
  { id: 'equalizer', label: 'Equalizer' },
  { id: 'room', label: 'Echo' },
];

const CHOICES: Record<Group, { id: string; label: string }[]> = { voice: VOICES, equalizer: EQUALIZERS, room: ROOMS };
const NONE: Record<Group, Choice> = {
  voice: { group: 'voice', id: 'none' },
  equalizer: { group: 'equalizer', id: 'flat' },
  room: { group: 'room', id: 'none' },
};

/** The first of the voice changer, the equalizer and the room that is on for the clip. */
export const effectOf = (clip: Clip) => EFFECT_TABS.find(({ id }) => !hasChoice(clip, NONE[id]))?.id;

const BANDS: { key: keyof Equalizer; label: string }[] = [
  { key: 'bassDb', label: 'Bass' },
  { key: 'midDb', label: 'Mid' },
  { key: 'trebleDb', label: 'Treble' },
];

const signed = (db: number) => `${db > 0 ? '+' : db < 0 ? '−' : ''}${Math.abs(db)} dB`;

/** How much of an echo the end of the video may cut off without a word about it. */
const HEARD_US = 100_000;

/** One of a sound's effects for one clip or several: what to change it into, and how strongly. They need no preparation,
 * so a change is heard at once, also while the video plays. */
export function SoundEffect({ project, items, group }: { project: Project; items: Item[]; group: Group }) {
  const lock = useLock();
  const clips = items.map((i) => i.clip);
  const ids = clips.map((c) => c.id);
  const pick = (id: string) => {
    const choice = { group, id } as Choice;
    changeClips(ids, ({ clip }) => (hasChoice(clip, choice) ? null : choiceEdit(clip, choice))).catch(fail);
  };
  const voices = clips.map(voiceOf);
  const rooms = clips.map(roomOf);
  return (
    <>
      <Dimmed why={lock}>
        <SideRow>
          {(reveal) =>
            CHOICES[group].map(({ id, label }) => {
              const on = clips.every((clip) => hasChoice(clip, { group, id } as Choice));
              return <Chip key={id} label={label} on={on} onPress={() => pick(id)} onLayout={on ? reveal : undefined} />;
            })
          }
        </SideRow>
      </Dimmed>
      {group === 'voice' && voices.every((v) => v.kind !== 'none') && (
        <Slide
          ids={ids}
          label="Strength"
          values={voices.map((v) => v.strength)}
          min={1}
          max={100}
          change={(strength) => ({ clip }) =>
            voiceOf(clip).kind === 'none' ? null : { type: 'updateClip', clipId: clip.id, voiceEffect: { ...voiceOf(clip), strength } }
          }
        />
      )}
      {group === 'equalizer' &&
        BANDS.map(({ key, label }) => (
          <Slide
            key={key}
            ids={ids}
            label={label}
            values={clips.map((clip) => equalizerOf(clip)[key])}
            scale={1}
            min={-EQUALIZER_DB}
            max={EQUALIZER_DB}
            format={signed}
            change={(db) => ({ clip }) => ({ type: 'updateClip', clipId: clip.id, equalizer: { ...equalizerOf(clip), [key]: db } })}
          />
        ))}
      {group === 'room' && rooms.every((r) => r.kind !== 'none') && (
        <Slide
          ids={ids}
          label="Strength"
          values={rooms.map((r) => r.strength)}
          min={1}
          max={100}
          change={(strength) => ({ clip }) =>
            roomOf(clip).kind === 'none' ? null : { type: 'updateClip', clipId: clip.id, room: { ...roomOf(clip), strength } }
          }
        />
      )}
      {group === 'room' && <CutEcho project={project} clips={clips} />}
    </>
  );
}

/** Says that the end of the video cuts the echo of the clips off, and offers to hold the last picture until it rang out. */
function CutEcho({ project, clips }: { project: Project; clips: Clip[] }) {
  const lock = useLock();
  const lostUs = cutTailUs(project, clips);
  if (lostUs < HEARD_US) return null;
  const ids = clips.map((c) => c.id);
  const hold = () =>
    editNext((now) => {
      const durationUs = Math.ceil(
        cutTailUs(
          now,
          itemsOf(now, ids).map(({ clip }) => clip),
        ),
      );
      const shot = lastShot(now);
      if (!shot || durationUs < HEARD_US) return [];
      return [{ type: 'freezeFrame', clipId: shot.id, atUs: shot.startUs + shot.durationUs - 1, durationUs }];
    }).catch(fail);
  const held = !!lastShot(project);
  return (
    <Note
      text={`The echo is cut off ${(lostUs / 1e6).toFixed(1)} s early, where the video ends.${held ? '' : ' Make the last picture longer to hear it all.'}`}
      action={held ? 'Hold last frame' : undefined}
      onAction={() => (lock ? sayWhy(lock) : hold())}
    />
  );
}
