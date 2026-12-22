import { create } from 'zustand';

import { songName } from '../../../src/lib/beatText';
import { isRecordedVoiceover } from '../../../src/lib/soundPlace';
import type { BeatCutDone, BeatPlans, Rhythm, SongBeats } from '../../../src/lib/types';
import { acceptLate, result, call, message, useEngine, waitJob } from '../engine';
import { sayDone, sayWhy } from '../Messages';
import type { Clip, Project, Track } from '../types';
import { AI_EDITING, selected, useEditor } from './state';

/** What the last cut of a music clip did, for its panel after it. */
export type MadeCut = { rhythm: Rhythm; clips: number; repeated: number; captionsRemoved: number; keepSound: boolean };

/** The job listening to a song, or why it ended without its beat. */
type Finding = { job: string } | { stopped: true } | { failed: string };

type Beats = {
  /** By music clip: what each rhythm would cut, or why that cannot be known. */
  plans: Record<string, BeatPlans>;
  errors: Record<string, string>;
  chosen: Record<string, Rhythm>;
  made: Record<string, MadeCut>;
  /** By the song's file: its steady beat, for the ticks on its clips, and finding it. */
  songs: Record<string, SongBeats>;
  finding: Record<string, Finding>;
  keepSound: boolean;
  cutting: boolean;
};

const EMPTY = { plans: {}, errors: {}, chosen: {}, made: {}, songs: {}, finding: {} };

export const useBeats = create<Beats>(() => ({ ...EMPTY, keepSound: false, cutting: false }));

const without = <T>(all: Record<string, T>, key: string) => Object.fromEntries(Object.entries(all).filter(([k]) => k !== key));

const assetOf = (project: Project, clip: Clip) => {
  const content = clip.content;
  return content.type === 'media' ? project.assets.find((a) => a.id === content.assetId) : undefined;
};

/** Whether the clip is a song to cut to: a sound that keeps its place while cutting, and no recorded voice. */
export function isMusic(project: Project, track: Track, clip: Clip) {
  const asset = assetOf(project, clip);
  return track.kind === 'audio' && !!track.keepInPlace && !!asset?.hasAudio && !isRecordedVoiceover(asset);
}

type Load = { find: boolean; again: boolean };
const loading = new Map<string, Load>();

/**
 * What each rhythm would cut for this music clip, against the project as it is. When the song's beat is not known yet
 * and `find` is set, it finds it first. One request per clip at a time: a call meanwhile asks again once that one ends.
 */
export async function loadBeats(clipId: string, find: boolean) {
  const running = loading.get(clipId);
  if (running) {
    running.again = true;
    running.find ||= find;
    return;
  }
  const load: Load = { find, again: true };
  loading.set(clipId, load);
  try {
    while (load.again) {
      load.again = false;
      await loadOnce(clipId, load);
    }
  } finally {
    loading.delete(clipId);
  }
}

async function loadOnce(clipId: string, load: Load) {
  const snapshot = useEngine.getState().snapshot;
  const clip = snapshot?.project.tracks.flatMap((t) => t.clips).find((c) => c.id === clipId);
  const path = clip && assetOf(snapshot!.project, clip)?.path;
  if (!snapshot || !path) return;
  const epoch = snapshot.sessionEpoch;
  const current = () => useEngine.getState().snapshot?.sessionEpoch === epoch;
  try {
    const plans = await result<BeatPlans | null>('beatPlans', { clipId, epoch });
    if (!current()) return;
    if (!plans) {
      if (load.find && (await findBeat(clipId, path, epoch))) load.again = true;
      return;
    }
    useBeats.setState((s) => ({
      plans: { ...s.plans, [clipId]: plans },
      errors: without(s.errors, clipId),
      songs: plans.steady ? { ...s.songs, [path]: plans.song } : without(s.songs, path),
    }));
  } catch (e) {
    if (current()) useBeats.setState((s) => ({ plans: without(s.plans, clipId), errors: { ...s.errors, [clipId]: message(e) } }));
  }
}

/** Listens to the song of a clip until its beat is known; false when it was stopped, failed or the project closed. */
async function findBeat(clipId: string, path: string, epoch: string) {
  const id = await call<string | null>('findBeats', { clipId, epoch });
  if (!id) return true;
  useBeats.setState((s) => ({ finding: { ...s.finding, [path]: { job: id } } }));
  const job = await waitJob(id);
  if (useEngine.getState().snapshot?.sessionEpoch !== epoch) return false;
  const ended: Finding | null = job.cancelled ? { stopped: true } : job.error ? { failed: message(job.error) } : null;
  useBeats.setState((s) => ({ finding: ended ? { ...s.finding, [path]: ended } : without(s.finding, path) }));
  return !ended;
}

/** Listens to the song again after it was stopped or failed. */
export function findAgain(clipId: string, path: string) {
  useBeats.setState((s) => ({ finding: without(s.finding, path), errors: without(s.errors, clipId) }));
  return loadBeats(clipId, true);
}

/** Cuts the main track to the song in `rhythm` as one undo step. */
export async function cutToBeat(project: Project, clip: Clip, rhythm: Rhythm) {
  const { cutting, keepSound } = useBeats.getState();
  const snapshot = useEngine.getState().snapshot;
  if (cutting || !snapshot) return;
  if (snapshot.openRunLabel) return sayWhy(AI_EDITING);
  const song = songName(assetOf(project, clip)?.name ?? '');
  useBeats.setState({ cutting: true });
  try {
    const args = { clipId: clip.id, rhythm, keepVideoSound: keepSound, epoch: snapshot.sessionEpoch };
    const done = await result<BeatCutDone>('cutToBeat', args);
    if (!acceptLate(done.snapshot)) return;
    const made = { rhythm, clips: done.clips, repeated: done.repeated, captionsRemoved: done.captionsRemoved, keepSound };
    useBeats.setState((s) => ({ made: { ...s.made, [clip.id]: made }, chosen: { ...s.chosen, [clip.id]: rhythm } }));
    sayDone(`Cut ${done.clips} clips to the beat of ${song}`, done.snapshot);
  } catch (e) {
    useEngine.setState({ error: message(e) });
  } finally {
    useBeats.setState({ cutting: false });
  }
}

/** The song whose beat was looked for last while its clip is selected. */
let followed = '';

/** Selecting a song, or giving the selected clip another one, finds its beat, unless that was stopped or failed before. */
function follow() {
  const project = useEngine.getState().snapshot?.project ?? null;
  const item = selected(project, useEditor.getState().selection);
  const path = project && item && isMusic(project, item.track, item.clip) ? assetOf(project, item.clip)?.path : undefined;
  const now = path ? `${item!.clip.id} ${path}` : '';
  if (now === followed) return;
  followed = now;
  if (path && !useBeats.getState().finding[path]) loadBeats(item!.clip.id, true);
}

useEditor.subscribe(follow);
useEngine.subscribe((s, before) => {
  if (s.snapshot === before.snapshot) return;
  // Another project can reuse clip ids and paths for other files.
  if (s.snapshot?.sessionEpoch !== before.snapshot?.sessionEpoch) useBeats.setState(EMPTY);
  follow();
});
