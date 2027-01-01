import { router } from 'expo-router';
import { create } from 'zustand';

import { aiNews, learnedNews, learnedText } from '../../src/lib/styleText';
import type { StyleAction, StylePairResult, StyleView } from '../../src/lib/types';
import { listen } from '../modules/nuzky-engine';
import { providerOf } from './ai';
import { fail, message, result, startJob, useEngine, waitJob } from './engine';
import { say } from './Messages';
import { allowModel, letGo, type Picked } from './picked';
import { useSettings } from './settings';
import { speechArgs } from './speech';
import { inShownTeam } from './teams';
import type { Job } from './types';

export type { StyleView };

/** A recording and the finished video cut from it, as they are picked. */
export type Pair = { recording: Picked | null; cut: Picked | null };

/** Learning from the pairs: its job once it started, how each pair ended, in order, and how all of it did. */
export type Learning = { jobId: string | null; results: (StylePairResult | null)[]; ended: 'done' | 'failed' | null; error: string | null };

/** What the learning screen learns from: recordings with their finished videos, or a finished video the user likes. */
export type LearnTab = 'videos' | 'liked';

type StyleState = {
  /** The creator's style as the engine keeps it, the same EDIT.md the desktop and agents read; null until read. */
  view: StyleView | null;
  /** Why it could not be read. */
  error: string | null;
  /** A change is on its way. */
  busy: boolean;
  tab: LearnTab;
  pairs: Pair[];
  learning: Learning | null;
  /** Counts the presses of Review, each of which shows Your style from its top, where the suggestions are. */
  reviews: number;
};

export const MAX_PAIRS = 3;
const NO_PAIR: Pair = { recording: null, cut: null };

export const useStyle = create<StyleState>(() => ({
  view: null,
  error: null,
  busy: false,
  tab: 'videos',
  pairs: [NO_PAIR],
  learning: null,
  reviews: 0,
}));

const set = useStyle.setState;
const get = useStyle.getState;

/** Counts the readings and changes of the style, so an answer that comes after a later one is dropped. */
let asked = 0;

/** Reads the style. What Nuzky learned by itself since and what the AI changed is news. */
export async function loadStyle() {
  const mine = ++asked;
  try {
    const view = await result<StyleView>('styleView');
    if (mine !== asked) return;
    const before = get().view;
    set({ view, error: null });
    const learned = learnedNews(before, view);
    if (learned) say(learned, { label: 'Review', run: reviewSuggestions });
    const changed = aiNews(before, view);
    if (before && changed) say(changed, undoTo(before.version));
  } catch (e) {
    if (mine !== asked) return;
    set({ error: message(e) });
    if (get().view) fail(e);
  }
}

/** Puts back the version before a change the message names. */
const undoTo = (index: number) => ({ label: 'Undo', run: () => void changeStyle({ type: 'restore', index }) });

/** Shows the style a change ended with, and says what it did with Undo back to `before`. */
export function showChanged(view: StyleView, said: string | null, before: number) {
  asked++;
  set({ view, error: null });
  if (said) say(said, undoTo(before));
}

/** What to say of a change, given as it is or worked out from the style after it. */
export type Said = string | ((now: StyleView) => string) | null;

/** Changes the style, one change at a time, and says what it did with Undo; a failure is told. Resolves whether it did. */
export async function changeStyle(action: StyleAction, said: Said = null): Promise<boolean> {
  const { busy, view } = get();
  if (busy) return false;
  set({ busy: true });
  try {
    const now = await result<StyleView>('styleAct', { action });
    showChanged(now, typeof said === 'function' ? said(now) : said, view?.version ?? 0);
    return true;
  } catch (e) {
    fail(e);
    return false;
  } finally {
    set({ busy: false });
  }
}

/** Shows the suggestions, whatever screen is open. */
export function reviewSuggestions() {
  set((s) => ({ reviews: s.reviews + 1 }));
  openStyle();
}

/** Shows Your style, whatever screen is open. */
export function openStyle() {
  if (router.canDismiss()) router.dismissAll();
  // While Home shows a team, its tab has the team in the place of Your style.
  if (inShownTeam()) router.push('/your-style');
  else router.navigate('/style');
}

const videosOf = (pairs: Pair[]) => pairs.flatMap((pair) => [pair.recording, pair.cut]);

export const learningRuns = (s: Pick<StyleState, 'learning'>) => s.learning !== null && s.learning.ended === null;

/** Whether the screen that shows how learning goes is open. */
let shown = false;

/** Opens the learning screen on `tab`, or turns to it where it is open. */
export function openLearning(tab: LearnTab) {
  set({ tab });
  if (!shown) router.push('/style-learn');
}

/** Changes the pairs; how learning from the ones before ended no longer counts. */
const setPairs = (pairs: Pair[]) => set({ pairs, learning: null });

export function choose(at: number, side: keyof Pair, video: Picked) {
  const { pairs } = get();
  if (!shown) return letGo([video]);
  letGo([pairs[at][side]]);
  setPairs(pairs.map((pair, i) => (i === at ? { ...pair, [side]: video } : pair)));
}

export const addPair = () => setPairs([...get().pairs, NO_PAIR]);

export function removePair(at: number) {
  const { pairs } = get();
  letGo(videosOf([pairs[at]]));
  setPairs(pairs.filter((_, i) => i !== at));
}

/** Starts over with nothing picked. */
export function clearPairs() {
  letGo(videosOf(get().pairs));
  setPairs([NO_PAIR]);
}

/** Told by the learning screen as it opens and closes; closed, it lets go of what was picked unless learning uses it. */
export function showLearning(on: boolean) {
  shown = on;
  if (!on && !learningRuns(get())) clearPairs();
}

/** Learns from the pairs one after another, on the phone; it goes on when its screen closes. */
export async function learn() {
  const { pairs } = get();
  if (learningRuns(get()) || !videosOf(pairs).every(Boolean)) return;
  const patch = (learning: Partial<Learning>) => set((s) => ({ learning: s.learning && { ...s.learning, ...learning } }));
  set({ learning: { jobId: null, results: pairs.map(() => null), ended: null, error: null } });
  try {
    if (!(await allowModel())) return stopped();
    const files = pairs.map(({ recording, cut }) => ({ recording: recording!.path, cut: cut!.path }));
    const jobId = await startJob('learnStyle', { pairs: files, ...(await speechArgs()) });
    patch({ jobId });
    const job = await waitJob(jobId);
    if (job.cancelled) return stopped();
    patch({ ended: job.error ? 'failed' : 'done', error: job.error ? message(job.error) : null });
    ended(job);
  } catch (e) {
    fail(e);
    stopped();
  }
}

/** Learning did not run to its end: what was picked stays for another try while the screen is open. */
function stopped() {
  set({ learning: null });
  if (!shown) clearPairs();
}

function ended(job: Job) {
  const { learning, pairs } = get();
  if (!job.error) letGo(videosOf(pairs));
  if (shown) return;
  if (job.error) {
    fail(job.error);
    return clearPairs();
  }
  loadStyle().then(() => {
    const text = learnedText(learning?.results ?? [], get().view?.suggestions.length ?? 0);
    say(text, { label: 'Review', run: reviewSuggestions });
  });
}

let rewriting = false;

/** Has a style from an older Nuzky rewritten into today's form, once: the creator's own rules with the AI they edit with,
 * after they agreed that it gets their style. The phone says so when it is done. */
async function rewriteOld() {
  if (rewriting) return;
  rewriting = true;
  try {
    const { aiModel, aiConsent } = useSettings.getState();
    const model = aiModel && aiConsent[providerOf(aiModel)] ? aiModel : null;
    await result('rewriteStyle', { model });
  } catch (e) {
    // The style stays as it was and works as before; Nuzky tries again when it starts anew.
    console.warn('Rewriting the style:', message(e));
  } finally {
    rewriting = false;
  }
}

listen((kind, value) => {
  if (kind === 'styleChanged') {
    loadStyle();
    rewriteOld();
  } else if (kind === 'sync') {
    if (!value.syncing) rewriteOld();
  }
  else if (kind === 'stylePair') {
    const { learning } = get();
    // The first pair can end before the call that started the job is answered.
    if (!learning || (learning.jobId && learning.jobId !== value.jobId)) return;
    set({ learning: { ...learning, results: learning.results.map((r, i) => (i === value.index ? value : r)) } });
  }
});

// Read once the engine runs, so what changes later is known to be new.
const begin = () => {
  loadStyle();
  rewriteOld();
};
if (useEngine.getState().ready) begin();
else {
  const unsubscribe = useEngine.subscribe((s) => {
    if (!s.ready) return;
    unsubscribe();
    begin();
  });
}
