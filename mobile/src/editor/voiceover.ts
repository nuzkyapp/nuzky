import { AppState } from 'react-native';
import { create } from 'zustand';

import { microphone } from '../../modules/nuzky-engine';
import { pictureEndUs, videoEndReason } from '../../../src/lib/soundPlace';
import type { VoiceoverState } from '../../../src/lib/types';
import { acceptLate, result, call, message, useEngine, useMic } from '../engine';
import { say } from '../Messages';
import { useSettings } from '../settings';
import { timecode } from '../theme';
import type { Project, Snapshot } from '../types';
import { projectDuration, useEditor } from './state';

/** The dock tool whose open panel holds the microphone open. */
export const VOICEOVER = 'voiceover';

/**
 * `ready` listens to the microphone for the meter, `countdown` counts 3, 2, 1, and `recording` writes the take while the
 * timeline plays from where it started, without its sound.
 */
export type Phase = 'closed' | 'opening' | 'ready' | 'countdown' | 'recording' | 'stopping';

type State = {
  phase: Phase;
  /** The microphone listened to. */
  microphone: string | null;
  /** Why the microphone did not open or went away, with what to do. */
  error: string | null;
  /** The user did not let Nuzky use the microphone, which only the phone's settings change. */
  denied: boolean;
  /** 3, 2 or 1 during the countdown. */
  count: number;
  /** Where on the timeline the take starts. */
  startUs: number;
  /** A take the project refused, as while the AI edits, waiting for Add or Discard. */
  unsaved: boolean;
  /** The script is being typed, with the keyboard over Record. */
  typing: boolean;
};

const CLOSED: State = {
  phase: 'closed',
  microphone: null,
  error: null,
  denied: false,
  count: 3,
  startUs: 0,
  unsaved: false,
  typing: false,
};

export const useVoiceover = create<State>(() => CLOSED);

const set = useVoiceover.setState;
const get = useVoiceover.getState;
const COUNT_FROM = 3;
/** The longest the sound takes to start, wireless earphones included. */
const START_MS = 1500;
/** How far before the end the last frame told may be when playback stops there. */
const LAST_US = 200_000;
const NO_ANSWER = 'The microphone did not answer. Close other apps that use it, then try again.';
const TAKEN = 'The microphone stopped, as when a call or another app takes it.';

let timer: ReturnType<typeof setTimeout> | undefined;
/** Counts the presses of Record, so a cancelled one that still waits for the sound does not start the next. */
let presses = 0;
/** The session the take was started in, so it never lands in another project opened meanwhile. */
let takeEpoch: string | undefined;
/** The take being stopped, which closing waits for. */
let settling: Promise<void> | null = null;

/** Opening and closing the microphone, one after the other, so a quick close never overtakes an open. */
let turns: Promise<unknown> = Promise.resolve();
const inTurn = <T>(work: () => Promise<T>) => {
  const next = turns.then(work, work);
  turns = next.catch(() => {});
  return next;
};

const epochNow = () => useEngine.getState().snapshot?.sessionEpoch;
const frameUs = (project: Project) => 1e6 / project.canvas.fps;
const endUs = (project: Project) => pictureEndUs(project) || projectDuration(project);
/** Silences the preview for a take; after it the preview is as loud as the user keeps it. */
const mute = (on: boolean) => call('previewMuted', { on: on || useSettings.getState().previewMuted }).catch(() => {});

/** Opens the microphone for the voiceover's meter, asking the user for it the first time. */
async function open() {
  if (get().phase !== 'closed') return;
  useMic.setState({ level: null });
  set({ ...CLOSED, phase: 'opening' });
  call('pause').catch(() => {});
  const still = () => get().phase === 'opening';
  await inTurn(async () => {
    if (!still()) return;
    const allowed = await microphone(true).catch(() => 'silent' as const);
    const { unsaved } = await call<VoiceoverState>('voiceoverState');
    if (!still()) return;
    // iOS ends an app whose microphone does not start in 10 s, so the engine does not try one that did not answer.
    if (allowed === 'silent') return set({ phase: 'ready', unsaved, error: NO_ANSWER });
    if (allowed && !allowed.granted)
      return set({ phase: 'ready', unsaved, denied: true, error: 'Allow Nuzky to use the microphone in Settings.' });
    try {
      await call('voiceoverOpen');
      if (still()) set({ phase: 'ready', microphone: allowed?.name ?? '', unsaved });
    } catch (e) {
      if (still()) set({ phase: 'ready', unsaved, error: message(e) });
    }
  }).catch((e) => still() && set({ phase: 'ready', error: message(e) }));
}

/** Closes the microphone; a take still recording goes on the timeline first. */
export async function closeVoiceover() {
  if (get().phase === 'closed') return;
  cancelCountdown();
  if (get().phase === 'recording') stopVoiceover(true);
  await settling;
  if (get().phase === 'closed') return;
  if (get().unsaved) say('Your last voiceover is not on the timeline yet. Open Voiceover to add it or discard it.');
  set(CLOSED);
  await inTurn(async () => {
    await call('voiceoverClose');
    await microphone(false);
  }).catch(() => {});
}

/** Closes and opens the microphone again, as after the user fixed what kept it from opening. */
export async function reopenVoiceover() {
  await closeVoiceover();
  await open();
}

/** Why Record cannot start a take now, or null. */
export function recordReason(project: Project, tUs: number, { phase, microphone, unsaved }: State): string | null {
  if (phase === 'opening') return 'Opening the microphone…';
  if (microphone === null) return 'Nuzky could not open the microphone.';
  if (unsaved) return 'Add or discard the last voiceover first.';
  return videoEndReason(project, tUs);
}

/** Counts 3, 2, 1, then records from the playhead. */
export function startCountdown() {
  const { snapshot, transport } = useEngine.getState();
  if (get().phase !== 'ready' || !snapshot || snapshot.openRunLabel || recordReason(snapshot.project, transport.tUs, get())) return;
  if (transport.playing) call('pause').catch(() => {});
  presses++;
  set({ phase: 'countdown', count: COUNT_FROM, startUs: Math.round(transport.tUs) });
  const tick = (n: number) => {
    timer = setTimeout(() => {
      if (get().phase !== 'countdown') return;
      if (n === 1) return void begin();
      set({ count: n - 1 });
      tick(n - 1);
    }, 1000);
  };
  tick(COUNT_FROM);
}

export function cancelCountdown() {
  clearTimeout(timer);
  if (get().phase === 'countdown') set({ phase: 'ready' });
}

/** Resolves whether `ok` came true within `ms`. */
function until(ok: () => boolean, ms: number) {
  return new Promise<boolean>((resolve) => {
    if (ok()) return resolve(true);
    const done = (result: boolean) => {
      unsubscribe();
      clearTimeout(timeout);
      resolve(result);
    };
    const unsubscribe = useEngine.subscribe(() => ok() && done(true));
    const timeout = setTimeout(() => done(ok()), ms);
  });
}

async function begin() {
  const { startUs } = get();
  const press = presses;
  const counting = () => press === presses && get().phase === 'countdown';
  const project = useEngine.getState().snapshot?.project;
  if (!project) return cancelCountdown();
  // The microphone would hear the video from the speaker.
  await mute(true);
  // Play in the last frame would start the video again from its beginning, so at the end of a timeline of sound alone
  // nothing moves and the take starts where the playhead stands.
  const plays = startUs < endUs(project) - frameUs(project);
  if (plays) call('play').catch(() => {});
  // The picture waits for the sound before it moves, so the take starts with the first moving frame and goes where it is.
  const started = () => useEngine.getState().transport.playing && useEngine.getState().transport.tUs > startUs;
  const moving = plays && (await until(started, START_MS));
  const from = moving ? Math.round(useEngine.getState().transport.tUs) : startUs;
  const giveUp = () => {
    call('pause').catch(() => {});
    mute(false);
  };
  if (!counting()) return giveUp();
  takeEpoch = epochNow();
  try {
    await call('voiceoverStart', { startUs: from, epoch: takeEpoch });
  } catch (e) {
    const wanted = counting();
    giveUp();
    if (!wanted) return;
    set({ phase: 'ready' });
    return useEngine.setState({ error: message(e) });
  }
  // Closed meanwhile: the take never began for the user.
  if (!counting()) {
    giveUp();
    return void result('voiceoverStop', { keep: false, epoch: takeEpoch }).catch(() => {});
  }
  set({ phase: 'recording', startUs: from });
  watch();
}

/** The take stays in time with the picture only while the picture plays: where it stops, the take ends. */
function watch() {
  const unsubscribe = useEngine.subscribe((s, before) => {
    if (get().phase !== 'recording') return unsubscribe();
    if (!before.transport.playing || s.transport.playing || !s.snapshot) return;
    const { project } = s.snapshot;
    const ended = s.transport.tUs >= endUs(project) - LAST_US;
    // Sound alone ends where its last clip does; the take goes on past it.
    if (ended && pictureEndUs(project) === 0) return;
    unsubscribe();
    stopVoiceover(true, ended ? 'The video ended, so the voiceover stopped there.' : 'Playback stopped, so the voiceover stopped there.');
  });
}

/** `keep` puts the take on the timeline where it started, as one undo step; otherwise it is deleted. */
export function stopVoiceover(keep: boolean, why?: string) {
  const { phase, unsaved } = get();
  if (phase !== 'recording' && !(unsaved && phase === 'ready')) return;
  set({ phase: 'stopping' });
  settling = settle(keep, phase === 'recording', why).finally(() => (settling = null));
}

async function settle(keep: boolean, recorded: boolean, why?: string) {
  const { startUs } = get();
  if (recorded) {
    call('pause').catch(() => {});
    mute(false);
  }
  try {
    const snapshot = await result<Snapshot | null>('voiceoverStop', { keep, epoch: recorded ? takeEpoch : epochNow() });
    if (snapshot && acceptLate(snapshot)) say(why ? `${why} It is on the timeline.` : `Voiceover added at ${timecode(startUs)}`);
    if (!keep && recorded) {
      // The next take goes where this one started.
      useEngine.setState((s) => ({ transport: { ...s.transport, tUs: startUs } }));
      call('seek', { tUs: startUs }).catch(() => {});
    }
    set({ unsaved: false });
  } catch (e) {
    const state = await call<VoiceoverState>('voiceoverState').catch(() => null);
    // A new take the project refused waits in the panel with Add, which says why it cannot be added yet.
    if (!state?.unsaved || !recorded) useEngine.setState({ error: message(e) });
    set({ unsaved: state?.unsaved ?? false });
  }
  if (get().phase === 'stopping') set({ phase: 'ready' });
}

useEditor.subscribe((s, before) => {
  if (s.panel === before.panel) return;
  if (s.panel === VOICEOVER) open();
  else if (before.panel === VOICEOVER) closeVoiceover();
});

useMic.subscribe(async (s, before) => {
  if (s.lost === before.lost || get().phase === 'closed') return;
  cancelCountdown();
  stopVoiceover(true, 'The microphone stopped, so the voiceover stopped there.');
  await settling;
  if (get().phase === 'ready') set({ microphone: null, error: TAKEN });
});

// Out of sight Nuzky neither plays nor listens: a take ends there and the microphone closes until the user is back.
// Android also reports the question for the microphone as leaving, so an opening one stays.
let away = false;
AppState.addEventListener('change', (state) => {
  const { phase } = get();
  if (state === 'background' && phase !== 'closed' && phase !== 'opening') {
    away = true;
    closeVoiceover();
  } else if (state === 'active' && away) {
    away = false;
    if (useEditor.getState().panel === VOICEOVER) open();
  }
});
