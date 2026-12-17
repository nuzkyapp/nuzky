import { Alert } from 'react-native';
import { create } from 'zustand';

import { call, message, runJob, startJob, useEngine } from './engine';
import { setSettings, useSettings } from './settings';
import type { SpeechModels, VisionModels, VisionSet } from './types';
import { megabytes } from './ui';

type ModelsState = {
  speech: SpeechModels | null;
  /** The running or last download job. */
  download: string | null;
  vision: VisionModels | null;
  /** The running or last download job of the face models. */
  visionDownload: string | null;
};

export const useModels = create<ModelsState>(() => ({ speech: null, download: null, vision: null, visionDownload: null }));

export const SPEECH_CHOICES = [
  { id: 'base', label: 'Base', detail: 'Fastest, misses more words' },
  { id: 'small', label: 'Small', detail: 'Recommended' },
  { id: 'large-v3-turbo-q5_0', label: 'Large', detail: 'Most accurate, slower' },
];

export const choiceLabel = (id: string) => SPEECH_CHOICES.find((c) => c.id === id)?.label ?? id;

export async function refreshModels() {
  useModels.setState({ speech: await call<SpeechModels>('speechModels') });
}

/** What still has to download for the chosen captions model, in bytes. */
export function missingBytes(speech: SpeechModels | null, model: string, exactTiming: boolean) {
  if (!speech) return 0;
  const chosen = speech.models.find((m) => m.id === model);
  return (
    (chosen && !chosen.installed ? chosen.bytes : 0) +
    (speech.voiceDetector.installed ? 0 : speech.voiceDetector.bytes) +
    (exactTiming && !speech.wordTiming.installed ? speech.wordTiming.bytes : 0)
  );
}

/** The whole size of the chosen captions model and what it needs, installed or not. */
export function choiceBytes(speech: SpeechModels | null, model: string, exactTiming: boolean) {
  if (!speech) return 0;
  return (speech.models.find((m) => m.id === model)?.bytes ?? 0) + speech.voiceDetector.bytes + (exactTiming ? speech.wordTiming.bytes : 0);
}

export const modelReady = (speech: SpeechModels | null, model: string, exactTiming: boolean) =>
  speech !== null && missingBytes(speech, model, exactTiming) === 0;

/** Asks once before a download over mobile data; resolves whether to go ahead now. */
function confirmCellular(bytes: number): Promise<boolean> {
  return new Promise((resolve) =>
    Alert.alert(
      `Download ${megabytes(bytes)} on mobile data?`,
      "You're not on Wi-Fi. Wait for Wi-Fi, or download now from your data plan.",
      [
        { text: 'Wait for Wi-Fi', style: 'cancel', onPress: () => resolve(false) },
        { text: 'Download now', onPress: () => resolve(true) },
      ],
    ),
  );
}

/** Downloads the chosen captions model and what it needs, continuing a stopped download. */
export async function downloadSpeech(cellular: boolean) {
  const { speechModel, exactTiming } = useSettings.getState();
  const bytes = missingBytes(useModels.getState().speech, speechModel, exactTiming);
  if (bytes === 0) return;
  if (cellular && !(await confirmCellular(bytes))) return;
  try {
    const id = await startJob('downloadModels', { models: [speechModel], wordTiming: exactTiming });
    useModels.setState({ download: id });
  } catch (e) {
    useEngine.setState({ error: message(e) });
  }
}

export async function refreshVision() {
  const vision = await call<VisionModels>('visionModels');
  useModels.setState({ vision });
  return vision;
}

/**
 * Whether a job that reads the models of `set` may start: it downloads what is missing first, so over mobile data
 * this asks once before.
 */
export async function allowVision(set: VisionSet, cellular: boolean) {
  const missing = (await refreshVision())[set].missing;
  return missing === 0 || !cellular || confirmCellular(missing);
}

/** Downloads the face models, continuing a stopped download. */
export async function downloadVision(cellular: boolean) {
  try {
    if (!(await allowVision('all', cellular))) return;
    useModels.setState({ visionDownload: await startJob('downloadVisionModels') });
  } catch (e) {
    useEngine.setState({ error: message(e) });
  }
}

/** Gets the model that finds the person in a clip, asking first over mobile data; resolves whether it is on the phone. */
export async function getPersonModel(cellular: boolean) {
  if (!(await allowVision('background', cellular))) return false;
  if (useModels.getState().vision?.background.missing === 0) return true;
  const job = await runJob('downloadVisionModels', { set: 'background' });
  if (job.error && !job.cancelled) throw new Error(job.error);
  return !job.error;
}

export async function cancelVisionDownload() {
  const id = useModels.getState().visionDownload;
  if (id) await call('cancel', { id });
}

export function chooseSpeech(change: { speechModel?: string; exactTiming?: boolean }) {
  setSettings(change);
}

export async function cancelDownload() {
  const id = useModels.getState().download;
  if (id) await call('cancel', { id });
}
