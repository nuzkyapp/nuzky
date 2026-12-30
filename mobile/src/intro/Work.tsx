import { useEffect, useEffectEvent } from 'react';
import { Platform } from 'react-native';

import { askLater } from '../../modules/nuzky-engine';
import { captionTracks } from '../editor/captions';
import { mainClips, projectDuration } from '../editor/state';
import { playhead, seek, useEngine } from '../engine';
import {
  LISTEN_MS,
  arriveWhole,
  endIntro,
  enterIntro,
  follow,
  glide,
  goOnAgain,
  leftOf,
  setStill,
  useDrawsNext,
  useIntro,
  type Step,
} from '../intro';
import { useReducedMotion } from '../phone';
import { useSettings } from '../settings';
import type { Project } from '../types';
import { useWords } from './words';

/** The furthest listening runs over the video while no pause is found, and how far past the first one. */
const SWEEP_US = 14_000_000;
const PAST_US = 500_000;
/** How often the preview follows the playhead while it runs. */
const SHOW_MS = 120;

/** What the intro does beside what it shows: listens, moves the playhead to the next move and ends once it is over. */
export function IntroWork({ project, step }: { project: Project; step: Step | null }) {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const draws = useDrawsNext();
  const still = useReducedMotion();
  const kept = useSettings((s) => s.intro?.kept);
  const view = useIntro((s) => s.view);
  const words = useIntro((s) => s.words);
  const left = leftOf(view, kept ?? []);
  const first = step === 'working' ? left.at(-1) : left[0];
  const running = step !== null;
  useEffect(() => {
    if (Platform.OS !== 'android' || !running) return;
    askLater(true);
    return () => askLater(false);
  }, [running]);
  useWords(project, step);
  useEffect(() => void setStill(still), [still]);
  useEffect(() => {
    follow();
    enterIntro();
  }, [epoch, running, draws]);

  const reach = useEffectEvent(() => (first ? first.endUs + PAST_US : Math.min(SWEEP_US, view?.heardUntilUs || SWEEP_US)));
  const lengthUs = projectDuration(project);
  const cut = mainClips(project).length > 1;
  useEffect(() => {
    if (step !== 'listening' || still || cut) return;
    const began = Date.now();
    let frame = 0;
    let shown = 0;
    let at = playhead();
    useEngine.setState({ scrubbing: true });
    const run = () => {
      if (Math.abs(playhead() - at) > 1) return;
      const now = Date.now();
      const to = Math.min(lengthUs - 50_000, reach());
      at = Math.max(at, Math.round(to * Math.min(1, (now - began) / LISTEN_MS)));
      if (now - shown > SHOW_MS) {
        shown = now;
        seek(at);
      } else useEngine.setState((s) => ({ transport: { ...s.transport, tUs: at } }));
      frame = requestAnimationFrame(run);
    };
    frame = requestAnimationFrame(run);
    return () => {
      cancelAnimationFrame(frame);
      useEngine.setState({ scrubbing: false });
    };
  }, [step, still, cut, lengthUs]);

  const points = step === 'split' || step === 'delete' || step === 'working';
  const middleUs = (from: number, to: number) => Math.round((from + to) / 2);
  const target =
    points && first
      ? first.startUs
      : step === 'none'
        ? middleUs(0, lengthUs)
        : step === 'captions' && words?.[0]
          ? middleUs(words[0].startUs, words[0].endUs)
          : null;
  const go = useEffectEvent(() => target !== null && glide(target, still));
  const arrived = target !== null;
  const moves = step === 'captions' || step === 'none' ? step : `${first?.key} ${target}`;
  const settling = useIntro((s) => s.settling);
  useEffect(() => {
    if (arrived && !settling) go();
  }, [step, arrived, moves, settling]);

  const revision = useEngine((s) => s.snapshot?.revision ?? 0);
  const captioned = !!captionTracks(project).speech;
  const later = useSettings((s) => !!s.intro?.later);
  const undone = useEngine((s) => !!s.snapshot?.canRedo);
  const whole = step === 'whole';
  const settle = useEffectEvent(() => {
    const { wholeAt } = useIntro.getState();
    if (!whole) return;
    if (wholeAt === null) return arriveWhole(revision, captioned);
    if (revision === wholeAt) return;
    if (captioned && !useIntro.getState().captioned) return arriveWhole(revision, true);
    if (later && !captioned && undone) return goOnAgain();
    endIntro();
  });
  useEffect(() => {
    settle();
    if (!whole) useIntro.setState({ wholeAt: null });
  }, [whole, revision, captioned]);
  return null;
}
