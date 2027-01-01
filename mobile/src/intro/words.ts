import { useEffect, useEffectEvent, useRef, useState } from 'react';

import { useSpeechDownload } from '../components/SpeechDownload';
import { captionTracks } from '../editor/captions';
import { latestJob, useEngine } from '../engine';
import { hearWords, makeCaptions, readWords, useIntro, type Step } from '../intro';
import { cancelDownload, modelReady, useModels } from '../models';
import { useOnlineSpeech } from '../onlineSpeech';
import { useOnline, useSettings } from '../settings';
import { useSpeechFailure, useWaitingSpeech } from '../speech';
import type { Project } from '../types';
import { isOnline } from '../../../src/lib/onlineWords';
import { amount } from '../errors';

/** Where the captions are on their way: `words` wait as ghosts, the rest says what they wait for. */
export type Waiting =
  | { kind: 'words' }
  /** Whether there are words is being asked. */
  | { kind: 'reading' }
  | { kind: 'making' }
  /** `by` is what ElevenLabs does and charges, when it writes them down. */
  | { kind: 'writing'; progress: number; by?: string }
  | { kind: 'download'; done: number; total: number; cellular: boolean }
  | { kind: 'refused' | 'silent' }
  | { kind: 'offline'; elsewhere: boolean }
  | { kind: 'failed'; why: string };

/** Whether the step shows its words, or the place where they will be in a moment, instead of what they wait for. */
export const readable = ({ kind }: Waiting) => kind === 'words' || kind === 'reading' || kind === 'making';

/** How long captions that were made may take to come into the project. */
const COME_MS = 600;

/** Whether `on` is true or was until `ms` ago. */
function useLasting(on: boolean, ms: number) {
  const [lasts, setLasts] = useState(on);
  useEffect(() => {
    const change = setTimeout(() => setLasts(on), on ? 0 : ms);
    return () => clearTimeout(change);
  }, [on, ms]);
  return on || lasts;
}

export function useWaiting(): Waiting {
  const words = useIntro((s) => s.words);
  const hearing = useIntro((s) => !s.listened || s.hearing);
  const captions = useEngine(latestJob('captions'));
  const making = !!captions && !captions.done;
  const made = useLasting(making, COME_MS);
  const transcribe = useEngine(latestJob('transcribe'));
  const waits = useWaitingSpeech((s) => s.request !== null);
  const download = useSpeechDownload();
  const { online, cellular } = useOnline();
  const speech = useModels((s) => s.speech);
  const { speechModel, exactTiming } = useSettings();
  const elsewhere = useOnlineSpeech((s) => s.on);
  const price = useOnlineSpeech((s) => s.price);
  const why = [useSpeechFailure('captions'), useSpeechFailure('transcribe')].find((said) => said !== null);
  if (making || (made && !why)) return { kind: 'making' };
  if (why) return { kind: 'failed', why };
  if (words?.length) return { kind: 'words' };
  if (download.running) return { kind: 'download', done: download.done, total: download.total, cellular };
  if (download.error && waits) return { kind: 'refused' };
  if (transcribe && !transcribe.done) return { kind: 'writing', progress: transcribe.progress ?? 0, by: isOnline(transcribe.phase) ? `${transcribe.phase}, ${price}` : undefined };
  if (!words) return { kind: 'reading' };
  if (transcribe?.done && !transcribe.error) return { kind: 'silent' };
  if (hearing || !speech || waits) return { kind: 'writing', progress: 0 };
  if (elsewhere ? online : modelReady(speech, speechModel, exactTiming))
    return { kind: 'failed', why: 'Nuzky stopped writing down your words. Try again, or go on without captions.' };
  return online ? { kind: 'refused' } : { kind: 'offline', elsewhere };
}

/** What the coming captions say of themselves beside the small preview. */
export function comingText(waiting: Waiting, modelBytes: number): { title: string; why: string } {
  const size = amount(modelBytes);
  switch (waiting.kind) {
    case 'download':
      return { title: 'Captions are coming', why: `The speech model downloads once, ${size}. Keep editing meanwhile.` };
    case 'offline':
      return { title: 'Captions can wait', why: `You're offline, and ${waiting.elsewhere ? 'ElevenLabs needs the internet' : 'they need a model once'}. Add them later in Captions.` };
    case 'refused':
      return { title: 'Captions can wait', why: `They need the speech model, downloaded once, ${size}.` };
    case 'silent':
      return { title: 'Nobody talks here', why: 'Nuzky heard no words to caption. The rest of the editor is ready.' };
    case 'failed':
      return { title: "Captions didn't work", why: waiting.why };
    default: {
      const by = waiting.kind === 'writing' ? waiting.by : undefined;
      return { title: 'Captions are coming', why: `${by ?? 'Nuzky writes down what you say, here on your phone'}. Pick a style meanwhile.` };
    }
  }
}

/** Stops the download, which goes on where it stopped once it is asked for again. */
export function waitForWifi() {
  useWaitingSpeech.setState({ request: null });
  cancelDownload().catch(() => {});
}

/** Gets the words while the pauses are cut, and makes the captions once a style was tapped and the words are there. */
export function useWords(project: Project, step: Step | null) {
  const epoch = useIntro((s) => s.epoch);
  const listened = useIntro((s) => s.listened);
  const wanted = useIntro((s) => s.wanted);
  const words = useIntro((s) => s.words);
  const heard = useEngine((s) => s.heard);
  const revision = useEngine((s) => s.snapshot?.revision);
  const transcribed = useEngine((s) => !!latestJob('transcribe')(s)?.done);
  const busy = useEngine((s) => latestJob('captions')(s)?.done === false);
  const { online, cellular } = useOnline();
  const missing = !captionTracks(project).speech;

  const past = step !== null && step !== 'listening' && missing;
  const start = useEffectEvent(() => hearWords(online));
  useEffect(() => {
    if (epoch && past && !listened) start();
  }, [epoch, past, listened]);

  const free = online && !cellular;
  const wasFree = useRef(free);
  useEffect(() => {
    if (free && !wasFree.current && past && listened) start();
    wasFree.current = free;
  }, [free, past, listened]);

  const reads = step === 'captions' && missing;
  useEffect(() => {
    if (epoch && reads) readWords();
  }, [epoch, reads, heard, revision, transcribed]);

  const ready = !!words?.length || (step !== 'captions' && transcribed);
  useEffect(() => {
    if (wanted && ready && missing && !busy) makeCaptions(wanted);
  }, [wanted, ready, missing, busy]);
}
