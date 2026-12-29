import { useEffect } from 'react';
import { create } from 'zustand';

import { listen } from '../modules/nuzky-engine';
import type { NearbyStatus } from '../../src/lib/types';
import { call, fail, loadProjects, result, useEngine } from './engine';

/** The person's projects on their computer, which the engine keeps the same as here. */
export const useNearby = create<{
  status: NearbyStatus | null;
  posters: Record<string, string>;
  /** The project changed on both devices whose choice waits, by id; the computer's row on Home asks again. */
  later: string | null;
}>(() => ({ status: null, posters: {}, later: null }));

const asked = new Set<string>();

function poster(id: string, hash: string) {
  const key = `${id}:${hash}`;
  if (asked.has(key)) return;
  asked.add(key);
  call<string | null>('nearbyPoster', { id })
    .then((url) => (url ? useNearby.setState((s) => ({ posters: { ...s.posters, [id]: url } })) : asked.delete(key)))
    .catch(() => asked.delete(key));
}

function show(status: NearbyStatus) {
  useNearby.setState({ status });
  status.there.forEach((p) => poster(p.id, p.hash));
  status.clashes.forEach((c) => poster(c.id, `${c.theirs.modifiedMs}`));
}

listen((kind, value) => {
  if (kind === 'nearby') show(value);
  if (kind === 'projectsChanged' && useEngine.getState().projects) loadProjects().catch(() => {});
});

/** Reads how it is, for a screen that shows it. */
export function useNearbyStatus() {
  const status = useNearby((s) => s.status);
  useEffect(() => {
    result<NearbyStatus>('nearbyStatus').then(show).catch(() => {});
  }, []);
  return status;
}

export const computers = (status: NearbyStatus | null) => status?.devices.filter((d) => d.kind === 'computer') ?? [];

/** The computer that is connected, or else the one that was last. */
export function computerOf(status: NearbyStatus | null) {
  const all = computers(status);
  return all.find((d) => d.here) ?? [...all].sort((a, b) => (b.lastMs ?? 0) - (a.lastMs ?? 0))[0];
}

export const setCopying = (on: boolean) => call('nearbyCopy', { on }).catch(fail);
export const bring = (id: string) => call('nearbyBring', { id }).catch(fail);
export const setLimit = (gigabytes: number | null) => call('nearbyLimit', { gigabytes }).catch(fail);
export const keepAccount = () => call('nearbyKeepAccount').catch(fail);
export const choose = (id: string, mine: boolean) => call('nearbyChoose', { id, mine }).catch(fail);
export const editHere = () => result('nearbyEditHere').catch(fail);

/** Whether the computer has the project as it is here, so it can go from the phone alone. */
export const isElsewhere = (path: string) => result<boolean>('nearbyElsewhere', { path }).catch(() => false);

export function timeLeft(seconds: number | null) {
  if (seconds === null) return null;
  if (seconds < 60) return 'under 1 min left';
  const minutes = Math.round(seconds / 60);
  return minutes < 60 ? `${minutes} min left` : `${Math.round(minutes / 60)} h left`;
}
