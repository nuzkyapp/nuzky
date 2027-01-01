import { Alert } from 'react-native';
import { create } from 'zustand';

import { ELEVENLABS } from '../../src/lib/onlineWords';
import { RETIRED_MODEL, SPEECH_LANGUAGES, languageName } from '../../src/lib/transcript';
import type { ExportModels } from '../../src/lib/types';
import { showActionSheet } from './ActionSheet';
import { call, message, result, runJob, startJob, useEngine, waitJob } from './engine';
import { say, sayWhy } from './Messages';
import { lookOnline } from './onlineSpeech';
import { onCellular, setSettings, useSettings } from './settings';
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

const LABELS: Record<string, string> = { [ELEVENLABS]: 'ElevenLabs', [RETIRED_MODEL]: 'Fast', small: 'Balanced', 'small-q8_0': 'Balanced', 'large-v3-turbo-q5_0': 'Most accurate' };

export const choiceLabel = (id: string) => LABELS[id] ?? id;

/** Why captions in the language chosen cannot be made on this phone, or null. */
export const noMemory = (speech: SpeechModels | null) =>
  speech?.noMemory ? lacksMemory(speech) : null;

/** The same about the language captions are likely in, also while Nuzky hears it in each video. */
export const lacksMemory = (speech: SpeechModels | null) =>
  speech && !speech.recommended ? `This phone doesn't have enough memory for captions in ${languageName(speech.language)}. Choose ElevenLabs to make them.` : null;

/** Says once to somebody who used the model Fast which one captions use now, and what that one still has to download. */
async function sayFastGone(speech: SpeechModels, had: boolean) {
  if (useSettings.getState().fastGone || !(had || speech.fastHere)) return;
  setSettings({ fastGone: true });
  const now = speech.models.find((m) => m.id === useSettings.getState().speechModel);
  const elsewhere = (await lookOnline())?.on;
  const left = now && !now.installed ? `, which downloads ${megabytes(now.bytes - now.kept)} the first time` : '';
  const instead = elsewhere ? 'Captions still use ElevenLabs.' : (lacksMemory(speech) ?? `Captions now use ${choiceLabel(now?.id ?? '')}${left}.`);
  say(
    `The captions model Fast is gone, because it got too many words wrong. ${instead}`,
    speech.retired > 0 ? { label: 'Delete its file', run: () => void removeSpeech(RETIRED_MODEL) } : undefined,
  );
}

/**
 * Keeps an answer about the models, unless another language was chosen meanwhile. Until the user picks a model, and on a
 * phone without the memory for the picked one, captions use what suits the phone and the language.
 */
async function keepSpeech(ask: (language: string) => Promise<SpeechModels>) {
  const language = useSettings.getState().speechLanguage;
  const speech = await ask(language);
  const { speechLanguage, speechModel, speechModelChosen } = useSettings.getState();
  if (language !== speechLanguage) return;
  const chosen = speech.models.find((m) => m.id === speechModel);
  const lacks = !chosen || (!!chosen.needsGb && !chosen.installed);
  if ((!speechModelChosen || lacks) && speechModel !== speech.automatic) setSettings({ speechModel: speech.automatic, speechModelChosen: false });
  useModels.setState({ speech });
  void sayFastGone(speech, speechModel === RETIRED_MODEL);
}

export const refreshModels = () => keepSpeech((language) => call('speechModels', { language }));

const downloading = () => {
  const id = useModels.getState().download;
  return !!id && !useEngine.getState().jobs[id]?.done;
};

/** Lets the user choose the language spoken in the videos, which decides the word timing model. */
export function chooseLanguage(closed?: () => void) {
  if (downloading()) {
    closed?.();
    return sayWhy('Wait until the captions model is downloaded, then change the language.');
  }
  showActionSheet(
    {
      title: 'Spoken language',
      options: [...SPEECH_LANGUAGES.map(([, name]) => name), 'Cancel'],
      cancelButtonIndex: SPEECH_LANGUAGES.length,
      userInterfaceStyle: 'dark',
    },
    (i) => {
      closed?.();
      if (i >= SPEECH_LANGUAGES.length) return;
      setSettings({ speechLanguage: SPEECH_LANGUAGES[i][0], speechLanguageChosen: true });
      refreshModels().catch((e) => useEngine.setState({ error: message(e) }));
    },
  );
}

/** Deletes a captions model from the phone, and what was downloaded of it. */
export const removeSpeech = (id: string) =>
  keepSpeech((language) => call('removeSpeechModel', { id, language })).catch((e) => useEngine.setState({ error: message(e) }));

/** What still has to download for the chosen captions model, in bytes. */
export function missingBytes(speech: SpeechModels | null, model: string, exactTiming: boolean) {
  if (!speech) return 0;
  const chosen = speech.models.find((m) => m.id === model);
  return (
    (chosen ? chosen.bytes - chosen.kept : 0) +
    (speech.voiceDetector.installed ? 0 : speech.voiceDetector.bytes) +
    (exactTiming && speech.wordTiming && !speech.wordTiming.installed ? speech.wordTiming.bytes : 0)
  );
}

/** The whole size of the chosen captions model and what it needs, installed or not. */
export function choiceBytes(speech: SpeechModels | null, model: string, exactTiming: boolean) {
  if (!speech) return 0;
  const timing = exactTiming ? (speech.wordTiming?.bytes ?? 0) : 0;
  return (speech.models.find((m) => m.id === model)?.bytes ?? 0) + speech.voiceDetector.bytes + timing;
}

export const modelReady = (speech: SpeechModels | null, model: string, exactTiming: boolean) =>
  speech !== null && missingBytes(speech, model, exactTiming) === 0;

/** Asks once before a download over mobile data; resolves whether to go ahead now. */
export function confirmCellular(bytes: number): Promise<boolean> {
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

/**
 * Downloads the chosen captions model and what it needs in the spoken language, continuing a stopped download; resolves
 * whether it is on its way.
 */
export async function downloadSpeech(cellular: boolean): Promise<boolean> {
  if (downloading()) return true;
  const { speechModel, speechLanguage, exactTiming } = useSettings.getState();
  const bytes = missingBytes(useModels.getState().speech, speechModel, exactTiming);
  if (bytes === 0 || (cellular && !(await confirmCellular(bytes))) || downloading()) return downloading();
  try {
    const id = await startJob('downloadModels', { model: speechModel, language: speechLanguage, wordTiming: exactTiming });
    useModels.setState({ download: id });
    return true;
  } catch (e) {
    const more = /NO_SPACE: (.+)$/.exec(String(e))?.[1];
    const error = more ? `There isn't enough free space for the model. Free up ${more} more on this phone, then try again.` : message(e);
    useEngine.setState({ error });
    return false;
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

/** Downloads the face models, continuing a stopped download. The large one that cuts a person out comes when it is first used. */
export async function downloadVision(cellular: boolean) {
  try {
    if (!(await allowVision('frames', cellular))) return;
    useModels.setState({ visionDownload: await startJob('downloadVisionModels', { set: 'frames' }) });
  } catch (e) {
    useEngine.setState({ error: message(e) });
  }
}

const gettingVision = () => Object.values(useEngine.getState().jobs).find((job) => job.kind === 'vision-models' && !job.done);

/** Over mobile data the user agrees to the models an export of the project, a recap too, downloads first. */
export async function allowExport(name: string, epoch: string) {
  if (!(await onCellular())) return true;
  const { models } = await result<{ models: ExportModels }>('exportOffers', { name, epoch });
  return models.sizeMb === 0 || confirmCellular(models.sizeMb * 1e6);
}

/** Gets the models of `set`, after a download that already runs and asking first over mobile data; resolves whether they
 * are on the phone. */
export async function getVision(set: VisionSet, cellular: boolean) {
  const running = gettingVision();
  if (running && (await waitJob(running.id)).cancelled) return false;
  if (!(await allowVision(set, cellular))) return false;
  if (useModels.getState().vision?.[set].missing === 0) return true;
  const job = await runJob('downloadVisionModels', { set });
  if (job.error && !job.cancelled) throw new Error(job.error);
  await refreshVision();
  return !job.error;
}

export async function cancelVisionDownload() {
  const id = useModels.getState().visionDownload;
  if (id) await call('cancel', { id });
}

export async function cancelDownload() {
  const id = useModels.getState().download;
  if (id) await call('cancel', { id });
}
