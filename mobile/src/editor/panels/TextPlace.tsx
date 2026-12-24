import { RotateCcw } from 'lucide-react-native';
import { Fragment, useMemo } from 'react';

import { ownTransform, transformAtPlayhead } from '../../../../src/lib/keyframes';
import { allClips, findClip, transformEdit } from '../../../../src/lib/project';
import type { Animation, AnimationKind, Clip, Project, Transform } from '../../../../src/lib/types';
import { message, useEngine } from '../../engine';
import { Action, Chip, ChipRow, LockNote, SideRow, SliderChoice, SliderRow } from '../parts';
import { passEntry } from '../steps';
import { ANIMATIONS, ANIMATION_US, changing, distinct, editNext, type Change } from '../styles';

const PLACE = ['x', 'y', 'scale', 'rotation', 'opacity'] as const;

export type Place = Pick<Transform, (typeof PLACE)[number]>;

const placeOf = (t: Transform): Place => ({ x: t.x, y: t.y, scale: t.scale, rotation: t.rotation, opacity: t.opacity });

/** Where a text is at the playhead. */
const usePlace = (clip: Clip): Place => {
  const moving = clip.keyframes.length > 0;
  const timeUs = useEngine((s) => (moving ? (s.transport.playing ? Math.floor(s.transport.tUs / 1e5) * 1e5 : s.transport.tUs) : 0));
  return placeOf(moving ? transformAtPlayhead(clip, timeUs) : ownTransform(clip));
};

/** Where the captions without keyframes are, each place once. */
export const usePlaces = (clips: Clip[]) =>
  useMemo(() => distinct(clips.filter((c) => c.keyframes.length === 0).map((c) => placeOf(ownTransform(c)))), [clips]);

/** Moves one text; one with keyframes gets a keyframe at the playhead. */
const placingClip = (clipId: string): Change<Partial<Place>> =>
  changing((project: Project, patch: Partial<Place>, timeUs) => {
    const clip = findClip(project, clipId)?.clip;
    return clip ? [transformEdit(clip, project, timeUs, patch)] : [];
  });

/** Why a text with keyframes cannot move now: away from it there is no moment to move it at. */
const useKeyedWhy = (clip: Clip) =>
  useEngine((s) => {
    const t = s.transport.tUs - clip.startUs;
    return clip.keyframes.length === 0 || (t >= 0 && t < clip.durationUs) ? null : 'Move the playhead over this text to place it.';
  });

/**
 * Where texts sit: the usual places with one tap, in the middle unless a place has its own `x`, and each value exactly.
 * `places` are those of the texts, the one shown first; `home` is where Reset puts them. How big they are is Size, beside the font.
 */
export function PlaceRows({
  places,
  presets,
  home,
  disabled,
  onMove,
  onChange,
}: Change<Partial<Place>> & { places: Place[]; presets: { label: string; x?: number; y: number }[]; home: Place; disabled?: boolean }) {
  const place = places[0] ?? home;
  const mixed = (key: keyof Place) => places.some((p) => Math.abs(p[key] - place[key]) > 1e-4);
  const near = (a: number, b: number) => Math.abs(a - b) < 0.01;
  const slider = (label: string, key: keyof Place, k: number, [min, max]: [number, number], unit: string, step = 1) => ({
    ...{ label, min, max, step, disabled },
    value: Math.round((place[key] * k) / step) * step,
    mixed: mixed(key),
    format: (v: number) => `${v}${unit}`,
    onMove: (v: number) => onMove({ [key]: v / k }),
    onDone: (v: number, id: string) => onChange({ [key]: v / k }, id),
  });
  return (
    <>
      <SideRow label="Place">
        {() => (
          <>
            {presets.map(({ label, x = 0, y }) => (
              <Chip
                key={label}
                label={label}
                on={!mixed('x') && !mixed('y') && near(place.x, x) && near(place.y, y)}
                disabled={disabled}
                onPress={() => onChange({ x, y })}
              />
            ))}
            {!disabled && <Action label="Reset" Icon={RotateCcw} onPress={() => onChange(home)} />}
          </>
        )}
      </SideRow>
      <SliderChoice
        sliders={[
          slider('Position X', 'x', 100, [-100, 100], ' %', 0.5),
          slider('Position Y', 'y', 100, [-100, 100], ' %', 0.5),
          slider('Rotation', 'rotation', 1, [-180, 180], '°'),
          slider('Opacity', 'opacity', 100, [0, 100], ' %'),
        ]}
      />
    </>
  );
}

/** Where one text sits; `home` is where Reset puts it. */
export function ClipPlace({ clip, presets, home }: { clip: Clip; presets: { label: string; y: number }[]; home: Place }) {
  const place = usePlace(clip);
  const change = useMemo(() => placingClip(clip.id), [clip.id]);
  const why = useKeyedWhy(clip);
  return (
    <>
      <PlaceRows places={[place]} presets={presets} home={home} disabled={!!why} {...change} />
      <LockNote reason={why} />
    </>
  );
}

type Slot = 'in' | 'out';
type Kind = AnimationKind | 'none';

const animationOf = (clip: Clip, slot: Slot) => (slot === 'in' ? clip.animIn : clip.animOut) ?? null;
const SHORTEST_US = 100_000;
const LONGEST_US = 5_000_000;

/** How the texts `clips` appear and go, and how long that takes; one too short for it takes as long as it lasts. */
export function AnimationRows({ clips }: { clips: Clip[] }) {
  const ids = useMemo(() => new Set(clips.map((c) => c.id)), [clips]);
  const change = (slot: Slot, to: (clip: Clip, now: Animation | null) => Animation | null, key?: string) =>
    editNext(
      (project) =>
        allClips(project).flatMap((clip) =>
          ids.has(clip.id) ? [{ type: 'setAnimation' as const, clipId: clip.id, slot, animation: to(clip, animationOf(clip, slot)) }] : [],
        ),
      key,
    )
      .then((done) => done && slot === 'in' && passEntry(done, [...ids]))
      .catch((e) => useEngine.setState({ error: message(e) }));
  const pick = (slot: Slot, kind: Kind) =>
    change(slot, (clip, now) => {
      const half = Math.max(SHORTEST_US, Math.floor(clip.durationUs / 2));
      return kind === 'none' ? null : { kind, durationUs: Math.min(now?.durationUs ?? ANIMATION_US, half) };
    });
  const longest = Math.min(
    LONGEST_US,
    clips.reduce((us, c) => Math.max(us, c.durationUs), 0),
  );
  return (['in', 'out'] as const).map((slot) => {
    const name = slot === 'in' ? 'In' : 'Out';
    const all = clips.map((c) => animationOf(c, slot));
    const kind: Kind = all[0]?.kind ?? 'none';
    const lengths = all.flatMap((a) => (a ? [a.durationUs] : []));
    return (
      <Fragment key={slot}>
        <ChipRow<Kind>
          label={name}
          items={KINDS}
          current={all.every((a) => (a?.kind ?? 'none') === kind) ? kind : null}
          onPick={(next) => pick(slot, next)}
        />
        {lengths.length > 0 && (
          <SliderRow
            label={`${name} length`}
            value={Math.round(Math.max(...lengths) / 1e5) / 10}
            min={0.1}
            max={Math.max(0.2, Math.floor(longest / 1e5) / 10)}
            step={0.1}
            format={(v) => `${v.toFixed(1)} s`}
            onDone={(v, key) => change(slot, (_, now) => now && { ...now, durationUs: Math.round(v * 1e6) }, key)}
          />
        )}
      </Fragment>
    );
  });
}

const KINDS: { id: Kind; label: string }[] = [{ id: 'none', label: 'None' }, ...ANIMATIONS.map((a) => ({ id: a.kind, label: a.label }))];
