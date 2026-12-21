import { Directory, File, Paths } from 'expo-file-system';
import { Asset, requestPermissionsAsync } from 'expo-media-library/next';
import { Platform, Share } from 'react-native';
import { create } from 'zustand';

import { send, stop, useAi } from './ai';
import { projectDuration } from './editor/state';
import { call, createProject, edit, localPath, message, openProject, sameProject, startJob, useEngine } from './engine';
import { share } from '../modules/nuzky-engine';
import { onScreen } from './phone';
import { useSettings } from './settings';
import { gallery } from './theme';
import { leaveWork } from './work';
import type { MadeReel, ReelCandidate, ReelFinish } from '../../src/lib/types';

/** What Find moments asks ChatGPT, as the desktop's Find reels asks its agent (`src/lib/reels.ts`). */
const FIND_REELS =
  "Find the moments in this video that work as reels on their own and propose them for me to pick. Transcribe it first if it has no transcript. Don't change the video itself.";

export type Source = { path: string; name: string; durationUs: number; width: number; height: number; bytes: number };
export type Reel = { path: string; title: string; durationUs: number; startUs: number; endUs: number };

type ReelsState = {
  /** The long video's project, which the reels are made from and saved beside. */
  source: Source | null;
  count: number;
  lengthS: number;
  finish: ReelFinish;
  topic: string;
  /** Find moments: recognising the speech, then ChatGPT looking for moments. */
  phase: 'idle' | 'transcribing' | 'finding';
  transcribing: string | null;
  /** The long video whose speech is recognised. */
  transcribed: string | null;
  /** The reels made last, in the order they play in the long video. */
  made: Reel[];
};

export const useReels = create<ReelsState>(() => ({
  source: null,
  count: 4,
  lengthS: 30,
  finish: { clean: true, captions: true, zooms: true },
  topic: '',
  phase: 'idle',
  transcribing: null,
  transcribed: null,
  made: [],
}));

const set = useReels.setState;

/** Moments not made yet, in the order they are said. */
export const moments = (candidates: ReelCandidate[] | undefined) =>
  [...(candidates ?? [])].filter((c) => c.status !== 'made').sort((a, b) => a.startUs - b.startUs);

/** Makes the long video a project of its own, as the desktop opens a long video before finding reels in it. */
export async function chooseSource(file: string, name: string) {
  await leaveWork();
  const folder = new Directory(Paths.document, 'nuzky', 'media', `reels-${Date.now()}`);
  folder.create({ intermediates: true });
  const target = new File(folder, name);
  await new File(file).copy(target);
  const snapshot = await createProject([localPath(target.uri)], 'original');
  const { width, height } = snapshot.project.canvas;
  set({
    source: {
      path: snapshot.path,
      name: snapshot.project.name,
      durationUs: projectDuration(snapshot.project),
      width,
      height,
      bytes: target.size ?? 0,
    },
    phase: 'idle',
  });
}

/** The long video is the open project again, after a reel was opened to play or export it. */
export async function openSource() {
  const source = useReels.getState().source;
  if (source && !sameProject(useEngine.getState().snapshot?.path, source.path)) await openProject(source.path);
}

/** Recognises the long video's speech on the phone, which finding moments needs; resolves with why not, or null. */
export async function transcribe(): Promise<string | null> {
  await openSource();
  const { speechModel, exactTiming } = useSettings.getState();
  const epoch = useEngine.getState().snapshot?.sessionEpoch;
  set({ phase: 'transcribing' });
  try {
    const id = await startJob('transcribe', { model: speechModel, measureWords: exactTiming, epoch });
    set({ transcribing: id });
    const job = await waitJob(id);
    set({ phase: 'idle', transcribing: null });
    if (job.error) return job.cancelled ? null : message(job.error);
    set({ transcribed: useReels.getState().source?.path ?? null });
    return null;
  } catch (e) {
    set({ phase: 'idle', transcribing: null });
    throw e;
  }
}

/** Asks ChatGPT for the moments, after recognising the speech when that has not run; resolves with why none came, or null. */
export async function findMoments(): Promise<string | null> {
  const { count, lengthS, topic, source, transcribed } = useReels.getState();
  if (transcribed !== source?.path) {
    const why = await transcribe();
    if (why || useReels.getState().transcribed !== source?.path) return why;
  }
  await openSource();
  set({ phase: 'finding' });
  const prompt = [
    FIND_REELS,
    `Propose up to ${count} reels, each at most ${lengthS} s long (max_duration_us ${lengthS * 1_000_000}).`,
    topic.trim() ? `They should be about: ${topic.trim()}` : '',
  ].join(' ');
  await send(prompt.trim());
  await new Promise<void>((resolve) => {
    if (!useAi.getState().turn) return resolve();
    const unsubscribe = useAi.subscribe((s) => {
      if (!s.turn) {
        unsubscribe();
        resolve();
      }
    });
  });
  set({ phase: 'idle' });
  const snapshot = useEngine.getState().snapshot;
  if (!sameProject(snapshot?.path, source?.path)) return null;
  const found = moments(snapshot?.project.reelCandidates);
  if (found.length > 0) {
    await pickBest(found, count);
    return null;
  }
  const last = useAi.getState().items.at(-1);
  if (last?.kind === 'stopped') return null;
  return last?.kind === 'error' ? last.message : last?.kind === 'agent' ? last.text.trim() : 'No moments were found. Try another topic.';
}

/** Checks the best `count` moments, as one undo step, when none is checked yet. */
async function pickBest(found: ReelCandidate[], count: number) {
  if (found.some((c) => c.status === 'picked')) return;
  const best = [...found].sort((a, b) => b.score - a.score).slice(0, count);
  await edit(best.map((c) => ({ type: 'updateReelCandidate', candidate: { ...c, status: 'picked' } })));
}

export async function cancelFinding() {
  const { phase, transcribing } = useReels.getState();
  if (phase === 'transcribing' && transcribing) await call('cancel', { id: transcribing });
  if (phase === 'finding') await stop();
}

export function setPicked(c: ReelCandidate, picked: boolean) {
  return edit([{ type: 'updateReelCandidate', candidate: { ...c, status: picked ? 'picked' : 'proposed' } }]);
}

/** Makes a project beside the long video of each checked moment; resolves with why it did not, or null. */
export async function makeReels(): Promise<string | null> {
  const snapshot = useEngine.getState().snapshot;
  const picked = moments(snapshot?.project.reelCandidates).filter((c) => c.status === 'picked');
  if (!snapshot || picked.length === 0) return null;
  const { finish } = useReels.getState();
  const id = await startJob('makeReels', { ids: picked.map((c) => c.id), finish, epoch: snapshot.sessionEpoch });
  const job = await waitJob(id);
  if (job.error) return job.cancelled ? null : message(job.error);
  const made: MadeReel[] = job.result.reels;
  set({
    made: made.map((reel) => {
      const c = picked.find((p) => p.id === reel.id)!;
      return { path: reel.path, title: c.title, durationUs: reel.durationUs, startUs: c.startUs, endUs: c.endUs };
    }),
  });
  return null;
}

/**
 * Exports the reels as one job, which goes on outside Nuzky, then puts them in Photos, or shares each when saving to
 * Photos is off. The ones finished before a stop or a failure are kept too.
 */
export async function exportReels(reels: Reel[]): Promise<string | null> {
  const toAlbum = useSettings.getState().saveToAlbum;
  if (toAlbum && !(await requestPermissionsAsync(true)).granted) return `Allow Nuzky to add to ${gallery} in Settings, then try again.`;
  const dir = new Directory(Paths.cache, 'exports');
  if (!dir.exists) dir.create({ intermediates: true });
  const now = Date.now();
  const outs = reels.map((reel, i) => `${localPath(dir.uri)}/${reel.title.replace(/[/\\:#?%]/g, ' ')} ${now + i}.mp4`);
  const id = await startJob('exportReels', {
    reels: reels.map((reel, i) => ({ path: reel.path, out: outs[i] })),
    resolution: useSettings.getState().exportResolution,
    fps: 30,
  });
  const job = await waitJob(id);
  for (const out of outs) {
    const file = new File(encodeURI(`file://${out}`));
    if (!file.exists) continue;
    if (toAlbum) {
      await Asset.create(file.uri);
      file.delete();
      continue;
    }
    await onScreen();
    if (Platform.OS === 'android') await share(file.contentUri, 'video/mp4');
    else await Share.share({ url: file.uri });
  }
  if (!job.error || job.cancelled) return null;
  return job.error.startsWith('NO_SPACE') ? 'The phone is out of space for this.' : message(job.error);
}

/** A job the engine already started, until it ends. */
function waitJob(id: string) {
  return new Promise<NonNullable<ReturnType<typeof useEngine.getState>['jobs'][string]>>((resolve) => {
    const check = (jobs: ReturnType<typeof useEngine.getState>['jobs']) => {
      if (!jobs[id]?.done) return false;
      resolve(jobs[id]);
      return true;
    };
    if (check(useEngine.getState().jobs)) return;
    const unsubscribe = useEngine.subscribe((s) => check(s.jobs) && unsubscribe());
  });
}
