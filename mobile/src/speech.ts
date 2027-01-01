import { useEffect, useEffectEvent } from 'react';
import { Alert } from 'react-native';
import { router } from 'expo-router';
import { create } from 'zustand';

import { STOPPED, about, isCharged } from '../../src/lib/onlineWords';
import { languageName, weakModels } from '../../src/lib/transcript';
import { useEditor } from './editor/state';
import type { CaptionPreset } from './editor/styles';
import { latestJob, message, runJob, sessionEpoch, useEngine } from './engine';
import { say } from './Messages';
import { choiceLabel, downloadSpeech, refreshModels, useModels } from './models';
import { lookOnline, recogniser } from './onlineSpeech';
import { onCellular, setSettings, useSettings } from './settings';

/**
 * What captions are made in: a built-in style by its name, or a `look` sized for the canvas, such as that of the captions
 * they replace, and the most words in one caption, 0 for whole phrases and null for what suits the video; over the clips `clipIds` alone when given.
 */
export type CaptionRequest = { preset: string; look?: CaptionPreset; maxWords: number | null; clipIds?: string[] | null };

/** Recognises the timeline's speech, every file again with `refresh`, and makes `captions` from it when given; `anyModel` goes
 * on with a model that writes nonsense in the language heard. */
export type SpeechRequest = { captions?: CaptionRequest; refresh?: boolean; anyModel?: boolean; /** Its screen says itself how it ended. */ quiet?: boolean };

/** Speech recognition waits for a model download that started for it, also after its panel closed. */
export const useWaitingSpeech = create<{ request: SpeechRequest | null; epoch?: string }>(() => ({ request: null }));

/** The engine says how a desktop user brings a file back; the phone's button is Find video. */
const onPhone = (text: string) =>
  text
    .replace('Relink it to', 'Find it to')
    .replace('under Accuracy', 'under Recognition');

/** What the engine says about recognition that ended, for this phone. */
export const speechMessage = (error: unknown) => onPhone(message(error));

/** Asks whether to go on with a better model after the one used turned out to write nonsense in the language heard, as `error`
 * says. Resolves whether to start again, with the better one then chosen, or with any model; null when the user leaves it. */
export function askModel(error: string): Promise<{ anyModel: boolean } | null> {
  const [used, better] = weakModels(error);
  return new Promise((resolve) =>
    Alert.alert(
      `Use the ${choiceLabel(better)} model?`,
      speechMessage(error),
      [
        { text: 'Cancel', style: 'cancel', onPress: () => resolve(null) },
        { text: `Use ${choiceLabel(used)} anyway`, onPress: () => resolve({ anyModel: true }) },
        {
          text: `Use ${choiceLabel(better)}`,
          isPreferred: true,
          onPress: () => {
            setSettings({ speechModel: better, speechModelChosen: true });
            resolve({ anyModel: false });
          },
        },
      ],
      { onDismiss: () => resolve(null) },
    ),
  );
}

/** Why the last recognition of the `kind` failed, until the project changes, as it may not fail any more. */
export function useSpeechFailure(kind: 'captions' | 'transcribe') {
  const job = useEngine(latestJob(kind));
  const revision = useEngine((s) => s.snapshot?.revision);
  return job?.error && !job.cancelled && job.revision === revision ? speechMessage(job.error) : null;
}

/** How this phone recognises speech by its settings, for the AI, the style and templates too. Over mobile data the word timing model is used only when it is here already. */
export async function speechArgs() {
  if (!useModels.getState().speech) await refreshModels().catch(() => {});
  const { speechModel, speechModelChosen, speechLanguage, exactTiming } = useSettings.getState();
  const timing = !exactTiming ? 'off' : (await onCellular()) ? 'installed' : 'download';
  return { model: speechModel, picked: speechModelChosen, language: speechLanguage, timing };
}

/** Starts recognition, after downloading the model when the phone lacks it; its job says how far it is. How it ended is
 * a message when its panel does not show it. */
export async function startSpeech(request: SpeechRequest) {
  const epoch = sessionEpoch();
  const { captions, refresh, anyModel } = request;
  try {
    const args = { ...(await speechArgs()), model: await recogniser(captions?.clipIds ?? null), refresh, anyModel, epoch };
    const job = await (captions ? runJob('captions', { ...args, ...captions }) : runJob('transcribe', args));
    const { panel } = useEditor.getState();
    const seen = !!request.quiet || panel === (captions ? 'captions' : 'transcript');
    const note: string | undefined = job.result?.note;
    if (note && !request.quiet && (!seen || note.includes('. '))) say(onPhone(`${captions ? 'Added' : 'Transcribed'} ${note}`).replace(/\.?$/, '.'));
    if (job.cancelled && isCharged(job.phase)) say(STOPPED);
    if (job.error?.includes('MODEL_WEAK')) {
      const answer = epoch === sessionEpoch() ? await askModel(job.error) : null;
      if (answer && epoch === sessionEpoch()) await startSpeech({ ...request, ...answer });
    } else if (job.error && !job.cancelled && !seen) useEngine.setState({ error: speechMessage(job.error) });
  } catch (e) {
    if (!String(e).includes('MODEL_MISSING')) throw e;
    await refreshModels();
    useWaitingSpeech.setState({ request, epoch });
    if (!(await downloadSpeech(await onCellular()))) useWaitingSpeech.setState({ request: null });
  }
}

/** Starts the recognition that waited for a model download, wherever the editor is then. */
export function useSpeechAfterDownload() {
  const downloadId = useModels((s) => s.download);
  const download = useEngine((s) => (downloadId ? s.jobs[downloadId] : undefined));
  const downloadEnded = useEffectEvent(() => {
    const { request, epoch } = useWaitingSpeech.getState();
    if (!download?.done || request === null) return;
    useWaitingSpeech.setState({ request: null });
    if (epoch !== sessionEpoch() || download.cancelled) return;
    if (download.error)
      useEngine.setState({ error: 'The captions model stopped downloading. Check your connection and free space, then try again.' });
    else startSpeech(request).catch((e) => useEngine.setState({ error: speechMessage(e) }));
  });
  useEffect(() => downloadEnded(), [download?.done]);
}

export const openModels = (from: string) => router.push({ pathname: '/captions-model', params: { from } });

/** Asks before recognising every file again with the chosen model and language, from the panel `from`. */
export async function askAgain(request: SpeechRequest, from: string) {
  const { speechModel, speechLanguage } = useSettings.getState();
  const look = await lookOnline(request.captions?.clipIds ?? null);
  const who = look?.on ? `ElevenLabs${look.again.durationUs > 0 ? `, ${about(look.again.price).toLowerCase()}` : ''}` : choiceLabel(speechModel);
  const language = speechLanguage === 'auto' ? 'language detected' : languageName(speechLanguage);
  const captions = request.captions
    ? 'The captions are made again, and ones you changed by hand go back to what was said.'
    : 'Captions keep their words until you make them again.';
  Alert.alert(
    `Transcribe again with ${who}, ${language}?`,
    `Words you corrected keep their correction only where they come out the same. ${captions}`,
    [
      { text: 'Cancel', style: 'cancel' },
      { text: 'Model and language', onPress: () => openModels(from) },
      {
        text: 'Transcribe again',
        isPreferred: true,
        onPress: () => startSpeech({ ...request, refresh: true }).catch((e) => useEngine.setState({ error: speechMessage(e) })),
      },
    ],
  );
}
