import { blockFloor, blockStart, liftBlock, mainSlot, moveBlock, packs, type Moving } from '../../../../src/lib/moves';
import { MAIN_TRACK, displayTracks, isCaptionTrack, mainClips } from '../../../../src/lib/project';
import type { EditCmd, Project, Track } from '../../types';

/** How near the line between two tracks the finger puts a clip on a new track there. */
const GAP_PX = 7;

/** Where a track's lane sits among the lanes, without the room below it. */
export type Row = { top: number; height: number };
export type Rows = Map<string, Row>;

/** A clip lifted by a long press and moved with the finger, with the clips that move along. */
export type Move = Moving & {
  track: Track;
  /** Every clip that moves, the lifted one first. */
  ids: string[];
  candidates: number[];
  /** The playhead when the clip lifted; the timeline scrolling on under the finger adds the time it scrolled. */
  t0: number;
  /** Where the finger touched, in the lanes. */
  y0: number;
  dy: number;
  snapUs: number | null;
};

const fits = (track: Track, m: Moving & { track: Track }) =>
  track.kind === m.track.kind && isCaptionTrack(track) === isCaptionTrack(m.track) && !(m.block && track.id === MAIN_TRACK);

/**
 * What is under the finger at `y` of the lanes: a track the clips can go on, the line between two video or text tracks,
 * where they open a new track, or the room above or below the tracks of their kind.
 */
export function targetAt(project: Project, rows: Rows, gap: number, m: Moving & { track: Track }, y: number): Moving['target'] {
  const lanes = displayTracks(project).flatMap((track) => {
    const row = rows.get(track.id);
    return row ? [{ track, top: row.top, bottom: row.top + row.height }] : [];
  });
  const own = lanes.filter(({ track }) => (track.kind === 'audio') === (m.track.kind === 'audio'));
  if (own.length === 0) return undefined;
  const moving = new Set((m.trackId === MAIN_TRACK || !m.block ? [m.clip] : m.block).map((c) => c.id));
  const alone = m.track.clips.every((c) => moving.has(c.id));
  if (m.track.kind !== 'audio') {
    for (let i = 0; i + 1 < own.length; i++) {
      const [upper, lower] = [own[i], own[i + 1]];
      if (Math.abs(y - (upper.bottom + lower.top) / 2) > GAP_PX) continue;
      if (!(alone && (upper.track.id === m.trackId || lower.track.id === m.trackId))) return { below: upper.track.id };
    }
    if (y < own[0].top - gap / 2) return null;
  } else if (y >= own[own.length - 1].bottom) return null;
  const hit = lanes.find((lane) => y >= lane.top && y < lane.bottom)?.track;
  return hit && hit.id !== m.trackId && !hit.locked && fits(hit, m) ? hit.id : undefined;
}

/** The main-track clips `m` puts in and where: before `others[at]`, from `slotUs` on; null when it does not go on the main track. */
export function mainDrop(project: Project, m: Move) {
  const main = mainClips(project);
  if (packs(m)) {
    const ids = m.block.map((c) => c.id);
    return { ids, ...mainSlot(main, new Set(ids), blockStart(m), blockFloor(m)) };
  }
  if (m.block || (m.target !== MAIN_TRACK && !(m.target === undefined && m.trackId === MAIN_TRACK))) return null;
  return { ids: [m.clip.id], ...mainSlot(main, new Set([m.clip.id]), Math.max(0, m.clip.startUs + m.dxUs)) };
}

/** Above every other video and text track, or below every sound track, as the lanes show it. */
function newTrackAtEnd(project: Project, kind: Track['kind']) {
  if (kind === 'audio') return { trackId: null };
  const top = project.tracks.findLast((t) => t.kind !== 'audio');
  return { trackId: top?.id ?? MAIN_TRACK, newTrack: 'above' as const };
}

/** The edits a drop of `m` makes as one undo step, as the desktop's drag; null when nothing would change. */
export function moveEdits(project: Project, m: Move): EditCmd[] | null {
  const startUs = Math.max(0, m.clip.startUs + m.dxUs);
  const main = mainDrop(project, m);
  if (m.block) {
    const ids = m.block.map((c) => c.id);
    const along = m.group?.map((c) => c.id) ?? [];
    if (packs(m) && main) return moveBlock(project, ids, main.others[main.at]?.id ?? null, along);
    if (m.target === null && m.track.kind !== 'audio') {
      const { trackId } = newTrackAtEnd(project, m.track.kind);
      const together: EditCmd[] = along.length > 0 && m.dxUs !== 0 ? [{ type: 'moveClips', clipIds: along, offsetUs: m.dxUs }] : [];
      return [...together, { type: 'moveClips', clipIds: ids, offsetUs: m.dxUs, trackId, newTrack: 'above' }];
    }
    if (m.target !== undefined) return liftBlock(project, m.track, ids, along, m.dxUs, m.target);
    return m.dxUs === 0 ? null : [{ type: 'moveClips', clipIds: [...ids, ...along], offsetUs: m.dxUs }];
  }
  const clipId = m.clip.id;
  if (m.target === null) return [{ type: 'moveClip', clipId, startUs, ...newTrackAtEnd(project, m.track.kind) }];
  if (m.target && typeof m.target === 'object') return [{ type: 'moveClip', clipId, trackId: m.target.below, startUs, newTrack: 'below' }];
  const trackId = m.target ?? m.trackId;
  if (trackId === m.trackId && (main ? main.at === m.track.clips.findIndex((c) => c.id === clipId) : startUs === m.clip.startUs))
    return null;
  return [{ type: 'moveClip', clipId, trackId, startUs }];
}
