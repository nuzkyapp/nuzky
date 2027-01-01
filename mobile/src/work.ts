import { plain } from './errors';
import type { Job } from './types';

/** Lasting work that belongs to the phone or has its own copy of the project, and goes on when another one opens. */
const OF_THE_APP = new Set([
  'models',
  'speech-model',
  'vision-models',
  'scene-model',
  'separation-model',
  'enhance-model',
  'object-model',
  'voice-model',
  'export',
  'exportSound',
  'exportReels',
  'style',
  'template',
  'makeSound',
]);

/** The work on the open project that ends with it, the newest one: captions, a transcript, Reframe or the AI. */
export const projectWork = (s: { jobs: Record<string, Job> }): Job | null =>
  Object.values(s.jobs).findLast((job) => job.lasting && !job.done && !OF_THE_APP.has(job.kind)) ?? null;

/** What a job does and how far it is, for one line. */
export const workText = (job: Job) =>
  [job.label, job.progress === undefined ? null : `${Math.round(job.progress * 100)}%`].filter(Boolean).join(' · ');

/** The label inside a sentence: "AI is editing" becomes "the AI", others lose their capital. */
export const lower = (label: string) => (label.startsWith('AI ') ? 'the AI' : label[0].toLowerCase() + label.slice(1));

/** Says that the system, or the user in its progress, ended the work outside Nuzky. */
export const stoppedOutside = (job: Job) => `${job.label?.startsWith('AI ') ? 'The AI' : job.label} stopped while you were outside Nuzky.`;

/** What preparing a file's sound, preview or person failed at, and what it means for the clip, as the desktop says it. */
const LEFT: Record<string, string> = {
  audio: 'The clip plays without it.',
  proxy: 'The preview plays the original file, which can stutter.',
  matte: 'The clip shows as recorded; choose None in Background to export it.',
  eyes: 'The clip shows as recorded; turn Eye contact off to export it.',
  stabilize: 'The clip shows as recorded; turn Stabilization off to export it.',
  object: 'The rest of the clip shows as recorded, and an export tries again.',
};

/** What to say of a piece of work that ended other than well when no screen shows it. The AI hears of its own jobs itself. */
export function endText(job: Job) {
  if (!job.error || job.cancelled || !(job.kind in LEFT) || job.id.startsWith('agent:')) return null;
  return `${job.phase ?? 'Preparing a file'} failed: ${plain(job.error).replace(/\.$/, '')}. ${LEFT[job.kind]}`;
}

/** What to say once the person was looked for in a file and nobody is in it. */
export const noPersonText = (job: Job) =>
  job.kind === 'matte' && job.result?.found === false
    ? `No person was found in ${job.result.name}, so it shows and exports as recorded.`
    : null;
