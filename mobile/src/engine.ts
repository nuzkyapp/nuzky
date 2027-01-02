import { shownText } from '../../src/lib/timelineViews';
import { Paths } from 'expo-file-system';
import { Alert, Platform } from 'react-native';
import { create } from 'zustand';

import { call, listen } from '../modules/nuzky-engine';
import { setLimits } from '../../src/lib/limits';
import type { Limits, MicLevel } from '../../src/lib/types';
import { plain, startedAnew } from './errors';
import { drawNextMoveIn } from './settings';
import type { Collection, HomeProject, Job, Snapshot } from './types';
import { endText, lower, noPersonText, projectWork, stoppedOutside } from './work';

export { call, Preview } from '../modules/nuzky-engine';

/** The path of a file the system names by a URI, and the URI of a path, whatever characters its name has. */
export const localPath = (uri: string) => decodeURIComponent(uri.replace(/^file:\/\//, ''));
export const fileUri = (path: string) => encodeURI(`file://${path}`).replace(/[?#]/g, encodeURIComponent);
export const dataDir = () => localPath(Paths.document.uri) + 'nuzky';
export const cacheDir = () => localPath(Paths.cache.uri) + 'nuzky';

/** The message an error shows a person, in plain words instead of the engine's codes. */
export const message = (error: unknown) => plain(String(error instanceof Error ? error.message : error));

/** What the history of the Nuzky account calls this phone. iOS tells an app no more of its name. */
const phoneName = () => (Platform.OS === 'android' ? Platform.constants.Model : 'iPhone');

const NOT_SAVED = 'Nuzky could not save this project. Free up space on the phone, then edit again: every edit tries to save.';

type Transport = {
  tUs: number;
  playing: boolean;
  /** Where playing last started or stopped; the last frame drawn before it stops may be a little earlier. */
  turnedUs: number;
};

export type Offer = { label: string; run: () => void };

type EngineState = {
  ready: boolean;
  version: string;
  error: string | null;
  /** What happened, or why something cannot happen now, when nothing failed. */
  info: string | null;
  /** What can be done about `info`, such as Undo. */
  offer: Offer | null;
  /** `info` stays until it is closed. */
  infoStays: boolean;
  snapshot: Snapshot | null;
  transport: Transport;
  scrubbing: boolean;
  saved: boolean;
  /** The last write of the project failed; the next edit tries again. */
  saveFailed: boolean;
  jobs: Record<string, Job>;
  /** Counts what changes the transcript without an edit: words recognised and sound prepared. */
  heard: number;
  /** Every project, the one opened or changed last first; `null` until the first list came. */
  projects: HomeProject[] | null;
  collections: Collection[];
  /** Why the projects could not be listed, until a list comes. */
  listError: string | null;
  /** The Nuzky before this one ended while the user was in it, and nobody was asked to report it yet. */
  crashed: boolean;
  /** The export iOS stopped in the background. */
  expired: string | null;
  /** What the preview last failed with, cleared when it draws again. */
  previewError: string | null;
  /** The effects the preview draws without now, by name. */
  skipped: string[];
};

export const useEngine = create<EngineState>(() => ({
  ready: false,
  version: '',
  error: null,
  info: null,
  offer: null,
  infoStays: false,
  snapshot: null,
  transport: { tUs: 0, playing: false, turnedUs: 0 },
  scrubbing: false,
  saved: true,
  saveFailed: false,
  jobs: {},
  heard: 0,
  projects: null,
  collections: [],
  listError: null,
  crashed: false,
  expired: null,
  previewError: null,
  skipped: [],
}));

/** What the open microphone hears, 20 times a second, in a store of its own, and how often it went away. */
export const useMic = create<{ level: MicLevel | null; lost: number }>(() => ({ level: null, lost: 0 }));

/** The state without an open project. */
const NO_PROJECT = { snapshot: null, transport: { tUs: 0, playing: false, turnedUs: 0 }, saveFailed: false, previewError: null, skipped: [] };

const set = useEngine.setState;
/** The export screen says itself why one of these stopped. */
const EXPORTS = new Set(['export', 'exportSound', 'timelineFile']);

/** How near a frame is to the playhead to count as the one there. */
const AT_PLAYHEAD_US = 100_000;
const HELD_MS = 1000;
let held: { tUs: number; until: number } | null = null;

/** Keeps the playhead where it is until the preview, which showed another moment meanwhile, is back at it. */
export function holdPlayhead() {
  held = { tUs: useEngine.getState().transport.tUs, until: Date.now() + HELD_MS };
}

function drawn(tUs: number) {
  if (useEngine.getState().scrubbing) return;
  if (held && Math.abs(tUs - held.tUs) > AT_PLAYHEAD_US && Date.now() < held.until) return;
  held = null;
  set((s) => ({ transport: { ...s.transport, tUs } }));
}

/** Starts the engine once and routes its events into the store. */
export async function startEngine() {
  if (useEngine.getState().ready) return;
  listen((kind, value) => {
    if (kind === 'frame') drawn(value.tUs);
    else if (kind === 'transport') set((s) => ({ transport: { ...s.transport, playing: value.playing, turnedUs: value.tUs } }));
    else if (kind === 'project') acceptSnapshot(value);
    else if (kind === 'saved')
      set((s) =>
        value.error
          ? { saved: false, saveFailed: true, error: NOT_SAVED }
          : {
              saveFailed: false,
              saved: (s.snapshot?.revision ?? 0) <= value.revision,
              error: s.error === NOT_SAVED ? null : s.error,
            },
      );
    else if (kind === 'micLevel') useMic.setState({ level: value });
    else if (kind === 'micLost') useMic.setState((s) => ({ lost: s.lost + 1 }));
    else if (kind === 'error') set({ error: message(value.message) });
    else if (kind === 'transcripts') set((s) => ({ heard: s.heard + 1 }));
    else if (kind === 'previewError') {
      const said = value.message ? message(value.message) : null;
      set((s) => (said ? { error: said, previewError: said } : { previewError: null, error: s.error === s.previewError ? null : s.error }));
    } else if (kind === 'effectsSkipped') set({ skipped: value.names });
    else if (kind === 'backgroundExpired')
      set((s) => {
        const job = s.jobs[value.id];
        const said = job?.label && !EXPORTS.has(job.kind) ? { info: stoppedOutside(job), offer: null, infoStays: false } : {};
        return { expired: value.id, ...said };
      });
    else if (kind === 'staysOpen') set((s) => ({ jobs: { ...s.jobs, [value.id]: { ...s.jobs[value.id], staysOpen: true } } }));
    else if (kind === 'hot') set({ info: 'The phone is hot, so Nuzky works slower until it cools down.', offer: null, infoStays: false });
    else if (kind === 'closed') set((s) => (s.snapshot?.sessionEpoch === value.epoch ? NO_PROJECT : {}));
    else if (kind === 'setAside') tellSetAside();
    else if (kind === 'signInClosed') {
      const job = latestJob('signIn')(useEngine.getState());
      if (job && !job.done) call('cancel', { id: job.id }).catch(() => {});
    } else if (kind === 'job') {
      set((s) => {
        const ended = value.done ? { revision: s.snapshot?.revision } : null;
        return { jobs: { ...s.jobs, [value.id]: { ...s.jobs[value.id], ...value, ...ended } } };
      });
      if (value.done) {
        const { jobs, projects } = useEngine.getState();
        const failed = endText(jobs[value.id]);
        if (failed) set({ error: failed });
        const nobody = noPersonText(jobs[value.id]);
        if (nobody) set({ info: nobody, offer: null, infoStays: false });
        if ((value.kind === 'posters' && value.result?.drawn) || (jobs[value.id].lasting && projects)) loadProjects().catch(() => {});
        if (value.kind === 'audio' && !value.error) set((s) => ({ heard: s.heard + 1 }));
      }
    }
  });
  const { version, limits } = await call<{ version: string; limits: Limits }>('setup', {
    dataDir: dataDir(),
    cacheDir: cacheDir(),
    phone: phoneName(),
  });
  setLimits(limits);
  set({ ready: true, version });
  tellSetAside();
  await call<boolean>('closedUnexpectedly')
    .then((crashed) => crashed && set({ crashed }))
    .catch(() => {});
  setTimeout(() => result('tidy').catch(() => {}), TIDY_AFTER_MS);
}

/** Deleting what is no longer needed reads every project, so it waits until the app has started. */
const TIDY_AFTER_MS = 8000;

/** Tells which settings could not be read, so they start anew; the log names the files kept aside. */
function tellSetAside() {
  call<string[]>('settingsSetAside')
    .then((said) => said.length > 0 && set({ info: said.map(startedAnew).join(' '), offer: null, infoStays: true }))
    .catch(() => {});
}

/** Whether `snapshot` is of the project that is open now, not of one closed while its answer was on the way. */
export const isOpen = (snapshot: Snapshot) => useEngine.getState().snapshot?.sessionEpoch === snapshot.sessionEpoch;

export function acceptSnapshot(snapshot: Snapshot) {
  const current = useEngine.getState().snapshot;
  if (current && current.sessionEpoch === snapshot.sessionEpoch && current.revision > snapshot.revision) return;
  if (current?.sessionEpoch !== snapshot.sessionEpoch) forgetRecognition();
  set({ snapshot: keepingEqual(current, snapshot), saved: snapshot.saved ?? false });
}

function keepingEqual(current: Snapshot | null, next: Snapshot): Snapshot {
  if (current?.sessionEpoch !== next.sessionEpoch || current.revision !== next.revision) return next;
  const { project, timelines } = current;
  const missing = current.missing.join() === next.missing.join() ? current.missing : next.missing;
  return { ...next, project, timelines, missing };
}

/** Lets go of how recognition ended, so another project does not show why it failed in this one. */
const forgetRecognition = () =>
  set((s) => ({
    jobs: Object.fromEntries(Object.entries(s.jobs).filter(([, job]) => !job.done || !['captions', 'transcribe'].includes(job.kind))),
  }));

/** Starts a job and resolves when it ends, with its last state. */
export async function runJob(method: string, args: object = {}): Promise<Job> {
  return waitJob(await startJob(method, args));
}

/** Runs a job and resolves with its result; throws why it failed. Nothing else follows it, so the store forgets it.
 * `started` gets its id, for a caller that may stop it. */
export async function result<T = void>(method: string, args: object = {}, started?: (id: string) => void): Promise<T> {
  const job = await startJob(method, args);
  started?.(job);
  const { id, error, result } = await waitJob(job);
  set((s) => ({ jobs: Object.fromEntries(Object.entries(s.jobs).filter(([other]) => other !== id)) }));
  if (error) throw new Error(error);
  return result;
}

export const sessionEpoch = () => useEngine.getState().snapshot?.sessionEpoch;

/** Shows the person why something went wrong. */
export const fail = (e: unknown) => set({ error: message(e) });

/** The playhead's moment, for an edit made there. */
export const playhead = () => Math.round(useEngine.getState().transport.tUs);

/** Moves the playhead. */
export function seek(tUs: number) {
  set((s) => ({ transport: { ...s.transport, tUs } }));
  call('seek', { tUs }).catch(() => {});
}

/** Pauses for a move of the playhead. It counts as paused at once, so a jump to the end does not pass for a video that
 * played to its end. */
export function pauseToMove() {
  if (!useEngine.getState().transport.playing) return;
  set((s) => ({ transport: { ...s.transport, playing: false } }));
  call('pause').catch(() => {});
}

/** A job the engine already started, until it ends. */
export function waitJob(id: string): Promise<Job> {
  return new Promise((resolve) => {
    const check = () => {
      const job = useEngine.getState().jobs[id];
      if (job?.done) resolve(job);
      return !!job?.done;
    };
    if (check()) return;
    const unsubscribe = useEngine.subscribe(() => check() && unsubscribe());
  });
}

/** Takes the snapshot a job ended with, unless its project is not the open one any more; answers whether it did. */
export function acceptLate(snapshot: Snapshot) {
  const mine = useEngine.getState().snapshot?.sessionEpoch === snapshot.sessionEpoch;
  if (mine) acceptSnapshot(snapshot);
  return mine;
}

/** A job's kind is the start of its id, as the engine names it: `export:…`, `thumbs:…`. */
const jobKind = (id: string) => id.split(':')[0];

export async function startJob(method: string, args: object = {}): Promise<string> {
  const id = await call<string>(method, args);
  set((s) => ({ jobs: { ...s.jobs, [id]: s.jobs[id] ?? { id, kind: jobKind(id) } } }));
  return id;
}

export const latestJob = (kind: string) => (s: EngineState) =>
  Object.values(s.jobs)
    .filter((job) => job.kind === kind)
    .at(-1) ?? null;

let noticed = false;

export async function loadProjects() {
  try {
    const { projects, collections, notice } = await call<{
      projects: HomeProject[];
      collections: Collection[];
      notice: string | null;
    }>('projects');
    set({ projects, collections, listError: null });
    if (notice && !noticed) {
      noticed = true;
      set({ info: notice, offer: null, infoStays: true });
    }
  } catch (e) {
    set({ listError: message(e) });
    throw e;
  }
}

/** Stops a job as the user asked; its end says it stopped. */
export const stopWork = (job: Job) => call('cancel', { id: job.id }).catch((e) => set({ error: message(e) }));

/** The session whose work the user agreed to end, so one answer is enough to leave it. */
let agreed: string | null = null;

/** Asks once before another project ends the work on the open one. When the user lets it go on it throws an error without
 * a message: they know why nothing opened. */
export async function leaveWork() {
  const { snapshot, jobs } = useEngine.getState();
  const work = projectWork({ jobs });
  if (!work || !snapshot || agreed === snapshot.sessionEpoch) return;
  const stop = await new Promise<boolean>((resolve) =>
    Alert.alert(
      `Stop ${lower(work.label ?? 'the work')} in ${snapshot.project.name}?`,
      'Nuzky works on one project at a time. Opening another one ends this.',
      [
        { text: 'Keep going', style: 'cancel', onPress: () => resolve(false) },
        { text: 'Stop and open', style: 'destructive', onPress: () => resolve(true) },
      ],
      { cancelable: true, onDismiss: () => resolve(false) },
    ),
  );
  if (!stop) throw new Error('');
  agreed = snapshot.sessionEpoch;
}

/** Whether two paths name one project. All of them are in one folder, which the system writes in more than one way. */
export const sameProject = (a: string | undefined, b: string | undefined) => !!a && a.split('/').pop() === b?.split('/').pop();

/** What the preview of the project before failed with says nothing about the next one. */
const forgetPreviewError = () =>
  set((s) => (s.previewError ? { previewError: null, error: s.error === s.previewError ? null : s.error } : {}));

/** Opens a project in place of the open one, asking first when that one's work would end; the open one stays as it is,
 * with its work. */
export async function openProject(path: string) {
  if (!sameProject(useEngine.getState().snapshot?.path, path)) await leaveWork();
  forgetPreviewError();
  // The computer's last edits come first, when it has the project open.
  await result('nearbyOpening', { path }).catch(() => {});
  acceptSnapshot(await call<Snapshot>('open', { path }));
}

/** `inTeam` is the team it belongs to, with the account that is in it (`inShownTeam`). */
export async function createProject(media: string[], format: string, inTeam: { account: string; team: string } | null = null) {
  await leaveWork();
  forgetPreviewError();
  const snapshot = await call<Snapshot>('create', { media, format, ...inTeam });
  drawNextMoveIn(snapshot.path);
  acceptSnapshot(snapshot);
  return snapshot;
}

/** Closes the open project; with `wait` only once nothing holds its file any more. */
export async function closeProject(wait = false) {
  await call('close', { wait });
  call('nearbyClosed').catch(() => {});
  set((s) => ({ ...NO_PROJECT, error: s.error === NOT_SAVED || s.error === s.previewError ? null : s.error }));
}

/**
 * Applies edits as one undo step, or into the step before when it had the same `key`; the project of another open
 * session is refused by the engine. Resolves to the snapshot, whose `select` names the clips the edit made.
 */
export async function edit(cmds: object[], key?: string) {
  const epoch = useEngine.getState().snapshot?.sessionEpoch;
  const snapshot = await call<Snapshot>('edit', { cmds, epoch, key });
  if (isOpen(snapshot)) acceptSnapshot(snapshot);
  return snapshot;
}

/** Shows another timeline of the project, from its start; no step to undo. */
export async function openTimeline(timelineId: string) {
  const snapshot = await call<Snapshot>('openTimeline', { timelineId, epoch: useEngine.getState().snapshot?.sessionEpoch });
  if (isOpen(snapshot)) acceptSnapshot(snapshot);
}

/** Answers an AI edit that did not finish before Nuzky closed: keep what it changed, or go back to before it. */
export async function resolveRecovery(restore: boolean) {
  acceptSnapshot(await call<Snapshot>('resolveRecovery', { restore, epoch: useEngine.getState().snapshot?.sessionEpoch }));
}

/** A step of the history as Undo names it: "Split", or the request of a whole AI run. */
export type Step = { label: string; ai: boolean; /** What it did to timelines other than the open one, in words. */ elsewhere?: string | null };

async function step(method: 'undo' | 'redo') {
  const snapshot = await call<Snapshot & { step: Step | null }>(method, { epoch: useEngine.getState().snapshot?.sessionEpoch });
  if (!isOpen(snapshot)) return null;
  acceptSnapshot(snapshot);
  return snapshot.step && { ...snapshot.step, elsewhere: shownText(snapshot.shown) };
}

/** Takes the newest step back; resolves with what it was. */
export const undo = () => step('undo');

/** Makes the step taken back last again; resolves with what it was. */
export const redo = () => step('redo');
