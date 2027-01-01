import { Directory, File } from 'expo-file-system';
import { Asset, requestPermissionsAsync } from 'expo-media-library/next';
import { useMemo } from 'react';
import { Platform, Share } from 'react-native';
import { create } from 'zustand';

import { FIND_REELS, candidateOf, leftOut, runsInto, whyNoReels } from '../../src/lib/reelRules';
import { count as counted } from '../../src/lib/transcript';
import type { MadeReel, ReelCandidate, ReelStatus } from '../../src/lib/types';
import { share } from '../modules/nuzky-engine';
import { aiReady, exportedPath, request, stop, useAi } from './ai';
import { offerCredits } from './credits';
import { withoutText, type Without } from './editor/looks';
import { mainClips, projectDuration, useLock } from './editor/state';
import { editNext } from './editor/styles';
import {
  acceptLate,
  call,
  createProject,
  fail,
  fileUri,
  latestJob,
  leaveWork,
  loadProjects,
  message,
  openProject,
  redo,
  result,
  runJob,
  sameProject,
  seek,
  sessionEpoch,
  startJob,
  undo,
  useEngine,
  waitJob,
  type Step,
} from './engine';
import { fileName, plainAddress } from './files';
import { keep } from './importMedia';
import { say } from './Messages';
import { onScreen } from './phone';
import { useOnline, useSettings } from './settings';
import { inShownTeam } from './teams';
import { recogniser } from './onlineSpeech';
import { askModel, speechArgs, speechMessage } from './speech';
import { gallery } from './theme';
import type { Project, Snapshot } from './types';

/** The long video's project as it was open last: `candidates` are its moments and the reels made of it. */
export type Source = {
  path: string;
  name: string;
  durationUs: number;
  width: number;
  height: number;
  /** The size of the video itself when the project plays only one, else the project's. */
  picture: { width: number; height: number };
  bytes: number;
  candidates: ReelCandidate[];
  /** Some picture of it is not 9:16, so a reel has to crop it or put it over a blurred copy. */
  reframed: boolean;
};

/** A reel made of the long video, as its own project is now; `path` is null when that project is not on this phone. */
export type Reel = { id: string; path: string | null; title: string; durationUs: number; poster: string | null };

/** The first and the last word of a moment. */
type Bounds = { from: number; to: number };

/** How many changes of the moment on screen Undo and Redo go through, while the project is at `revision`. */
type Steps = { revision: number | undefined; done: number; undone: number };

type ReelsState = {
  /** The long video's project, which the reels are made from and saved beside. */
  source: Source | null;
  count: number;
  lengthS: number;
  topic: string;
  /** Find moments: recognising the speech, then the AI looking for moments, or Nuzky itself. */
  phase: 'idle' | 'transcribing' | 'finding' | 'looking';
  /** The job that recognises the speech or looks for moments without an AI. */
  job: string | null;
  /** The long video whose speech is recognised. */
  transcribed: string | null;
  /** The words moments were moved to while the engine measures them, by moment, so they show at once. */
  trims: Record<string, Bounds>;
  steps: Steps;
  /** The made reels Review shows, and the one it opens on. */
  review: { ids: string[]; at: string };
  /** What was left out of each reel made since Nuzky started, and why. */
  leftOut: Record<string, string[]>;
};

export const useReels = create<ReelsState>(() => ({
  source: null,
  count: 4,
  lengthS: 30,
  topic: '',
  phase: 'idle',
  job: null,
  transcribed: null,
  trims: {},
  steps: { revision: undefined, done: 0, undone: 0 },
  review: { ids: [], at: '' },
  leftOut: {},
}));

const set = useReels.setState;
const fileAt = (path: string) => new File(fileUri(path));

/** Moments not made yet, in the order they are said. */
export const moments = (candidates: ReelCandidate[] | undefined) =>
  [...(candidates ?? [])].filter((c) => c.status !== 'made').sort((a, b) => a.startUs - b.startUs);

/** The file of its first video for a project nobody named yet. */
function nameOf(project: Project) {
  const content = mainClips(project)[0]?.content;
  const asset = content?.type === 'media' ? project.assets.find((a) => a.id === content.assetId) : undefined;
  return project.name === 'Untitled project' && asset ? asset.name.replace(/\.\w+$/, '') : project.name;
}

/** The size of the one video the project plays, or its own when it plays more. */
function pictureOf(project: Project) {
  const played = new Set(mainClips(project).flatMap(({ content }) => (content.type === 'media' ? [content.assetId] : [])));
  const only = played.size === 1 ? project.assets.find((a) => played.has(a.id)) : undefined;
  const { width, height } = only?.width && only.height ? only : project.canvas;
  return { width, height };
}

const sourceOf = ({ path, project }: Snapshot, bytes: number): Source => ({
  path,
  name: nameOf(project),
  durationUs: projectDuration(project),
  width: project.canvas.width,
  height: project.canvas.height,
  picture: pictureOf(project),
  bytes,
  candidates: project.reelCandidates ?? [],
  reframed: mainClips(project).some(({ content }) => {
    const asset = content.type === 'media' ? project.assets.find((a) => a.id === content.assetId) : undefined;
    return !!asset?.width && !!asset.height && Math.abs(asset.width / asset.height - 9 / 16) > 0.01;
  }),
});

useEngine.subscribe(({ snapshot }, before) => {
  const { source } = useReels.getState();
  if (snapshot && source && snapshot !== before.snapshot && sameProject(snapshot.path, source.path))
    set({ source: sourceOf(snapshot, source.bytes) });
});

// What the reels should be about was said of the video before.
useReels.subscribe(({ source, topic }, before) => {
  if (topic && before.source && !sameProject(source?.path, before.source.path)) set({ topic: '' });
});

/** Makes the open project the long video reels are found in. */
export function chooseOpen() {
  const { snapshot } = useEngine.getState();
  if (!snapshot || sameProject(useReels.getState().source?.path, snapshot.path)) return;
  const bytes = snapshot.project.assets.reduce((sum, a) => sum + (fileAt(a.path).size ?? 0), 0);
  set({ source: sourceOf(snapshot, bytes), phase: 'idle' });
}

/** Makes the long video a project of its own, as the desktop opens a long video before finding reels in it. */
export async function chooseSource(file: string, name: string) {
  await leaveWork();
  await createProject([await keep(new File(file), name)], 'original', inShownTeam());
  chooseOpen();
}

/** The long video is the open project again, after a reel was opened to play or export it. */
export async function openSource() {
  const source = useReels.getState().source;
  if (source && !sameProject(useEngine.getState().snapshot?.path, source.path)) await openProject(source.path);
}

/** Recognises the long video's speech on the phone, which finding moments needs; resolves with why not, or null. */
export async function transcribe(anyModel = false, refresh = false): Promise<string | null> {
  await openSource();
  const epoch = useEngine.getState().snapshot?.sessionEpoch;
  set({ phase: 'transcribing' });
  try {
    const id = await startJob('transcribe', { ...(await speechArgs()), model: await recogniser(), refresh, anyModel, epoch });
    set({ job: id });
    const job = await waitJob(id);
    set({ phase: 'idle', job: null });
    if (job.error?.includes('MODEL_WEAK')) {
      const answer = await askModel(job.error);
      return answer && epoch === useEngine.getState().snapshot?.sessionEpoch ? transcribe(answer.anyModel, refresh) : null;
    }
    if (job.error) return job.cancelled ? null : speechMessage(job.error);
    set({ transcribed: useReels.getState().source?.path ?? null });
    return null;
  } catch (e) {
    set({ phase: 'idle', job: null });
    throw e;
  }
}

/** Whether Nuzky finds the moments itself, as no AI is set up or the phone is offline. */
export function useFindsAlone() {
  const { online } = useOnline();
  return useAi((s) => s.status !== null && !(online && aiReady(s)));
}

/** How many new moments were found and, without any, why; no reason when the user stopped it. */
type Found = { found: number; why: string | null };

/** Recognises the speech of the long video unless that has run; answers why moments cannot be found, or null. */
async function heard(source: Source): Promise<Found | null> {
  if (useReels.getState().transcribed !== source.path) {
    const why = await transcribe();
    if (why || useReels.getState().transcribed !== source.path) return { found: 0, why };
  }
  await openSource();
  return null;
}

const openTimeline = () => useEngine.getState().snapshot?.timelines.find((t) => t.open)?.id;

/**
 * Finds moments on the phone from the words and the sound, without an AI. They replace the ones not made yet, on the
 * timeline that was open. Words missing from a clip added since the speech was recognised are recognised first, `again`.
 */
export async function findMomentsHere(again = false): Promise<Found> {
  const { count, source } = useReels.getState();
  if (!source) return { found: 0, why: null };
  const failed = await heard(source);
  if (failed) return failed;
  const [epoch, timeline] = [sessionEpoch(), openTimeline()];
  set({ phase: 'looking' });
  try {
    const id = await startJob('findReels', { epoch });
    set({ job: id });
    const job = await waitJob(id);
    if (job.cancelled || epoch !== sessionEpoch()) return { found: 0, why: null };
    if (job.error?.includes('SPEECH_CHANGED'))
      return { found: 0, why: 'The video changed while Nuzky was looking for moments. Find them again.' };
    if (job.error?.includes('TRANSCRIPT_MISSING') && !again) {
      set({ transcribed: null });
      return await findMomentsHere(true);
    }
    if (job.error) return { found: 0, why: message(job.error) };
    // The job can end before the project it changed arrives.
    acceptLate(await call<Snapshot>('snapshot'));
    if (timeline !== openTimeline()) return { found: 0, why: null };
    const found = moments(useReels.getState().source?.candidates);
    if (!job.result) return { found: 0, why: NOTHING_HERE + (found.length > 0 ? ' The moments found before stay.' : '') };
    await pickBest(found, count);
    return { found: found.length, why: null };
  } finally {
    set({ phase: 'idle', job: null });
  }
}

const NOTHING_HERE = 'Nuzky found no moment of 15 to 60 s that stands on its own. An AI, which understands what is said, may find some.';

/** Asks the AI for the moments, after recognising the speech when that has not run. They replace the ones not made yet. */
export async function findMoments(): Promise<Found> {
  const { count, lengthS, topic, source } = useReels.getState();
  if (!source) return { found: 0, why: null };
  const failed = await heard(source);
  if (failed) return failed;
  const known = new Set(useReels.getState().source?.candidates.map((c) => c.id));
  const prompt = [
    FIND_REELS,
    `Propose up to ${count} reels, each at most ${lengthS} s long (max_duration_us ${lengthS * 1_000_000}).`,
    topic.trim() ? `They should be about: ${topic.trim()}` : '',
  ].join(' ');
  set({ phase: 'finding' });
  let said: string | null;
  try {
    said = await request(prompt.trim(), { title: ['Find moments', topic.trim()].filter(Boolean).join(': '), task: { type: 'reels' } });
  } finally {
    set({ phase: 'idle' });
  }
  const now = useReels.getState().source;
  if (!sameProject(now?.path, source.path) || !sameProject(useEngine.getState().snapshot?.path, source.path))
    return { found: 0, why: null };
  const found = moments(now?.candidates).filter((c) => !known.has(c.id));
  if (found.length > 0) {
    await pickBest(found, count);
    return { found: found.length, why: null };
  }
  return { found: 0, why: said === null ? null : said || 'No moments were found. Try another topic.' };
}

/** Checks the best `count` moments, as one undo step, when none is checked yet. */
async function pickBest(found: ReelCandidate[], count: number) {
  if (found.some((c) => c.status === 'picked')) return;
  const best = [...found].sort((a, b) => b.score - a.score).slice(0, count);
  await setStatus(
    best.map((c) => c.id),
    'picked',
  );
}

export async function cancelFinding() {
  const { phase, job } = useReels.getState();
  if (job) await call('cancel', { id: job });
  if (phase === 'finding') await stop();
}

/** Why the moments cannot change now, or null: the AI holds the project, or they are being looked for or made. */
export function useReelsLock() {
  const lock = useLock();
  const making = useEngine((s) => isRunning(latestJob('reels')(s)));
  const looking = useReels((s) => s.phase === 'looking');
  if (looking) return 'Nuzky is looking for other moments. Cancel that to change these.';
  return lock ?? (making ? 'Reels are being made. Cancel that to change the moments.' : null);
}

export const isRunning = (job: { done?: boolean } | null) => !!job && !job.done;

const revisionNow = () => useEngine.getState().snapshot?.revision;

/** Changes the moments `ids` as one undo step, each as the edit before left it; a made one stays as it is. */
async function update(ids: string[], change: (c: ReelCandidate) => ReelCandidate) {
  let before: number | undefined;
  const changed = await editNext((project) => {
    before = revisionNow();
    return (project.reelCandidates ?? [])
      .filter((c) => ids.includes(c.id) && c.status !== 'made')
      .map((c) => ({ type: 'updateReelCandidate', candidate: change(c) }));
  });
  if (changed)
    set(({ steps }) => ({ steps: { revision: changed.revision, done: steps.revision === before ? steps.done + 1 : 1, undone: 0 } }));
}

/** Checks, unchecks, rejects or restores moments, as one undo step. */
export async function setStatus(ids: string[], status: Exclude<ReelStatus, 'made'>) {
  const project = useEngine.getState().snapshot?.project;
  const why = (id: string) => {
    const c = candidateOf(project, id);
    return c?.status === 'rejected' ? runsInto(project, id, c.from, c.to) : null;
  };
  const taken = status === 'rejected' ? undefined : ids.map(why).find(Boolean);
  if (taken) return useEngine.setState({ error: taken });
  await update(ids, (c) => ({ ...c, status })).catch(fail);
}

/** Opens the long video at a moment, with no change of the moment to undo yet. */
export async function openMoment({ startUs }: ReelCandidate) {
  await openSource();
  seek(startUs);
  set({ steps: { revision: revisionNow(), done: 0, undone: 0 } });
}

/** Whether the moment on screen was changed since it was opened, for Undo, and whether that was undone, for Redo. */
export function useMomentSteps() {
  const { revision, done, undone } = useReels((s) => s.steps);
  const current = useEngine((s) => s.snapshot?.revision === revision);
  return { canUndo: current && done > 0, canRedo: current && undone > 0 };
}

let stepped: Promise<unknown> = Promise.resolve();

/** Undoes the last change of the moment on screen, or makes it again, never one from before it was opened; resolves with
 * what it was. */
export function stepMoment(way: 'undo' | 'redo'): Promise<Step | null> {
  const next = stepped.then(async () => {
    await settled();
    const { revision, done, undone } = useReels.getState().steps;
    if (revision !== revisionNow() || (way === 'undo' ? done : undone) === 0) return null;
    const step = await (way === 'undo' ? undo() : redo());
    const by = way === 'undo' ? -1 : 1;
    if (step) set({ steps: { revision: revisionNow(), done: done + by, undone: undone - by } });
    return step;
  });
  stepped = next.catch(() => {});
  return next;
}

/** The bounds being measured, which Make waits for. */
let measuring: Promise<unknown> = Promise.resolve();

/** Moves the moment to start at word `from` and end at word `to` as one undo step, once the engine measured how long it is
 * then once cut. */
export function setBounds(id: string, from: number, to: number) {
  measuring = Promise.all([measuring, measure(id, { from, to })]);
}

async function measure(id: string, bounds: Bounds) {
  const { from, to } = bounds;
  const epoch = sessionEpoch();
  const newest = () => useReels.getState().trims[id] === bounds;
  // A newer move starts from the words this one shows, so only the last one is kept; another project has other words.
  const dropped = () => !newest() || epoch !== sessionEpoch();
  set((s) => ({ trims: { ...s.trims, [id]: bounds } }));
  try {
    const { startUs, endUs, hook, durationUs } = await result<ReelCandidate>('reelBounds', { id, from, to, epoch });
    if (!dropped()) await update([id], (c) => ({ ...c, from, to, startUs, endUs, hook, durationUs }));
  } catch (e) {
    if (!dropped()) fail(e);
  } finally {
    if (newest()) set(({ trims: { [id]: _, ...trims } }) => ({ trims }));
  }
}

/** Resolves once every change asked for so far is in the project, so what follows builds on it. */
export async function settled() {
  let waited: Promise<unknown>;
  do {
    waited = measuring;
    await waited;
  } while (waited !== measuring);
  await editNext(() => []);
}

/** Makes a project beside the long video of each moment in `ids`; resolves with those made, or with why none were. */
export async function makeReels(ids: string[]): Promise<{ made: string[]; why: string | null }> {
  const epoch = sessionEpoch();
  await settled();
  if (epoch !== sessionEpoch()) return { made: [], why: null };
  const { reelFinish: finish, reelFraming: framing } = useSettings.getState();
  const job = await runJob('makeReels', { ids, finish, framing, epoch });
  if (job.error) return { made: [], why: job.cancelled ? null : (whyNoReels(job.error) ?? message(job.error)) };
  const made: MadeReel[] = job.result.reels;
  set((s) => ({ leftOut: { ...s.leftOut, ...Object.fromEntries(made.map((reel) => [reel.id, leftOut([reel])])) } }));
  loadProjects().catch(() => {});
  return { made: made.map((reel) => reel.id), why: null };
}

/** The reels made of the long video, in the order they play in it. They lie beside its project. */
export function useMadeReels(): Reel[] {
  const source = useReels((s) => s.source);
  const projects = useEngine((s) => s.projects);
  return useMemo(() => {
    const made = (source?.candidates ?? []).filter((c) => c.status === 'made').sort((a, b) => a.startUs - b.startUs);
    const folder = source?.path.replace(/[^/]+$/, '');
    return made.map((c) => {
      const path = `${folder}${c.projectPath?.split('/').pop()}`;
      const now = projects?.find((p) => sameProject(p.path, path));
      return {
        id: c.id,
        path: fileAt(path).exists ? path : null,
        title: now?.name ?? c.title,
        durationUs: now?.durationUs ?? c.durationUs,
        poster: now?.poster ?? null,
      };
    });
  }, [source, projects]);
}

/**
 * Exports the reels as one job, which goes on outside Nuzky, then puts them in Photos and says so, or shares each when
 * saving to Photos is off. The ones finished before a stop or a failure are kept too.
 */
export async function exportReels(reels: { path: string; title: string }[]): Promise<string | null> {
  const toAlbum = useSettings.getState().saveToAlbum;
  if (toAlbum && !(await requestPermissionsAsync(true)).granted) return `Allow Nuzky to add to ${gallery} in Settings, then try again.`;
  const now = Date.now();
  const outs = reels.map((reel, i) => {
    const ownFolder = exportedPath(String(now + i));
    new Directory(fileUri(ownFolder)).create({ intermediates: true });
    return `${ownFolder}/${plainAddress(fileName(reel.title))}.mp4`;
  });
  const id = await startJob('exportReels', {
    reels: reels.map((reel, i) => ({ path: reel.path, out: outs[i] })),
    resolution: useSettings.getState().exportResolution,
  });
  const job = await waitJob(id);
  const finished = outs.filter((out) => fileAt(out).exists).length;
  const without: Without | null = job.result;
  const lacking = without ? withoutText(without, reels.length > 1 ? 'the reels were exported' : 'the reel was exported') : '';
  const credits: string[] = [];
  for (const out of outs) {
    const file = fileAt(out);
    if (!file.exists) continue;
    const beside = fileAt(out.replace(/\.mp4$/, '.credits.txt'));
    if (beside.exists) {
      credits.push(await beside.text());
      beside.delete();
    }
    if (toAlbum) {
      await Asset.create(file.uri);
      file.parentDirectory.delete();
      continue;
    }
    await onScreen();
    if (Platform.OS === 'android') await share(file.contentUri, 'video/mp4');
    else await Share.share({ url: file.uri });
  }
  if (toAlbum && finished > 0) {
    const which = finished < reels.length ? `${finished} of ${counted(reels.length, 'reel')} ` : finished > 1 ? `${finished} reels ` : '';
    onScreen().then(() => say([`Saved ${which}to ${gallery}.`, lacking].filter(Boolean).join(' ')));
  } else if (lacking) say(lacking);
  if (credits.length > 0) offerCredits(credits);
  if (!job.error || job.cancelled) return null;
  return job.error.startsWith('NO_SPACE') ? 'The phone is out of space for this.' : message(job.error);
}
