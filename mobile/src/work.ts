import { Alert } from 'react-native';

import { call, message, useEngine } from './engine';
import type { Job } from './types';

/** Lasting work that belongs to the phone or has its own copy of the project, and goes on when another one opens. */
const OF_THE_APP = new Set(['models', 'speech-model', 'vision-models', 'scene-model', 'export', 'exportReels', 'style', 'template']);

/** The work on the open project that ends with it, the newest one: captions, a transcript, Reframe or the AI. */
export const projectWork = (s: { jobs: Record<string, Job> }): Job | null =>
  Object.values(s.jobs).findLast((job) => job.lasting && !job.done && !OF_THE_APP.has(job.kind)) ?? null;

/** What a job does and how far it is, for one line. */
export const workText = (job: Job) =>
  [job.label, job.progress === undefined ? null : `${Math.round(job.progress * 100)} %`].filter(Boolean).join(' · ');

/** Stops a job as the user asked; its end says it stopped. */
export const stopWork = (job: Job) => call('cancel', { id: job.id }).catch((e) => useEngine.setState({ error: message(e) }));

/** The session whose work the user agreed to end, so one answer is enough to leave it. */
let agreed: string | null = null;

/** Asks once before another project ends the work on the open one. When the user lets it go on it throws an error without
 * a message: they know why nothing opened. */
export async function leaveWork() {
  const { snapshot, jobs } = useEngine.getState();
  const work = projectWork({ jobs });
  if (!work || !snapshot || agreed === snapshot.sessionEpoch) return;
  const stop = await new Promise<boolean>((resolve) =>
    Alert.alert(
      `Stop ${lower(work.label ?? 'the work')} in ${snapshot.project.name}?`,
      'Nuzky works on one project at a time. Opening another one ends this.',
      [
        { text: 'Keep going', style: 'cancel', onPress: () => resolve(false) },
        { text: 'Stop and open', style: 'destructive', onPress: () => resolve(true) },
      ],
      { cancelable: true, onDismiss: () => resolve(false) },
    ),
  );
  if (!stop) throw new Error('');
  agreed = snapshot.sessionEpoch;
}

/** The label inside a sentence: "AI is editing" becomes "the AI", others lose their capital. */
const lower = (label: string) => (label.startsWith('AI ') ? 'the AI' : label[0].toLowerCase() + label.slice(1));

/** Says that the system, or the user in its progress, ended the work outside Nuzky. */
export const stoppedOutside = (job: Job) => `${job.label?.startsWith('AI ') ? 'The AI' : job.label} stopped while you were outside Nuzky.`;

/** What preparing a file's sound, preview or person failed at, and what it means for the clip, as the desktop says it. */
const LEFT: Record<string, string> = {
  audio: 'The clip plays without it.',
  proxy: 'The preview plays the original file, which can stutter.',
  matte: 'The clip shows as recorded; choose None in Background to export it.',
  eyes: 'The clip shows as recorded; turn Eye contact off to export it.',
};

/** Tells of a piece of work that ended other than well, when no screen shows it. The AI hears of its own jobs itself. */
export function tellEnd(job: Job) {
  if (!job.error || job.cancelled || !(job.kind in LEFT) || job.id.startsWith('agent:')) return;
  useEngine.setState({ error: `${job.phase ?? 'Preparing a file'} failed: ${message(job.error)}. ${LEFT[job.kind]}` });
}
