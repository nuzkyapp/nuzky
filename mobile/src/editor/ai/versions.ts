import { create } from 'zustand';

import type { Look } from '../../../../src/lib/agentTeam';
import { AI_EDITING, WAIT, lookStill, putLook, showLook, useAi } from '../../ai';
import { call, message, sessionEpoch, useEngine } from '../../engine';
import { say } from '../../Messages';

/**
 * Comparing the versions several agents made: the preview plays one of them in place of the project, and another goes on
 * at the same moment. The project stays as it is until one is used.
 */
type VersionsState = {
  /** What is compared; null while nothing is. */
  looks: Look[] | null;
  /** The version the preview plays, and how long it is. */
  shown: number | null;
  /** The version the project has already. */
  used: number | null;
  durationUs: number;
  /** A telling frame of each version by `stillKey`, as a data URL; null for one that could not be drawn. */
  stills: Record<string, string | null>;
  using: boolean;
};

const CLOSED = { looks: null, shown: null, used: null, durationUs: 0, using: false };

export const useVersions = create<VersionsState>(() => ({ ...CLOSED, stills: {} }));

/** Versions are numbered in each project from one. */
export const stillKey = (version: number, epoch = sessionEpoch()) => `${epoch}:${version}`;

/** Why the versions cannot be compared now, or null. */
export const compareBlocked = ({ working, lock }: { working: boolean; lock: string | null }) => (working ? WAIT : lock);

/** The stills being drawn, one after another, as each starts a renderer. */
let drawing: Promise<void> = Promise.resolve();

/** Draws the stills of `looks` that are not drawn yet, while their project stays open. */
export function loadStills(looks: Look[], epoch: string | undefined) {
  drawing = drawing.then(async () => {
    for (const { version } of looks) {
      const key = stillKey(version, epoch);
      if (sessionEpoch() !== epoch) return;
      if (useVersions.getState().stills[key] !== undefined) continue;
      const still = await lookStill(version).catch(() => null);
      useVersions.setState((s) => ({ stills: { ...s.stills, [key]: still } }));
    }
  });
}

/** The version asked for last, so an earlier answer does not take its place. */
let asked = 0;

/** Plays a version in the preview; resolves whether it did. */
export async function showVersion(version: number): Promise<boolean> {
  const mine = ++asked;
  try {
    const durationUs = await showLook(version);
    if (mine !== asked) return false;
    useVersions.setState({ shown: version, durationUs });
    return true;
  } catch (e) {
    say(`That version didn't open. ${message(e)}`);
    return false;
  }
}

/** Compares `looks`, starting with `first`; `used` is the one in the project. */
export async function openVersions(looks: Look[], used: number | null, first = used ?? looks[0].version) {
  const blocked = compareBlocked({
    working: !!useAi.getState().turn,
    lock: useEngine.getState().snapshot?.openRunLabel ? AI_EDITING : null,
  });
  if (blocked) return say(blocked);
  if (useVersions.getState().looks) return;
  loadStills(looks, sessionEpoch());
  if (await showVersion(first)) useVersions.setState({ looks, used });
}

/** Back to the project as it is. */
export function closeVersions() {
  if (!useVersions.getState().looks) return;
  asked++;
  useVersions.setState(CLOSED);
  if (useEngine.getState().transport.playing) call('pause').catch(() => {});
  showLook(null).catch(() => {});
}

/** Puts the version that plays in the project. */
export async function takeVersion() {
  const { looks, shown, using } = useVersions.getState();
  const look = looks?.find((l) => l.version === shown);
  if (!look || using) return;
  useVersions.setState({ using: true });
  try {
    await putLook(look);
    closeVersions();
  } catch (e) {
    useVersions.setState({ using: false });
    say(message(e));
  }
}

// Another project, or an agent at work, shows the project again.
useEngine.subscribe(({ snapshot }, before) => {
  const { looks, using } = useVersions.getState();
  if (!looks || snapshot === before.snapshot) return;
  if (snapshot?.sessionEpoch !== before.snapshot?.sessionEpoch) {
    asked++;
    useVersions.setState(CLOSED);
  } else if (snapshot?.openRunLabel && !using) closeVersions();
});
