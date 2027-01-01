import { router } from 'expo-router';
import { create } from 'zustand';

import type { VoiceInfo } from '../../src/lib/types';
import { showActionSheet } from './ActionSheet';
import { useElevenLabs } from './elevenlabs';
import { call, fail, message, result, runJob, useEngine } from './engine';
import { confirmCellular } from './models';
import { say } from './Messages';
import { onCellular, setSettings, useSettings } from './settings';
import { megabytes } from './ui';

/** The voices that read on the phone itself; null until they are listed. Those of ElevenLabs are in `useElevenLabs`. */
export const useVoices = create<{
  here: VoiceInfo[] | null;
  /** Why none can read on this phone. */
  failed: string | null;
  /** The voice whose terms wait for the person's yes. */
  asking: { voice: VoiceInfo; resolve: (agreed: boolean) => void } | null;
}>(() => ({ here: null, failed: null, asking: null }));

export const loadPhoneVoices = () =>
  result<VoiceInfo[]>('voices').then(
    (here) => useVoices.setState({ here, failed: null }),
    (e) => useVoices.setState({ here: [], failed: message(e) }),
  );

// A voice can also come by the AI's question, over any screen.
useEngine.subscribe(({ jobs }, before) => {
  if (jobs === before.jobs || !useVoices.getState().here) return;
  const ended = Object.values(jobs).some((job) => job.kind === 'voice-model' && job.done && !before.jobs[job.id]?.done);
  if (ended) void loadPhoneVoices();
});

/** Every voice, and the one picked last when it is still there. */
export function useVoice() {
  const here = useVoices((s) => s.here);
  const online = useElevenLabs((s) => s.voices);
  const picked = useSettings((s) => s.readVoice);
  const voices = [...(here ?? []), ...online];
  return { voices, voice: voices.find((v) => v.id === picked) ?? null };
}

export const pickVoice = (id: string) => setSettings({ readVoice: id });

export const bytesOf = (voice: VoiceInfo) => voice.downloadMb * 1e6;

/** Asks the person to agree to a voice's terms, once; resolves whether they did. A voice without any needs no word. */
export async function agreeToTerms(voice: VoiceInfo): Promise<boolean> {
  if (!voice.terms || voice.terms.agreed) return true;
  answerTerms(false);
  const agreed = await new Promise<boolean>((resolve) => {
    useVoices.setState({ asking: { voice, resolve } });
    router.push('/voice-terms');
  });
  if (agreed) await call('agreeToVoiceTerms', { voice: voice.id });
  return agreed;
}

/** Answers the question of `agreeToTerms`, which closes its sheet. */
export function answerTerms(agreed: boolean) {
  const { asking } = useVoices.getState();
  useVoices.setState({ asking: null });
  asking?.resolve(agreed);
}

/** Downloads a voice, asking for its terms and over mobile data first; resolves whether it is here. */
export async function downloadVoice(voice: VoiceInfo): Promise<boolean> {
  try {
    if (!(await agreeToTerms(voice))) return false;
    if ((await onCellular()) && !(await confirmCellular(bytesOf(voice)))) return false;
    const job = await runJob('downloadVoice', { voice: voice.id });
    await loadPhoneVoices();
    if (job.error && !job.cancelled) fail(job.error);
    return !job.error;
  } catch (e) {
    fail(e);
    return false;
  }
}

/** The running download of a voice. */
export const useVoiceDownload = (id: string | undefined) =>
  useEngine((s) => (id ? Object.values(s.jobs).find((job) => !job.done && job.kind === 'voice-model' && job.id.startsWith(`voice-model:${id}`)) : undefined));

/** Offers to remove a voice from the phone, with those that share its files. */
export function voiceMenu(voice: VoiceInfo) {
  const sharing = (useVoices.getState().here ?? []).filter((v) => v.model === voice.model && v.id !== voice.id).map((v) => v.name);
  const title = sharing.length > 0 ? `Remove ${voice.name}, ${sharing.join(' and ')}` : `Remove ${voice.name}`;
  showActionSheet(
    {
      title: `It frees ${megabytes(voice.sizeMb * 1e6)}. Speech on a timeline stays.`,
      options: [title, 'Cancel'],
      cancelButtonIndex: 1,
      destructiveButtonIndex: 0,
      userInterfaceStyle: 'dark',
    },
    (i) => {
      if (i !== 0) return;
      call<VoiceInfo[]>('removeVoice', { voice: voice.id }).then((here) => {
        useVoices.setState({ here });
        say(`Removed ${voice.name}.`);
      }, fail);
    },
  );
}
