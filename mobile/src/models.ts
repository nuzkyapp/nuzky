import { Alert } from 'react-native';
import { create } from 'zustand';

import { call, message, startJob, useEngine } from './engine';
import { setSettings, useSettings } from './settings';
import type { SpeechModels } from './types';
import { megabytes } from './ui';

type ModelsState = {
  speech: SpeechModels | null;
  /** The running or last download job. */
  download: string | null;
};

export const useModels = create<ModelsState>(() => ({ speech: null, download: null }));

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

/** The whole size of the chosen captions model, installed or not. */
export function choiceBytes(speech: SpeechModels | null, model: string, exactTiming: boolean) {
  if (!speech) return 0;
  return (speech.models.find((m) => m.id === model)?.bytes ?? 0) + (exactTiming ? speech.wordTiming.bytes : 0);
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

export function chooseSpeech(change: { speechModel?: string; exactTiming?: boolean }) {
  setSettings(change);
}

export async function cancelDownload() {
  const id = useModels.getState().download;
  if (id) await call('cancel', { id });
}
