import { create } from 'zustand';

import type { TelemetryStatus } from '../../src/lib/types';
import { call, message, result, useEngine } from './engine';
import { say } from './Messages';
import { useSettings } from './settings';

/** Help improve Nuzky: what Nuzky may send its author, and whether the question that asks once is due. */
export const useTelemetry = create<{ status: TelemetryStatus | null; due: boolean }>(() => ({ status: null, due: false }));

/** Once per start, before anything can finish Get Nuzky ready: someone new is asked at the second start, so the first one
 * is left to the first video. */
export async function startTelemetry() {
  const usedBefore = useSettings.getState().setUp;
  const status = await call<TelemetryStatus>('telemetryStatus');
  useTelemetry.setState({ status, due: usedBefore && !status.asked });
}

export const refreshTelemetry = () => call<TelemetryStatus>('telemetryStatus').then((status) => useTelemetry.setState({ status }));

export async function setTelemetry(problems: boolean, conversations: boolean) {
  try {
    useTelemetry.setState({ status: await call<TelemetryStatus>('setTelemetry', { problems, conversations }) });
    return true;
  } catch (e) {
    useEngine.setState({ error: message(e) });
    return false;
  }
}

/** Don't share: the question does not come back by itself. */
export const notNow = () =>
  call<TelemetryStatus>('telemetryNotNow').then(
    (status) => useTelemetry.setState({ status }),
    (e) => useEngine.setState({ error: message(e) }),
  );

export async function deleteTelemetry() {
  try {
    useTelemetry.setState({ status: await result<TelemetryStatus>('deleteTelemetry') });
    say('Deleted everything this phone sent.');
  } catch (e) {
    useEngine.setState({ error: message(e) });
  }
}

/** The two things a person can share, in the question and in Privacy. */
export const SHARED = {
  problems: {
    label: 'Problems and usage',
    detail:
      'Crashes, errors, which features you use and how fast Nuzky runs. Never your videos, sound, captions or the names of your files.',
  },
  conversations: {
    label: 'AI conversations',
    detail:
      'What you write to the AI, what it answers, the tools it calls with their inputs and why an answer failed. These can quote what is said in your videos, the text of captions and covers, and web addresses.',
  },
} as const;

/** Notes an error of the interface in the log, which a report ends with. */
export function noteError(error: unknown) {
  const text = error instanceof Error ? `${error.message}\n${error.stack ?? ''}` : String(error);
  call('uiError', { message: text }).catch(() => {});
}

/** Notes also the errors that end the app. */
export function watchErrors() {
  const before = ErrorUtils.getGlobalHandler();
  ErrorUtils.setGlobalHandler((error, fatal) => {
    noteError(error);
    before(error, fatal);
  });
}
