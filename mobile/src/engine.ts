import { Paths } from 'expo-file-system';
import { create } from 'zustand';

import { call, listen } from '../modules/nuzky-engine';
import type { MicLevel } from '../../src/lib/types';
import type { Job, ProjectSummary, Snapshot } from './types';

export { call, Preview } from '../modules/nuzky-engine';

export const localPath = (uri: string) => decodeURI(uri.replace(/^file:\/\//, ''));
export const dataDir = () => localPath(Paths.document.uri) + 'nuzky';
export const cacheDir = () => localPath(Paths.cache.uri) + 'nuzky';

/** The message an error shows a person: without the code the engine puts in front of it. */
export const message = (error: unknown) => String(error instanceof Error ? error.message : error).replace(/^[A-Z_]{4,}: /, '');

const NOT_SAVED = 'Nuzky could not save this project. Free up space on the phone, then edit again: every edit tries to save.';

type Transport = { tUs: number; playing: boolean };

type EngineState = {
  ready: boolean;
  version: string;
  error: string | null;
  /** What happened, or why something cannot happen now, when nothing failed. */
  info: string | null;
  snapshot: Snapshot | null;
  transport: Transport;
  scrubbing: boolean;
  saved: boolean;
  /** The last write of the project failed; the next edit tries again. */
  saveFailed: boolean;
  jobs: Record<string, Job>;
  projects: ProjectSummary[] | null;
  /** The export iOS stopped in the background. */
  expired: string | null;
  /** What the preview last failed with, cleared when it draws again. */
  previewError: string | null;
};

export const useEngine = create<EngineState>(() => ({
  ready: false,
  version: '',
  error: null,
  info: null,
  snapshot: null,
  transport: { tUs: 0, playing: false },
  scrubbing: false,
  saved: true,
  saveFailed: false,
  jobs: {},
  projects: null,
  expired: null,
  previewError: null,
}));

/** What the open microphone hears, 20 times a second, in a store of its own, and how often it went away. */
export const useMic = create<{ level: MicLevel | null; lost: number }>(() => ({ level: null, lost: 0 }));

const set = useEngine.setState;
const waiting = new Map<string, (job: Job) => void>();

/** Starts the engine once and routes its events into the store. */
export async function startEngine() {
  if (useEngine.getState().ready) return;
  listen((kind, value) => {
    if (kind === 'frame' && !useEngine.getState().scrubbing) set((s) => ({ transport: { ...s.transport, tUs: value.tUs } }));
    else if (kind === 'transport') set((s) => ({ transport: { ...s.transport, playing: value.playing } }));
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
    else if (kind === 'previewError') {
      const said = value.message ? message(value.message) : null;
      set((s) => (said ? { error: said, previewError: said } : { previewError: null, error: s.error === s.previewError ? null : s.error }));
    } else if (kind === 'backgroundExpired') set({ expired: value.id });
    else if (kind === 'job') {
      set((s) => ({ jobs: { ...s.jobs, [value.id]: { ...s.jobs[value.id], ...value } } }));
      if (value.done) {
        if (value.kind === 'posters' && value.result?.drawn) loadProjects().catch(() => {});
        waiting.get(value.id)?.(useEngine.getState().jobs[value.id]);
        waiting.delete(value.id);
      }
    }
  });
  const { version } = await call<{ version: string }>('setup', { dataDir: dataDir(), cacheDir: cacheDir() });
  set({ ready: true, version });
}

export function acceptSnapshot(snapshot: Snapshot) {
  const current = useEngine.getState().snapshot;
  if (current && current.sessionEpoch === snapshot.sessionEpoch && current.revision > snapshot.revision) return;
  set({ snapshot, saved: snapshot.saved ?? false });
}

/** Starts a job and resolves when it ends, with its last state. */
export async function runJob(method: string, args: object = {}): Promise<Job> {
  const id = await startJob(method, args);
  const job = useEngine.getState().jobs[id];
  return job.done ? job : new Promise((resolve) => waiting.set(id, resolve));
}

/** Runs a job for its answer alone, which the store of jobs then lets go of. */
export async function ask<T>(method: string, args: object = {}): Promise<T> {
  const { id, error, result } = await runJob(method, args);
  set((s) => ({ jobs: Object.fromEntries(Object.entries(s.jobs).filter(([other]) => other !== id)) }));
  if (error) throw new Error(error);
  return result;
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

/** A job's kind is the start of its id, as the engine names it: `export:…`, `still:…`. */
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

export async function loadProjects() {
  set({ projects: await call<ProjectSummary[]>('projects') });
}

export async function openProject(path: string) {
  acceptSnapshot(await call<Snapshot>('open', { path }));
}

export async function createProject(media: string[], format: string) {
  const snapshot = await call<Snapshot>('create', { media, format });
  acceptSnapshot(snapshot);
  return snapshot;
}

export async function closeProject() {
  await call('close');
  set((s) => ({
    snapshot: null,
    transport: { tUs: 0, playing: false },
    saveFailed: false,
    error: s.error === NOT_SAVED ? null : s.error,
  }));
}

/**
 * Applies edits as one undo step, or into the step before when it had the same `key`; the project of another open
 * session is refused by the engine. Resolves to the snapshot, whose `select` names the clips the edit made.
 */
export async function edit(cmds: object[], key?: string) {
  const epoch = useEngine.getState().snapshot?.sessionEpoch;
  const snapshot = await call<Snapshot>('edit', { cmds, epoch, key });
  acceptSnapshot(snapshot);
  return snapshot;
}

/** Answers an AI edit that did not finish before Nuzky closed: keep what it changed, or go back to before it. */
export async function resolveRecovery(restore: boolean) {
  acceptSnapshot(await call<Snapshot>('resolveRecovery', { restore, epoch: useEngine.getState().snapshot?.sessionEpoch }));
}

export async function undo() {
  acceptSnapshot(await call<Snapshot>('undo', { epoch: useEngine.getState().snapshot?.sessionEpoch }));
}

export async function redo() {
  acceptSnapshot(await call<Snapshot>('redo', { epoch: useEngine.getState().snapshot?.sessionEpoch }));
}

/** Calls one of the tools the AI agents use, for actions the editor shares with them. */
export function tool<T = unknown>(name: string, args: object = {}) {
  return call<T>('tool', { name, args });
}
