import { useEffect } from 'react';
import { create } from 'zustand';

import { formatDuration } from '../../src/lib/time';
import { DEFAULT_CUT_LEVEL, count, removablePauses, retakeParts, sameView } from '../../src/lib/transcript';
import type { ChapterList } from '../../src/lib/types';
import { acceptSnapshot, result, call, message, seek, sessionEpoch, useEngine } from './engine';
import { useSettings } from './settings';
import type { CutLevel, Snapshot, TranscriptView } from './types';

/** The step from Natural (1) to Aggressive (5) the creator chose for every personal project, on the phone or the
 * computer, or for this one of a team, or the one the style suggests; null until read. One they chose paces the AI's cuts too. */
export const useCutLevel = create<{ level: number | null; chosen: boolean }>(() => ({ level: null, chosen: false }));

/** Counts moves to another step, so an answer read before one does not undo it. */
let moves = 0;

async function loadCutLevel() {
  const at = moves;
  const read = await call<CutLevel>('cutLevel').then(
    (c) => ({ level: c.level, chosen: c.source === 'chosen' }),
    () => ({ level: useCutLevel.getState().level ?? DEFAULT_CUT_LEVEL, chosen: useCutLevel.getState().chosen }),
  );
  if (at === moves) useCutLevel.setState(read);
  return read.level;
}

export function setCutLevel(level: number) {
  moves++;
  const { chosen } = useCutLevel.getState();
  useCutLevel.setState({ level, chosen: true });
  call('setCutLevel', { level, epoch: sessionEpoch() }).catch((e) => {
    useCutLevel.setState({ chosen });
    useEngine.setState({ error: message(e) });
  });
}

/** The transcript now, for a tool that needs its words or pauses once. */
export const readTranscript = async () =>
  result<TranscriptView>('transcript', { level: await loadCutLevel(), speed: useSettings.getState().pauseSpeed, epoch: sessionEpoch() });

/** What a reading is for; `at` names the state of the project and the settings it shows. */
type Asked = { at: string; epoch: string; level: number; speed: number | null };
type Shown = { at: string; epoch: string | null; view: TranscriptView | null; error: string | null };

const useShown = create<Shown>(() => ({ at: '', epoch: null, view: null, error: null }));

let next: Asked | null = null;
/** The `at` of the reading that runs. */
let reading: string | null = null;

/** Reads the transcript for `asked`, one reading at a time: of those asked for meanwhile only the last one follows.
 * Screens over each other ask for the same one, which is read once. */
async function read(asked: Asked) {
  const shown = useShown.getState();
  if (asked.at === (next?.at ?? reading ?? (shown.view ? shown.at : null))) return;
  next = asked;
  if (reading) return;
  while (next) {
    const { at, epoch, level, speed }: Asked = next;
    next = null;
    reading = at;
    const answer = await result<TranscriptView>('transcript', { level, speed, epoch }).then(
      (view) => ({ view, error: null }),
      (e) => ({ view: null, error: message(e) }),
    );
    if (epoch !== sessionEpoch()) continue;
    useShown.setState((s) => {
      const same = answer.view && s.epoch === epoch && s.view && sameView(s.view, answer.view);
      return { ...answer, at, epoch, view: same ? s.view : answer.view };
    });
  }
  reading = null;
}

/**
 * The timeline's speech, read again after every edit, recognition and change of how cuts are made; `stale` until that
 * reading ends.
 */
export function useTranscript() {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const revision = useEngine((s) => s.snapshot?.revision);
  const running = useEngine((s) => !!s.snapshot?.openRunLabel);
  const heard = useEngine((s) => s.heard);
  const level = useCutLevel((s) => s.level);
  const speed = useSettings((s) => s.pauseSpeed);
  const shown = useShown();
  const at = `${epoch} ${revision} ${heard} ${level} ${speed}`;
  useEffect(() => {
    loadCutLevel();
  }, [running]);
  useEffect(() => {
    if (epoch && level !== null) read({ at, epoch, level, speed });
  }, [at, epoch, level, speed]);
  const ours = shown.epoch === epoch;
  return { view: ours ? shown.view : null, error: ours ? shown.error : null, stale: shown.at !== at };
}

type Edited = { snapshot: Snapshot; startUs: number; removedUs: number };

/** Runs an edit made from a view as one undo step; what it changed shows unless another project opened meanwhile. */
async function apply<T extends { snapshot: Snapshot }>(method: string, args: object) {
  const epoch = sessionEpoch();
  const done = await call<T>(method, { ...args, epoch });
  if (epoch === sessionEpoch()) acceptSnapshot(done.snapshot);
  return done;
}

/** `apply` for a cut, which moves the playhead to where it starts. */
async function change<T extends Edited>(method: string, args: object) {
  const done = await apply<T>(method, args);
  if (done.snapshot.sessionEpoch === sessionEpoch()) seek(done.startUs);
  return done;
}

/** Cuts the words `delete` with the `hesitations` after the words named. */
export const cutWords = (view: TranscriptView, range: [number, number], hesitations: number[]) =>
  change<Edited>('cutWords', { key: view.key, level: view.level, delete: [range], hesitations });

/** Cuts pauses, hesitations and pauses already sped up, by their place in the view. */
export const cutPauses = (view: TranscriptView, only: number[], hesitations: number[], sped: number[]) =>
  change<Edited>('removePauses', { key: view.key, level: view.level, only, hesitations, sped });

/** Cuts every pause of the view, or plays them faster when it says so; resolves to what that did. */
export async function removePauses(view: TranscriptView) {
  const speed = view.pauseSpeed ?? null;
  const done = await change<Edited>('removePauses', { key: view.key, level: view.level, only: null, speed });
  const pauses = count(removablePauses(view).count, 'pause');
  const length = formatDuration(done.removedUs);
  return speed ? `Sped up ${pauses} ${speed}x (${length} shorter)` : `Removed ${pauses} (${length})`;
}

/** Cuts every retake, filler word, hesitation and pause of the view as one undo step; resolves to what that did. */
export async function removeRetakes(view: TranscriptView) {
  const done = await change<Edited>('removeRetakes', { key: view.key, level: view.level, speed: view.pauseSpeed ?? null });
  return `${retakeParts(view, removablePauses(view).count) ?? 'Removed pauses'} (${formatDuration(done.removedUs)})`;
}

/** Keeps take `take` of the view's take group `group` and cuts the others; resolves to what that did. */
export async function chooseTake(view: TranscriptView, group: number, take: number) {
  const done = await change<Edited & { restoredUs: number }>('chooseTake', {
    key: view.takesKey,
    group,
    take,
    level: view.level,
    speed: view.pauseSpeed ?? null,
  });
  const takes = view.takes[group].takes.length;
  const gone = done.removedUs - done.restoredUs;
  const length = `${formatDuration(Math.abs(gone))} ${gone >= 0 ? 'shorter' : 'longer'}`;
  return `Kept take ${take + 1} of ${takes}, cut the other${takes === 2 ? '' : 's'} (${length})`;
}

/** Corrects how word `i` reads, in the transcript and in the captions that show it, as one undo step. */
export async function correctWord(view: TranscriptView, i: number, text: string) {
  const expected = view.words[i].text;
  const done = await apply<{ snapshot: Snapshot; captions: number }>('correctWords', { key: view.key, i, text, expected });
  const captions = done.captions > 0 ? `, also in ${done.captions === 1 ? 'its caption' : `${done.captions} captions`}` : '';
  return `Corrected “${expected}” to “${text}”${captions}`;
}

const useChaptersShown = create<{ epoch: string | null; list: ChapterList | null }>(() => ({ epoch: null, list: null }));

/** What the last question about chapters was for: an older one that ends later is dropped. */
let chaptersAsked = '';

/** The project's chapters where the video plays them now, asked again after every edit and recognition; null without. */
export function useChapterList(): ChapterList | null {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const revision = useEngine((s) => s.snapshot?.revision);
  const heard = useEngine((s) => s.heard);
  const has = useEngine((s) => !!s.snapshot?.project.chapters?.length);
  const shown = useChaptersShown();
  useEffect(() => {
    const at = `${epoch} ${revision} ${heard}`;
    if (!epoch || !has || chaptersAsked === at) return;
    chaptersAsked = at;
    result<ChapterList>('chapters').then(
      (list) => chaptersAsked === at && useChaptersShown.setState({ epoch, list }),
      (e) => epoch === sessionEpoch() && useEngine.setState({ error: message(e) }),
    );
  }, [epoch, revision, heard, has]);
  return has && shown.epoch === epoch ? shown.list : null;
}
