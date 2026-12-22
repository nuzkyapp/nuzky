import { create } from 'zustand';

import { followProject, useAi, type ChatItem, type Step } from './ai';
import { isCaptionTrack, openPanel, projectDuration, select } from './editor/state';
import { call, message, openProject, result, useEngine } from './engine';
import type { Project } from './types';
import type { SampleRun } from '../../src/lib/types';

/** The tour of the sample video, as on the desktop: the card names one part of the editor at a time, and the tour opens
 * it. It starts with a scripted AI edit, which Nuzky makes itself with no AI. */
export const TOUR_STEPS = ['ask', 'watch', 'undo', 'play', 'transcript', 'song', 'duck', 'export'] as const;
export type TourStep = (typeof TOUR_STEPS)[number];

export const SAMPLE_REQUEST = 'Cut the long pauses, then add captions.';

/** The song built into Nuzky that the tour adds. */
const SONG = 'nuzky:dancing';
/** The turn of the scripted edit, which no AI answers. */
const TURN = 'tour';
/** How long reading the transcript seems to take: long enough to see the step, short enough not to wait for it. */
const READING_MS = 700;
/** Watch it edit stays a moment after the edit ends, so its card and the reply can be read to the end. */
const WATCH_AFTER_MS = 4000;

type TourState = {
  step: TourStep | null;
  /** The sample project the tour runs in; another project ends it. */
  epoch: string | null;
  /** The edit was stopped, so Watch it edit waits for Next. */
  stopped: boolean;
  /** The edit is undone now, so the card offers Redo. */
  undone: boolean;
  /** The song is being added. */
  adding: boolean;
};

const NO_TOUR: TourState = { step: null, epoch: null, stopped: false, undone: false, adding: false };
export const useTour = create<TourState>(() => NO_TOUR);

/** The project as the scripted edit left it, to tell Undo from other edits. */
let edited: string | null = null;

let opening = false;

/** Opens the sample as a new project and starts the tour on it; resolves whether it is open. */
export async function openTour(): Promise<boolean> {
  if (opening) return false;
  opening = true;
  try {
    await openProject(await call<string>('sampleProject'));
  } catch (e) {
    useEngine.setState({ error: message(e) });
    return false;
  } finally {
    opening = false;
  }
  const epoch = useEngine.getState().snapshot!.sessionEpoch;
  followProject(epoch);
  useAi.setState({ items: [], turn: null, demo: true });
  edited = null;
  useTour.setState({ ...NO_TOUR, epoch });
  show('ask');
  return true;
}

export async function startTour(router: { push: (href: '/editor') => void }) {
  if (await openTour()) router.push('/editor');
}

const songClip = (project: Project) => {
  const asset = project.assets.find((a) => a.credit && `${a.credit.source}:${a.credit.id}` === SONG);
  for (const track of project.tracks)
    for (const clip of track.clips)
      if (asset && clip.content.type === 'media' && clip.content.assetId === asset.id) return { trackId: track.id, clipId: clip.id, clip };
  return null;
};

function show(step: TourStep) {
  const { snapshot, transport } = useEngine.getState();
  if (useTour.getState().step === 'play' && transport.playing) call('pause').catch(() => {});
  select(null);
  if (step === 'ask' || step === 'watch') openPanel('ai');
  if (step === 'transcript') openPanel('transcript');
  const song = step === 'duck' && snapshot && songClip(snapshot.project);
  if (song) {
    select({ trackId: song.trackId, clipId: song.clipId });
    openPanel('soundVolume');
  }
  if (step === 'play' && snapshot) {
    // The first caption's frame, so the still preview already shows the edit.
    const tUs = Math.min(...snapshot.project.tracks.filter(isCaptionTrack).flatMap((t) => t.clips.map((c) => c.startUs)));
    if (Number.isFinite(tUs)) {
      useEngine.setState((s) => ({ transport: { ...s.transport, tUs } }));
      call('seek', { tUs }).catch(() => {});
    }
  }
  if (step !== 'ask' && step !== 'watch') endDemo();
  useTour.setState({ step, stopped: false, undone: false });
}

export function nextStep() {
  const { step } = useTour.getState();
  if (!step) return;
  const next = TOUR_STEPS[TOUR_STEPS.indexOf(step) + 1];
  if (!next) return endTour();
  // Without a change there is nothing to take back, and without a song nothing to make quieter.
  const project = useEngine.getState().snapshot?.project;
  if (next === 'undo' && !edited) return show('play');
  if (next === 'duck' && !(project && songClip(project))) return show('export');
  show(next);
}

export function endTour() {
  if (!useTour.getState().step) return;
  useTour.setState(NO_TOUR);
  endDemo();
}

/** The AI sheet is the user's own again, without the scripted conversation; not while its edit still runs. */
function endDemo() {
  if (useAi.getState().demo && useAi.getState().turn !== TURN) useAi.setState({ demo: false, items: [] });
}

export async function addSong() {
  const { epoch } = useTour.getState();
  useTour.setState({ adding: true });
  try {
    await result('addSound', { id: SONG, startUs: 0, epoch });
  } catch (e) {
    if (useTour.getState().epoch === epoch) useEngine.setState({ error: message(e) });
  }
  useTour.setState({ adding: false });
}

const count = (n: number, word: string) => (n === 0 ? '' : `${n} ${word}${n === 1 ? '' : 's'}`);

/** The reply, from what the edit really did; it names only what it cut. */
function reply(r: SampleRun): string {
  const cut = [count(r.retakes, 'retake'), count(r.pauses, 'long pause')].filter(Boolean);
  const captions = r.captions > 0 ? `added ${count(r.captions, 'caption')}` : '';
  if (!cut.length) return captions ? `Done. I found nothing to cut and ${captions}.` : 'Done. I found nothing to cut.';
  const shorter = ((r.beforeUs - r.afterUs) / 1e6).toFixed(1);
  return `Done. I cut ${cut.join(' and ')}, so the video is ${shorter}\u00a0s shorter${captions ? `, and ${captions}` : ''}.`;
}

function setStep(id: string, title: string, status: Step['status']) {
  const items = [...useAi.getState().items];
  const last = items.at(-1);
  const steps = last?.kind === 'steps' ? last.steps : [];
  const step: Step = { id, title, status, detail: null };
  const next = steps.some((s) => s.id === id) ? steps.map((s) => (s.id === id ? step : s)) : [...steps, step];
  if (last?.kind === 'steps') items[items.length - 1] = { kind: 'steps', steps: next };
  else items.push({ kind: 'steps', steps: next });
  useAi.setState({ items });
}

const captionCount = (p: Project) => p.tracks.filter(isCaptionTrack).reduce((n, t) => n + t.clips.length, 0);

/** Sends the request and plays the turn: the steps appear as the edit happens, then the reply. */
export async function sendRequest() {
  const { epoch } = useTour.getState();
  const start = useEngine.getState().snapshot?.project;
  if (!start || useAi.getState().turn) return;
  useAi.setState({ items: [{ kind: 'user', text: SAMPLE_REQUEST }], turn: TURN });
  show('watch');
  const live = () => useAi.getState().turn === TURN && useEngine.getState().snapshot?.sessionEpoch === epoch;
  const running = (id: string) => {
    const last = useAi.getState().items.at(-1);
    return last?.kind === 'steps' && last.steps.some((s) => s.id === id && s.status === 'running');
  };
  setStep('read', 'Read the transcript', 'running');
  await new Promise((resolve) => setTimeout(resolve, READING_MS));
  if (!live()) return;
  setStep('read', 'Read the transcript', 'done');
  setStep('cut', 'Cutting long pauses', 'running');
  const [length, captions] = [projectDuration(start), captionCount(start)];
  const follow = useEngine.subscribe((s, before) => {
    if (!s.snapshot || s.snapshot === before.snapshot || !live()) return;
    if (running('cut') && projectDuration(s.snapshot.project) < length) {
      setStep('cut', 'Cutting long pauses', 'done');
      setStep('captions', 'Adding captions', 'running');
    }
    if (running('captions') && captionCount(s.snapshot.project) > captions) setStep('captions', 'Adding captions', 'done');
  });
  const ended = await result<SampleRun>('sampleRun', { epoch }).then(
    (done) => ({ done, why: null }),
    (e) => ({ done: null, why: String(e instanceof Error ? e.message : e) }),
  );
  follow();
  if (!live()) return;
  if (ended.why && !ended.why.startsWith('CANCELLED')) {
    // The card asks again, with the request ready to send.
    useEngine.setState({ error: `The sample edit didn't run. ${message(ended.why)}` });
    useAi.setState({ items: [], turn: null });
    return useTour.getState().step === 'watch' ? show('ask') : endDemo();
  }
  const status = ended.done ? 'done' : 'stopped';
  const items = useAi.getState().items.map((item): ChatItem => {
    if (item.kind !== 'steps') return item;
    return { ...item, steps: item.steps.map((s) => (s.status === 'running' ? { ...s, status } : s)) };
  });
  items.push(ended.done ? { kind: 'agent', text: reply(ended.done) } : { kind: 'stopped' });
  useAi.setState({ items, turn: null });
  const project = useEngine.getState().snapshot!.project;
  edited = JSON.stringify(project) === JSON.stringify(start) ? null : JSON.stringify(project);
  if (useTour.getState().step !== 'watch') return endDemo();
  if (!ended.done) return useTour.setState({ stopped: true });
  setTimeout(() => useTour.getState().step === 'watch' && useTour.getState().epoch === epoch && nextStep(), WATCH_AFTER_MS);
}

useEngine.subscribe((s, before) => {
  if (s.snapshot === before.snapshot) return;
  // Another project, or none: the scripted conversation goes with its project, also after the tour was skipped.
  const ai = useAi.getState();
  if (ai.demo && s.snapshot?.sessionEpoch !== ai.epoch) useAi.setState({ demo: false, items: [], turn: ai.turn === TURN ? null : ai.turn });
  const { step, epoch } = useTour.getState();
  if (!step) return;
  if (s.snapshot?.sessionEpoch !== epoch) return endTour();
  const { project, canRedo } = s.snapshot;
  if (step === 'undo' && edited) useTour.setState({ undone: canRedo && JSON.stringify(project) !== edited });
  if (step === 'transcript' && before.snapshot && projectDuration(project) < projectDuration(before.snapshot.project)) show('song');
  const song = songClip(project);
  if (step === 'song' && song) show('duck');
  if (step === 'duck' && song?.clip.content.type === 'media' && (song.clip.content.duckDb ?? 0) > 0) show('export');
});
