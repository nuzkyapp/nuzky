import type { ImageRef } from 'expo-image';
import type { useRouter } from 'expo-router';
import * as Haptics from 'expo-haptics';
import { create } from 'zustand';

import type { CaptionGhost, CutLevel, PauseGhost, PausesView } from '../../src/lib/types';
import { listen } from '../modules/nuzky-engine';
import { askConsent, loadModels, providerOf, send, stop, useAi } from './ai';
import { captionTracks } from './editor/captions';
import { DEFAULT_ZOOM, mainClips, projectDuration, select, useEditor } from './editor/state';
import {
  call,
  createProject,
  edit,
  fail,
  holdPlayhead,
  latestJob,
  loadProjects,
  openProject,
  playhead,
  result,
  sameProject,
  seek,
  useEngine,
  waitJob,
} from './engine';
import { unreadable } from './library';
import type { Rect } from './intro/motion';
import { say, sayWhy } from './Messages';
import { cancelDownload, modelReady, refreshModels, useModels } from './models';
import { drawNextMoveIn, setSettings, useSettings, type KeptIntro, type Settings } from './settings';
import { lookOnline } from './onlineSpeech';
import { startSpeech, useWaitingSpeech } from './speech';
import type { Project, Snapshot } from './types';

/**
 * The intro: a person's own video becomes a finished one in the real editor, one move at a time, with the next move drawn
 * on the timeline before it is made. Where it stands is read from the project (`stepOf`), so Undo, an edit nobody asked for
 * and a restart all land on the step that fits.
 */
export type Step =
  /** Pauses are looked for and none is known yet. */
  | 'listening'
  /** The first pause waits for a cut at its start. */
  | 'split'
  /** Its start is cut, so deleting it closes the gap. */
  | 'delete'
  /** The other pauses, by the AI or by hand. */
  | 'rest'
  /** The AI cuts them now. */
  | 'working'
  /** No long pause was found, so the person splits where they like. */
  | 'none'
  | 'captions'
  /** Everything is there, and what came of the video shows until the next edit. */
  | 'whole';

type Router = ReturnType<typeof useRouter>;

/** A pause as it was when it was handed to the AI or shown in the list. */
export type Handed = Pick<PauseGhost, 'key' | 'startUs' | 'endUs'>;

/** A video on its way from the first step into the preview. */
export type Opening = { picture: ImageRef; rect: Rect };

type IntroState = {
  /** The session the rest is about. */
  epoch: string | null;
  view: PausesView | null;
  /** Listening showed long enough to be read, and no language is being chosen. */
  heard: boolean;
  /** The captions the words would get, null until they are known. */
  words: CaptionGhost[] | null;
  /** The style tapped before the words were there. */
  wanted: string | null;
  /** The style the captions are made in now, or were made in last. */
  chosen: string | null;
  /** The pauses the AI was asked to cut. */
  handed: Handed[] | null;
  /** The AI stopped or failed, so the pauses are cut by hand. */
  byHand: boolean;
  /** A gap closes on the timeline, where the pauses left show again once it did. */
  settling: boolean;
  /** The captions that were made are drawn in the preview. */
  drawn: boolean;
  /** The picture of the chosen video and where it stood, for the preview to take it from there. */
  opening: Opening | null;
  /** The pauses that close now in the list, which shows them until all did. */
  closing: PauseGhost[] | null;
  /** A step that stays on screen until its movement ends. */
  held: Step | null;
  /** The revision the whole editor arrived with; the next edit ends the intro. */
  wholeAt: number | null;
  /** The captions were there then. */
  captioned: boolean;
  /** Recognition was started for this session. */
  listened: boolean;
  /** It gets ready or runs. */
  hearing: boolean;
  /** The sound could not be listened to, so no more pauses come. */
  deaf: boolean;
};

const FRESH: IntroState = {
  epoch: null,
  view: null,
  heard: false,
  words: null,
  wanted: null,
  chosen: null,
  handed: null,
  byHand: false,
  settling: false,
  drawn: false,
  opening: null,
  closing: null,
  held: null,
  wholeAt: null,
  captioned: false,
  listened: false,
  hearing: false,
  deaf: false,
};

export const useIntro = create<IntroState>(() => FRESH);

const set = useIntro.setState;

/** How long listening shows at least, so what it does can be read. */
export const LISTEN_MS = 2600;
/** The timeline's zoom while the intro runs, in points per second: a pause and the words around it fill the screen. */
const INTRO_ZOOM = 46;
/** A cut this much shorter than the video was is one the person made. */
const CUT_US = 150_000;
/** A playhead this near a pause's start splits at the pause. */
const NEAR_US = 500_000;

const NEW: KeptIntro = { project: null, skipped: false, kept: [], settled: false, later: false, style: null, open: true, done: false };

const keep = (change: Partial<KeptIntro>) => {
  const { intro } = useSettings.getState();
  if (intro) setSettings({ intro: { ...intro, ...change } });
};

/** Opens the intro at its first step, Start with a video of you talking. */
export function startIntro(router: Router): void {
  setSettings({ intro: NEW });
  router.replace('/');
  router.push('/intro');
}

/** The person left the picking of a video, so the next start does not go back to it. */
export const leavePicking = () => keep({ open: false });

let resumed = false;

/** Goes back to the intro Nuzky was closed in, once after a start; answers whether it does. */
export function resumeIntro(router: Router): boolean {
  const { intro } = useSettings.getState();
  if (resumed) return false;
  resumed = true;
  if (!intro?.open || intro.skipped || intro.done) return false;
  if (!intro.project) {
    router.push('/intro');
    return true;
  }
  void reopen(intro.project, router);
  return true;
}

async function reopen(name: string, router: Router) {
  try {
    await loadProjects();
    const project = useEngine.getState().projects?.find((p) => sameProject(p.path, name));
    if (!project || unreadable(project)) return setSettings({ intro: null });
    await openProject(project.path);
    router.navigate('/editor');
  } catch (e) {
    fail(e);
  }
}

/** Makes the project of the intro from a video in Nuzky's folder. */
export async function beginWith(path: string): Promise<Snapshot> {
  const snapshot = await createProject([path], 'original');
  setSettings({ intro: { ...NEW, project: snapshot.path.split('/').pop() ?? null } });
  return snapshot;
}

/** Leaves the first step without a video: to the projects when there are some, else to an empty one in the editor. */
export async function skipPicking(router: Router) {
  setSettings({ intro: null, drawNextMove: false });
  const back = { label: 'Back to intro', run: () => startIntro(router) };
  if (useEngine.getState().projects?.length) {
    router.dismissTo('/');
    return say('Intro skipped.', back);
  }
  try {
    await createProject([], '9:16');
    router.dismissTo('/');
    router.navigate('/editor');
    say('Intro skipped.', back);
  } catch (e) {
    fail(e);
  }
}

const introOf = (intro: KeptIntro | null, snapshot: Snapshot | null) =>
  intro && snapshot && sameProject(intro.project ?? undefined, snapshot.path) ? intro : null;

const introHere = () => {
  const intro = introOf(useSettings.getState().intro, useEngine.getState().snapshot);
  return intro?.done ? null : intro;
};

/** The intro of the open project, running or skipped. */
export function useIntroHere(): KeptIntro | null {
  const intro = useSettings((s) => s.intro);
  const path = useEngine((s) => s.snapshot?.path);
  return intro && !intro.done && path && sameProject(intro.project ?? undefined, path) ? intro : null;
}

/** The pauses that are still to be cut. */
export const leftOf = (view: PausesView | null, kept: string[]) => (view?.ghosts ?? []).filter((ghost) => !kept.includes(ghost.key));

/** Where the intro stands in the project as it is now. */
export function stepOf(project: Project, intro: KeptIntro, state: Pick<IntroState, 'view' | 'heard' | 'handed'>): Step {
  const { view, heard, handed } = state;
  if (captionTracks(project).speech || intro.later) return 'whole';
  if (handed) return 'working';
  const left = leftOf(view, intro.kept);
  const untouched = !view || view.shorterUs < CUT_US;
  if (!view || (!view.done && left.length === 0) || (!heard && untouched)) return 'listening';
  if (left[0]?.split) return 'delete';
  if (left.length > 0) return untouched ? 'split' : 'rest';
  if (view.ghosts.length > 0 && !intro.settled) return 'rest';
  return untouched && view.ghosts.length === 0 && mainClips(project).length < 2 ? 'none' : 'captions';
}

/** The step to show, null where no intro runs. */
export function useStep(): Step | null {
  const intro = useIntroHere();
  const snapshot = useEngine((s) => s.snapshot);
  const state = useIntro();
  if (!snapshot || !intro || intro.skipped) return null;
  if (state.epoch !== snapshot.sessionEpoch) return stepOf(snapshot.project, intro, FRESH);
  return state.held ?? stepOf(snapshot.project, intro, state);
}

/** Whether the AI can take a message now. */
export const canAsk = (online: boolean, ready: boolean, byHand: boolean) => online && ready && !byHand;

let asked = 0;

/** The project after an edit of the intro as its pauses will be, so they never show where they were for a frame. */
let foreseen: PausesView | null = null;

/** Asks again which pauses the timeline has now. */
async function look() {
  const { snapshot } = useEngine.getState();
  if (!snapshot) return;
  const question = ++asked;
  const { level } = await call<CutLevel>('cutLevel');
  const view = await call<PausesView>('pauses', { level, epoch: snapshot.sessionEpoch });
  if (question === asked && useIntro.getState().epoch === snapshot.sessionEpoch) set({ view: { ...view, done: view.done || useIntro.getState().deaf } });
}

const lookAgain = () => void look().catch(() => {});

const drawsIn = (settings: Settings, path?: string) =>
  settings.drawNextMove && !!path && settings.drawNextMoveIn.some((name) => sameProject(name, path));

/** Whether the open project draws its next move outside the intro. */
export function useDrawsNext() {
  const path = useEngine((s) => s.snapshot?.path);
  return useSettings((s) => drawsIn(s, path));
}

/** The switch in Project; turned on, it draws in the open project too. */
export function setDrawNextMove(on: boolean) {
  setSettings({ drawNextMove: on });
  const path = useEngine.getState().snapshot?.path;
  if (path) drawNextMoveIn(path);
}

/** Whether the pauses of the open project are drawn: the intro runs in it, or the person wants the next move drawn. */
const draws = () => (introHere() ? !introHere()!.skipped : drawsIn(useSettings.getState(), useEngine.getState().snapshot?.path));

/** Listens to the open project from the beginning. */
async function begin(snapshot: Snapshot) {
  const epoch = snapshot.sessionEpoch;
  const intro = introHere();
  const style = intro && !captionTracks(snapshot.project).speech ? intro.style : null;
  set({ ...FRESH, epoch, wanted: style, chosen: style, opening: useIntro.getState().opening });
  if (intro && !intro.skipped) {
    if (useEditor.getState().zoom === DEFAULT_ZOOM) useEditor.setState({ zoom: INTRO_ZOOM });
    setTimeout(() => useIntro.getState().epoch === epoch && !choosing && set({ heard: true }), LISTEN_MS);
  }
  try {
    const id = await call<string | null>('findPauses', { epoch });
    lookAgain();
    if (id && (await waitJob(id)).error && useIntro.getState().epoch === epoch) {
      set({ deaf: true });
      lookAgain();
    }
  } catch (e) {
    if (useEngine.getState().snapshot?.sessionEpoch === epoch) fail(e);
  }
}

let choosing = false;

/** Whether the person is choosing the spoken language, which listening waits for. */
export function chooseWhileListening(on: boolean) {
  choosing = on;
  if (!on) set({ heard: true });
}

/** Starts drawing the next moves in the open project, when they are to be drawn and are not yet. */
export function follow() {
  const { snapshot } = useEngine.getState();
  if (snapshot && draws() && useIntro.getState().epoch !== snapshot.sessionEpoch) void begin(snapshot);
}

listen((kind, value) => {
  if (kind === 'pauses' && value.epoch === useIntro.getState().epoch) lookAgain();
  if (kind === 'frame') awaiting?.();
});

/** How long the waiting captions take to become real, word after word. */
const REAL_MS = 900;
/** How long the preview is waited for to draw them, and how long they show there before the whole editor arrives. */
const DRAWN_MS = 1500;
const SEEN_MS = 420;
/** How long a gap takes to close before anything else moves. */
const GAP_MS = 440;
let stillness = false;
/** Called once the preview draws the captions that came. */
let awaiting: (() => void) | null = null;
let settled: ReturnType<typeof setTimeout> | undefined;

/** Whether the phone asks for less motion, so nothing is held on screen for a movement. */
export const setStill = (still: boolean) => (stillness = still);

useEngine.subscribe(({ snapshot: now }, { snapshot: before }) => {
  if (now === before || !now || now.sessionEpoch !== useIntro.getState().epoch) return;
  if (now.revision === before?.revision) return;
  const intro = introHere();
  const came = !!before && !captionTracks(before.project).speech && !!captionTracks(now.project).speech;
  if (came && !stillness && intro && !intro.skipped && stepOf(before.project, intro, useIntro.getState()) === 'captions') {
    const cameMs = Date.now();
    awaiting = () => {
      awaiting = null;
      set({ drawn: true });
      const rest = Math.max(SEEN_MS, REAL_MS - (Date.now() - cameMs));
      setTimeout(() => useIntro.getState().held === 'captions' && set({ held: null }), rest);
    };
    set({ held: 'captions', drawn: false });
    setTimeout(() => awaiting?.(), DRAWN_MS);
  }
  const shorter = !!before && projectDuration(now.project) < projectDuration(before.project);
  if (shorter && !stillness && intro && !intro.skipped) {
    clearTimeout(settled);
    set({ settling: true });
    settled = setTimeout(() => set({ settling: false }), GAP_MS);
  }
  if (foreseen) set({ view: foreseen });
  foreseen = null;
  lookAgain();
});

/** Applies an edit of the intro, with the pauses as it leaves them. */
async function move(cmds: object[], after: PausesView) {
  foreseen = after;
  try {
    return await edit(cmds);
  } catch (e) {
    fail(e);
    return null;
  } finally {
    foreseen = null;
  }
}

const tap = () => Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light).catch(() => {});

let gliding = 0;

/** Runs the playhead to `toUs`, unless a finger moves it meanwhile. */
export function glide(toUs: number, still: boolean) {
  const from = playhead();
  const ride = ++gliding;
  if (useEngine.getState().transport.playing) call('pause').catch(() => {});
  if (still || Math.abs(toUs - from) < 1000) return seek(toUs);
  const started = Date.now();
  const ms = Math.min(700, 320 + Math.abs(toUs - from) / 40_000);
  let last = from;
  useEngine.setState({ scrubbing: true });
  const end = () => useEngine.setState({ scrubbing: false });
  const frame = () => {
    if (ride !== gliding) return;
    if (Math.abs(playhead() - last) > 1) return end();
    const t = Math.min(1, (Date.now() - started) / ms);
    last = Math.round(from + (toUs - from) * (1 - (1 - t) ** 3));
    if (t < 1) {
      useEngine.setState((s) => ({ transport: { ...s.transport, tUs: last } }));
      requestAnimationFrame(frame);
    } else {
      end();
      seek(toUs);
      holdPlayhead();
    }
  };
  requestAnimationFrame(frame);
}

const clipAt = (project: Project, tUs: number) => mainClips(project).find((c) => c.startUs < tUs && tUs < c.startUs + c.durationUs);

/** Splits the video at the first pause while that is the next move, else where the playhead stands. */
export async function splitNow(step: Step) {
  const { snapshot } = useEngine.getState();
  const { view } = useIntro.getState();
  if (!snapshot || !view) return;
  const [first] = leftOf(view, introHere()?.kept ?? []);
  const next = step === 'split' && first && Math.abs(first.startUs - playhead()) < NEAR_US ? first : null;
  const atUs = next?.startUs ?? playhead();
  const clip = clipAt(snapshot.project, atUs);
  if (!clip) return sayWhy('Move the playhead inside a clip to split it.');
  tap();
  const ghosts = view.ghosts.map((ghost) => (ghost === next ? { ...ghost, split: true } : ghost));
  await move([{ type: 'splitClip', clipId: clip.id, atUs }], { ...view, ghosts });
}

/** Takes the pauses out of the video and closes the gaps, as one undo step. */
export async function cutPauses(ghosts: PauseGhost[]) {
  const { view } = useIntro.getState();
  if (!view || ghosts.length === 0) return;
  tap();
  const gone = new Set(ghosts.map((ghost) => ghost.key));
  const before = (us: number) => ghosts.reduce((sum, g) => (g.startUs < us ? sum + g.endUs - g.startUs : sum), 0);
  const after: PausesView = {
    ...view,
    shorterUs: view.shorterUs + before(Infinity),
    ghosts: view.ghosts
      .filter((ghost) => !gone.has(ghost.key))
      .map((g) => ({ ...g, startUs: g.startUs - before(g.startUs), endUs: g.endUs - before(g.startUs) })),
  };
  const ranges = ghosts.map(({ startUs, endUs }) => ({ startUs, endUs }));
  const at = playhead();
  const landsUs = Math.max(0, at - ranges.reduce((sum, r) => sum + Math.max(0, Math.min(at, r.endUs) - r.startUs), 0));
  const done = await move([{ type: 'rippleDeleteRanges', ranges }], after);
  if (done && landsUs !== at) seek(landsUs);
}

/** Deletes the first pause. Everything else waits until its gap is closed. */
export function deletePause(pause: PauseGhost) {
  if (useIntro.getState().held) return;
  if (!stillness) {
    set({ held: 'delete' });
    setTimeout(() => useIntro.getState().held === 'delete' && set({ held: null }), GAP_MS);
  }
  return cutPauses([pause]);
}

/** Deletes the selected clip, else the pause under the playhead. */
export async function deleteNow() {
  const { selection } = useEditor.getState();
  if (selection) {
    await edit([{ type: 'deleteClips', clipIds: [selection.clipId] }]).catch(fail);
    return select(null);
  }
  const at = playhead();
  const pause = useIntro.getState().view?.ghosts.find((ghost) => ghost.startUs - NEAR_US / 5 <= at && at < ghost.endUs);
  if (!pause) return sayWhy('Tap a clip to select it, then delete it.');
  await cutPauses([pause]);
}

/** Keeps a pause in the video, or marks it to be cut again. */
export function togglePause(key: string) {
  const { kept } = introHere() ?? NEW;
  Haptics.selectionAsync().catch(() => {});
  keep({ kept: kept.includes(key) ? kept.filter((k) => k !== key) : [...kept, key], settled: false });
}

/** Goes on from the list of pauses: the marked ones are cut, the kept ones stay. */
function settlePauses() {
  keep({ settled: true });
  return cutPauses(leftOf(useIntro.getState().view, introHere()?.kept ?? []));
}

/** Shows the list of pauses again, when some were kept. */
export function reviewPauses() {
  if (!useIntro.getState().view?.ghosts.length) return sayWhy('No long pause is left.');
  set({ byHand: true });
  keep({ settled: false });
}

/** Cuts the marked pauses, with the list on screen for `ms` until all of them closed. */
export function closePauses(ms: number) {
  if (ms > 0) {
    set({ held: 'rest', closing: leftOf(useIntro.getState().view, introHere()?.kept ?? []) });
    setTimeout(() => useIntro.getState().held === 'rest' && set({ held: null, closing: null }), ms);
  }
  return settlePauses();
}

/** Sends the request to the person's own AI, as from its panel. */
export async function askForRest(text: string) {
  if (!useSettings.getState().aiModel) await loadModels();
  if (!(await askConsent(providerOf(useSettings.getState().aiModel)))) return;
  const handed = leftOf(useIntro.getState().view, introHere()?.kept ?? []);
  set({ handed });
  const sent = await send({ text, pauses: handed.map(({ startUs, endUs }) => ({ startUs, endUs })) }).catch((e) => {
    fail(e);
    return false;
  });
  if (!sent) set({ handed: null });
}

export const stopAi = () => stop().catch(fail);

// The AI is done, also when it failed or was stopped: what it left is cut by hand.
useAi.subscribe(({ turn, items }, before) => {
  const { handed, epoch } = useIntro.getState();
  if (!before.turn || turn || !handed || useEngine.getState().snapshot?.sessionEpoch !== epoch) return;
  const last = items.at(-1);
  if (last?.kind === 'error') say(last.message);
  look()
    .catch(() => {})
    .finally(() => set({ handed: null, byHand: leftOf(useIntro.getState().view, introHere()?.kept ?? []).length > 0 }));
});

let hearings = 0;

/** Writes down what is said, getting the captions model first, so the words wait by the time the pauses are cut. Over
 * mobile data the model is asked for. Two editors can be open over each other and both ask for it; the last one gets it. */
export async function hearWords(online: boolean) {
  const { epoch } = useIntro.getState();
  const hearing = ++hearings;
  const isLast = () => hearing === hearings && useIntro.getState().epoch === epoch;
  set({ listened: true, hearing: true });
  try {
    // The recognition of the project before this one may still be stopping, and only one runs at a time.
    const running = latestJob('transcribe')(useEngine.getState());
    if (running && !running.done) await waitJob(running.id);
    await refreshModels().catch(() => {});
    if (!isLast() || useWaitingSpeech.getState().request) return;
    const { speechModel, exactTiming } = useSettings.getState();
    const look = await lookOnline();
    if (!isLast()) return;
    if (!online && (look?.on || !modelReady(useModels.getState().speech, speechModel, exactTiming))) return;
    await startSpeech({ quiet: true });
  } catch (e) {
    fail(e);
  } finally {
    if (isLast()) set({ hearing: false });
  }
}

/** Asks which captions the words would get. */
export async function readWords() {
  const { epoch, words: before } = useIntro.getState();
  if (!before?.length) set({ words: null });
  const words = await result<CaptionGhost[]>('captionGhosts', { epoch }).catch(() => []);
  if (useIntro.getState().epoch === epoch) set({ words });
}

/** A waiting caption as the video will show it: its picture and where that lies in the frame, as shares of it. */
export type Waiting = { path: string; startUs: number; endUs: number; text: string; x: number; y: number; width: number; height: number };

/** The caption the words at `tUs` would get in the built-in style `preset`, `px` pixels to the width of the frame. */
export const waitingAt = (preset: string, tUs: number, px: number) =>
  result<Waiting | null>('captionGhost', { preset, tUs, px, epoch: useIntro.getState().epoch }).catch(() => null);

/** Makes the captions in the built-in style `preset`, or once the words are there. */
export function chooseStyle(preset: string) {
  keep({ style: preset });
  set({ wanted: preset, chosen: preset });
}

/** Makes the captions the person waits for in `preset`, once, also when two open editors ask for them. */
export function makeCaptions(preset: string) {
  if (useIntro.getState().wanted !== preset) return;
  keep({ style: null });
  set({ wanted: null });
  return startSpeech({ captions: { preset, maxWords: null }, quiet: true }).catch(fail);
}

/** Goes on to the whole editor; the captions follow once the words are there. */
export const goOn = () => keep({ later: true });

/** Undo took back what was done before the whole editor, so the step it belongs to is there again. */
export const goOnAgain = () => keep({ later: false });

/** Shows the full editor at once. What was edited stays. */
export function skipIntro() {
  if (useWaitingSpeech.getState().request) {
    useWaitingSpeech.setState({ request: null });
    cancelDownload().catch(() => {});
  }
  set({ held: null, handed: null, listened: false, wanted: null });
  keep({ skipped: true, later: false, style: null });
  setSettings({ drawNextMove: false });
}

/** Goes on where the intro was skipped. */
export function backToIntro() {
  select(null);
  keep({ skipped: false, open: true });
  follow();
}

/** Ends the intro for good; the editor is as it always is. */
export const endIntro = () => {
  set({ held: null, handed: null, wholeAt: null });
  keep({ done: true, open: false });
};

/** The whole editor is there: from now on every new project shows its next move. */
export function arriveWhole(revision: number, captioned: boolean) {
  set({ wholeAt: revision, captioned });
  setDrawNextMove(true);
}

/** The editor is left: a finished or skipped intro is over, a running one waits for the project to be opened again. */
export function leaveIntro(step: Step | null) {
  const intro = introHere();
  if (!intro) return;
  if (intro.skipped || step === 'whole') endIntro();
  else keep({ open: false });
}

/** The editor shows the project of the intro. */
export const enterIntro = () => introHere() && !introHere()!.skipped && keep({ open: true });

/** "1.6 s" */
export const seconds = (us: number) => `${(us / 1e6).toFixed(1)}\u00a0s`;

const WORDS = ['no', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten'];
/** A number in a sentence, in words up to ten. */
export const inWords = (n: number) => WORDS[n] ?? String(n);

export const totalUs = (ghosts: Handed[]) => ghosts.reduce((sum, { startUs, endUs }) => sum + endUs - startUs, 0);

/** What came of the video: "12 s shorter, 7 captions". */
export function resultText(project: Project, view: PausesView | null) {
  const shorter = view?.shorterUs ?? 0;
  const captions = captionTracks(project).speech?.clips.length ?? 0;
  return [
    shorter >= CUT_US && `${shorter >= 9.95e6 ? `${Math.round(shorter / 1e6)}\u00a0s` : seconds(shorter)} shorter`,
    captions > 0 && `${captions} ${captions === 1 ? 'caption' : 'captions'}`,
  ]
    .filter(Boolean)
    .join(', ');
}
