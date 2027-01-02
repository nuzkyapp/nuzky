import { create } from 'zustand';

import { listen } from '../modules/nuzky-engine';
import type { AccountProvider, AccountStatus, SignInOptions, SyncStatus } from '../../src/lib/types';
import { call, message, result, runJob, useEngine } from './engine';
import { say } from './Messages';

type Account = {
  /** Null until the first check answers. */
  status: AccountStatus | null;
  /** How syncing Your style and caption styles goes; null until the engine says. */
  sync: SyncStatus | null;
  action: 'signingIn' | 'signingOut' | 'page' | null;
  /** The companies it can be signed in with; null until the server answers. */
  options: SignInOptions | null;
};

/** The optional Nuzky account. The engine keeps the tokens; this knows only who is signed in. */
export const useAccount = create<Account>(() => ({ status: null, sync: null, action: null, options: null }));

const set = useAccount.setState;

/** Counts what changes who is signed in, so a check that was on the way meanwhile does not bring the old answer back. */
let changes = 0;
let checking: Promise<void> | null = null;

/** Reads who is signed in; with `renew` the sign-in is renewed first when it is about to expire, and then synced. */
export function checkAccount(renew = false) {
  checking ??= check(renew).finally(() => (checking = null));
  return checking;
}

async function check(renew: boolean) {
  const since = changes;
  const [status, sync] = await Promise.all([result<AccountStatus>('accountStatus', { renew }), call<SyncStatus>('syncStatus')]);
  if (since === changes) set({ status, sync });
}

const change = (status: AccountStatus) => {
  changes++;
  set({ status });
};

/**
 * Signs in on Nuzky's page inside the app, or creates an account there; resolves with why it did not work, or null. The
 * page itself stays signed in after a sign-out, so once somebody signed in here it is told to ask who does now.
 */
export async function signIn(provider: AccountProvider): Promise<string | null> {
  const { action, status } = useAccount.getState();
  if (action) return null;
  set({ action: 'signingIn' });
  try {
    const job = await runJob('accountSignIn', { provider, anotherAccount: status?.state === 'signedOut' && status.email !== null });
    if (job.error) return job.cancelled || job.error.startsWith('CANCELLED') ? null : message(job.error);
    change(job.result);
    return null;
  } catch (e) {
    return message(e);
  } finally {
    set({ action: null });
  }
}

/** Signs in with the code a computer shows; resolves with why it did not work, or null. */
export async function signInWithCode(code: string): Promise<string | null> {
  if (useAccount.getState().action) return null;
  set({ action: 'signingIn' });
  try {
    change(await result<AccountStatus>('accountSignInWithCode', { code }));
    return null;
  } catch (e) {
    return message(e);
  } finally {
    set({ action: null });
  }
}

let asking = false;

/** Asks once which companies the server signs in with; without an answer they are left out. */
export async function loadOptions() {
  if (asking || useAccount.getState().options) return;
  asking = true;
  try {
    set({ options: await result<SignInOptions>('accountOptions') });
  } catch {
    // The next time the buttons show asks again.
  } finally {
    asking = false;
  }
}

/** Opens the account's page inside the app, where the user changes the password or, further down, deletes the account. */
export async function openAccountPage(part?: '#delete') {
  if (useAccount.getState().action) return;
  set({ action: 'page' });
  try {
    change(await result<AccountStatus>('accountPage', { part }));
  } catch (e) {
    useEngine.setState({ error: message(e) });
  } finally {
    set({ action: null });
  }
}

export async function signOut() {
  if (useAccount.getState().action) return;
  set({ action: 'signingOut' });
  try {
    change(await result<AccountStatus>('accountSignOut'));
  } catch (e) {
    useEngine.setState({ error: message(e) });
  } finally {
    set({ action: null });
  }
}

export function syncNow() {
  set((s) => ({ sync: { syncedMs: null, error: null, ...s.sync, syncing: true } }));
  call('syncNow').catch((e) => useEngine.setState({ error: message(e) }));
}

/** Puts an earlier version back and offers to undo it; `seen` stands for what the preview compared it with. */
export async function restoreVersion(kind: string, revision: number, seen: string, done: string) {
  const number = await result<number>('syncRestore', { kind, revision, seen });
  const undo = () => {
    result('syncUndoRestore', { number }).catch((e) => useEngine.setState({ error: message(e) }));
  };
  say(done, { label: 'Undo', run: undo });
}

listen((kind, value) => {
  if (kind === 'sync') {
    set({ sync: value });
    const { status } = useAccount.getState();
    if (value.syncing || status?.state !== 'signedIn') return;
    const ended = value.syncedMs === null && !value.error;
    const pictureMayHaveCome = !status.picture;
    if (ended || pictureMayHaveCome) checkAccount().catch(() => {});
  }
});
